//! The draft of each room: its text and the message it answers, kept with the SDK at the
//! typing pause and at once when a reply is picked or dropped, and given back when the room
//! opens again, after a restart too. A stored reply whose message was deleted or left the
//! device comes back marked so, and the text then goes without the quote.

use std::rc::Rc;

use buccanet_sdk::Quote;
use gtk::glib;
use gtk::prelude::*;

use super::{Composer, Context, DRAFT_PAUSE, Request};

impl Composer {
    /// The message the open room's draft quotes, kept while it shows as deleted too.
    fn reply_id(&self) -> Option<String> {
        self.current_context().as_ref().and_then(Context::quoting).map(str::to_string)
    }

    /// Keeps the draft once typing pauses, replacing any keeping still waiting.
    pub(super) fn schedule_draft(self: &Rc<Self>, room_id: String, text: String) {
        if let Some(pending) = self.pause.take() {
            pending.remove();
        }
        let reply_to = self.reply_id();
        let weak = Rc::downgrade(self);
        let source = glib::timeout_add_local_once(DRAFT_PAUSE, move || {
            if let Some(composer) = weak.upgrade() {
                composer.pause.replace(None);
                let _ = composer.requests.try_send(Request::Draft { room_id, text, reply_to });
            }
        });
        self.pause.replace(Some(source));
    }

    /// Keeps the open room's draft if typing left one waiting.
    pub(super) fn keep_draft(&self) {
        if self.pause.borrow().is_some() {
            self.keep_draft_now();
        }
    }

    /// Keeps the open room's draft now, as when a reply is picked or dropped.
    pub(super) fn keep_draft_now(&self) {
        if let Some(pending) = self.pause.take() {
            pending.remove();
        }
        let Some(room_id) = self.room.borrow().clone() else { return };
        if self.editing() {
            return;
        }
        let _ = self.requests.try_send(Request::Draft { room_id, text: self.text(), reply_to: self.reply_id() });
    }

    /// Moves to another room: the draft of the room left is kept, and the new room's text and
    /// reply come back, from this session or from what the SDK stored.
    pub fn switch_to(&self, room_id: Option<&str>, stored_draft: Option<&str>, stored_reply: Option<&Quote>) {
        if self.room.borrow().as_deref() == room_id {
            return;
        }
        self.keep_draft();
        self.keep_voice_draft();
        self.picker.close();
        *self.room.borrow_mut() = room_id.map(str::to_string);
        self.show_voice_draft();
        if let (Some(room), Some(quote)) = (room_id, stored_reply) {
            self.contexts.borrow_mut().entry(room.to_string()).or_insert_with(|| Context::from_quote(quote));
        }
        let context = self.current_context();
        let draft = match &context {
            Some(Context::Edit { .. }) => None,
            _ => room_id.and_then(|id| self.drafts.borrow().get(id).cloned()).or(stored_draft.map(str::to_string)),
        };
        if context.is_none() || draft.is_some() {
            self.write(&draft.unwrap_or_default());
        }
        self.banner.show(context.as_ref());
        self.widget.set_visible(room_id.is_some());
    }

    /// Shows the reply the SDK stored for `room_id`, as a private reply puts it there.
    pub fn show_stored_reply(&self, room_id: &str, quote: &Quote) {
        let context = Context::from_quote(quote);
        if self.room.borrow().as_deref() == Some(room_id) {
            self.banner.show(Some(&context));
        }
        self.contexts.borrow_mut().insert(room_id.to_string(), context);
        self.focus();
    }

    /// The open room's stored reply changed: one whose message was deleted or left the device
    /// shows so on the card, which stays.
    pub fn follow_reply(&self, room_id: &str, stored_reply: Option<&Quote>) {
        if self.room.borrow().as_deref() != Some(room_id) {
            return;
        }
        let Some(quote) = stored_reply.filter(|quote| quote.deleted || !quote.available) else { return };
        let answers_it = matches!(self.current_context(), Some(Context::Reply { message_id, gone: false, .. }) if message_id == quote.id);
        if answers_it {
            let context = Context::from_quote(quote);
            self.banner.show(Some(&context));
            self.contexts.borrow_mut().insert(room_id.to_string(), context);
        }
    }

    /// A text that could not be queued comes back to its room's field, above anything the
    /// person wrote since.
    pub fn give_back(&self, room_id: &str, text: &str) {
        if self.room.borrow().as_deref() != Some(room_id) {
            let mut drafts = self.drafts.borrow_mut();
            let draft = drafts.entry(room_id.to_string()).or_default();
            *draft = if draft.is_empty() { text.to_string() } else { format!("{text}\n{draft}") };
            return;
        }
        let current = self.text();
        let restored = if current.is_empty() { text.to_string() } else { format!("{text}\n{current}") };
        self.field.buffer().set_text(&restored);
    }
}
