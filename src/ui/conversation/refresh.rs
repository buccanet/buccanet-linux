//! Messages read again from the core when what it gives for them changes with no event: a poll
//! whose deadline passes, which the core then gives closed, and a reply whose quoted message was
//! just deleted, whose quote then says so.

use std::rc::Rc;

use buccanet_sdk::ChatMessage;
use gtk::glib;

use super::Conversation;
use crate::session::on_runtime;

/// The messages that quote `id`.
pub(super) fn quoting(messages: &[ChatMessage], id: &str) -> Vec<String> {
    let quotes = |message: &&ChatMessage| message.reply_to.as_ref().is_some_and(|quote| quote.id == id);
    messages.iter().filter(quotes).map(|message| message.id.clone()).collect()
}

/// The open polls with a deadline, and how long until each, in milliseconds.
fn due(messages: &[ChatMessage], now_ms: u64) -> Vec<(String, u64)> {
    messages
        .iter()
        .filter_map(|message| {
            let poll = message.poll.as_ref().filter(|poll| !poll.closed)?;
            Some((message.id.clone(), poll.closes_at_ms?.saturating_sub(now_ms)))
        })
        .collect()
}

impl Conversation {
    /// Plans a timer for each shown poll that closes later and has none yet.
    pub(super) fn watch_deadlines(self: &Rc<Self>) {
        let due = due(&self.state.borrow().messages, crate::ui::format::now_ms());
        let Some(room) = self.room() else { return };
        for (id, wait) in due {
            if self.deadlines.borrow().contains_key(&id) {
                continue;
            }
            let (weak, room, key) = (Rc::downgrade(self), room.clone(), id.clone());
            let timer = glib::timeout_add_local_once(std::time::Duration::from_millis(wait), move || {
                if let Some(conversation) = weak.upgrade() {
                    conversation.deadlines.borrow_mut().remove(&key);
                    if conversation.room().as_deref() == Some(room.as_str()) {
                        conversation.read_again(key);
                    }
                }
            });
            self.deadlines.borrow_mut().insert(id, timer);
        }
    }

    /// Stops the timers of the room being left.
    pub(super) fn forget_deadlines(&self) {
        for (_, timer) in self.deadlines.borrow_mut().drain() {
            timer.remove();
        }
    }

    /// Reads a shown message again and puts the core's answer in its place.
    pub(super) fn read_again(self: &Rc<Self>, id: String) {
        let Some(room) = self.room() else { return };
        let (conversation, client) = (self.clone(), self.client.clone());
        glib::spawn_future_local(async move {
            let wanted = id.clone();
            let page = on_runtime(async move { client.message_window(&room, &wanted, 0).await }).await;
            let fresh = page.ok().flatten().and_then(|page| page.messages.into_iter().find(|message| message.id == id));
            if let Some(message) = fresh {
                conversation.replace(message);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use buccanet_sdk::PollView;

    use super::*;

    fn poll(id: &str, closes_at_ms: Option<u64>, closed: bool) -> ChatMessage {
        let view: PollView = serde_json::from_value(serde_json::json!({
            "question": "Q", "options": [], "multiple": false, "closed": closed, "voters": 0, "closesAtMs": closes_at_ms
        }))
        .expect("a poll");
        ChatMessage { id: id.into(), poll: Some(view), ..ChatMessage::default() }
    }

    #[test]
    fn only_open_polls_with_a_deadline_wait() {
        let messages = [poll("a", Some(5_000), false), poll("b", None, false), poll("c", Some(9_000), true), poll("d", Some(500), false)];
        assert_eq!(due(&messages, 1_000), vec![("a".to_string(), 4_000), ("d".to_string(), 0)]);
    }
}
