//! Going to one message: a quote, a pin, a search hit or a starred message. A message shown
//! already is scrolled to; another comes with the page around it from the device's history, and
//! the newer pages follow as the reader goes down. The message is highlighted for a moment.

use std::rc::Rc;
use std::time::Duration;

use buccanet_sdk::{ChatMessage, RoomInfo};
use gtk::glib;

use super::timeline::{self, Row};
use super::{Conversation, PAGE, PAGE_MAX, State, UNREAD_CONTEXT};
use crate::session::on_runtime;

/// Messages read on each side of the one jumped to.
const WINDOW_RADIUS: u32 = 25;
/// How long a message jumped to stays highlighted.
const HIGHLIGHT: Duration = Duration::from_millis(1600);

impl Conversation {
    /// Opens a room at one of its messages.
    pub fn open_at(self: &Rc<Self>, room: &RoomInfo, message_id: &str) {
        self.forget_deadlines();
        *self.state.borrow_mut() = State { room: Some(room.room_id.clone()), direct: room.peer.is_some(), ..State::default() };
        self.set_members(room);
        self.rows.apply(Vec::new());
        self.load_newest((room.unread + UNREAD_CONTEXT).clamp(PAGE, PAGE_MAX), Some(message_id.to_string()));
    }

    /// Goes to a message of the open room, reading the page around it when it is not shown.
    pub fn jump_to(self: &Rc<Self>, message_id: &str) {
        if self.message(message_id).is_some() {
            self.show_message(message_id);
            return;
        }
        let Some(room_id) = self.room() else { return };
        let (this, client, id) = (self.clone(), self.client.clone(), message_id.to_string());
        glib::spawn_future_local(async move {
            let (room, target) = (room_id.clone(), id.clone());
            let window = on_runtime(async move { client.message_window(&room, &target, WINDOW_RADIUS).await }).await;
            let Ok(Some(page)) = window else { return };
            if this.room().as_deref() != Some(room_id.as_str()) {
                return;
            }
            {
                let mut state = this.state.borrow_mut();
                state.more_before = page.more_before;
                state.more_after = after(&page.messages, &id) >= WINDOW_RADIUS as usize;
                state.messages.clear();
                timeline::prepend(&mut state.messages, page.messages);
                state.settled = true;
            }
            this.redraw();
            this.show_message(&id);
        });
    }

    /// Scrolls a shown message into view and highlights it.
    fn show_message(self: &Rc<Self>, message_id: &str) {
        {
            let mut state = self.state.borrow_mut();
            (state.highlight, state.at_bottom, state.settled) = (Some(message_id.to_string()), false, true);
        }
        self.redraw();
        let found = self.rows.items().iter().position(|row| match row {
            Row::Message(entry) => entry.message.id == message_id,
            Row::System(note) => note.id == message_id,
            Row::Day(_) | Row::Unread => false,
        });
        if let Some(index) = found {
            self.view.scroll_to(index as u32, gtk::ListScrollFlags::NONE, None);
        }
        // The message may sit at the end already: where the reader is decides the jump button.
        let this = self.clone();
        glib::idle_add_local_once(move || this.scrolled());
        let (this, id) = (self.clone(), message_id.to_string());
        glib::timeout_add_local_once(HIGHLIGHT, move || {
            let still = this.state.borrow().highlight.as_deref() == Some(id.as_str());
            if still {
                this.state.borrow_mut().highlight = None;
                this.redraw();
            }
        });
    }

    /// The jump to latest button: the newest page again after a jump, else the end of the list.
    pub(super) fn go_to_latest(self: &Rc<Self>) {
        let jumped = self.state.borrow().more_after;
        if jumped {
            let mut state = self.state.borrow_mut();
            (state.new_below, state.settled, state.at_bottom) = (0, false, true);
            drop(state);
            self.load_newest(PAGE, None);
        } else {
            self.scroll_to_end();
        }
    }

    /// The messages after the newest shown, as the reader nears the end after a jump.
    pub(super) fn load_newer(self: &Rc<Self>) {
        let (room_id, newest) = {
            let mut state = self.state.borrow_mut();
            state.loading_newer = true;
            (state.room.clone(), state.messages.iter().rev().find(|message| message.seq > 0).map(|message| message.id.clone()))
        };
        let (Some(room_id), Some(newest)) = (room_id, newest) else { return };
        let (this, client) = (self.clone(), self.client.clone());
        glib::spawn_future_local(async move {
            let (room, anchor) = (room_id.clone(), newest.clone());
            let window = on_runtime(async move { client.message_window(&room, &anchor, PAGE).await }).await;
            if this.room().as_deref() != Some(room_id.as_str()) {
                return;
            }
            let mut state = this.state.borrow_mut();
            state.loading_newer = false;
            if let Ok(Some(page)) = window {
                state.more_after = after(&page.messages, &newest) >= PAGE as usize;
                timeline::prepend(&mut state.messages, page.messages);
                drop(state);
                this.redraw();
            }
        });
    }
}

/// How many messages of a page come after `id`.
fn after(messages: &[ChatMessage], id: &str) -> usize {
    messages.iter().position(|message| message.id == id).map_or(0, |index| messages.len() - index - 1)
}
