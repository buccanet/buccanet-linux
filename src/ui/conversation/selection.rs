//! The messages the person selects, to copy, forward, star or delete them together.

use std::collections::BTreeSet;
use std::rc::Rc;

use buccanet_sdk::ChatMessage;

use super::Conversation;

impl Conversation {
    /// Starts selecting, with one message selected.
    pub fn start_selection(self: &Rc<Self>, message_id: &str) {
        self.state.borrow_mut().selection = Some(BTreeSet::from([message_id.to_string()]));
        self.redraw();
    }

    pub fn toggle_selected(self: &Rc<Self>, message_id: &str) {
        let mut state = self.state.borrow_mut();
        let Some(selection) = state.selection.as_mut() else { return };
        if !selection.remove(message_id) {
            selection.insert(message_id.to_string());
        }
        drop(state);
        self.redraw();
    }

    pub fn end_selection(self: &Rc<Self>) {
        if self.state.borrow_mut().selection.take().is_some() {
            self.redraw();
        }
    }

    pub fn selecting(&self) -> bool {
        self.state.borrow().selection.is_some()
    }

    /// The selected messages, oldest first.
    pub fn selected(&self) -> Vec<ChatMessage> {
        let state = self.state.borrow();
        let Some(selection) = state.selection.as_ref() else { return Vec::new() };
        state.messages.iter().filter(|message| selection.contains(&message.id)).cloned().collect()
    }
}
