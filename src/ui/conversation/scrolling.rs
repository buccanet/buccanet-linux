//! Following the reader's scrolling: the page before near the top, the page after near the
//! bottom while a jump left newer messages out, reading at the bottom, and the button back to the
//! newest message with the count of those below.

use std::cell::Cell;
use std::rc::Rc;

use gtk::glib;
use gtk::prelude::*;

use super::timeline::Row;
use super::{Conversation, NEAR_EDGE};

/// How many frames the view holds its place after a long message opens: the frame that lays
/// the row out, and the one after, where the list settles.
const HOLD_FRAMES: u32 = 3;

impl Conversation {
    pub(super) fn follow_scrolling(self: &Rc<Self>, jump_button: &gtk::Button) {
        let weak = Rc::downgrade(self);
        self.scroller.vadjustment().connect_value_changed(move |_| {
            if let Some(conversation) = weak.upgrade() {
                conversation.scrolled();
            }
        });
        // A reader at the bottom stays there while rows come in or settle to their real height,
        // and an opened long message grows downward from where its top was.
        let weak = Rc::downgrade(self);
        self.scroller.vadjustment().connect_changed(move |adjustment| {
            let Some(conversation) = weak.upgrade() else { return };
            let (hold, pinned) = {
                let state = conversation.state.borrow();
                (state.hold, state.settled && state.at_bottom)
            };
            match hold {
                Some(value) => adjustment.set_value(value),
                None if pinned => adjustment.set_value(adjustment.upper() - adjustment.page_size()),
                None => {}
            }
        });
        let weak = Rc::downgrade(self);
        jump_button.connect_clicked(move |_| {
            if let Some(conversation) = weak.upgrade() {
                conversation.go_to_latest();
            }
        });
    }

    /// Shows the whole text of a folded message in its row. The view keeps its place through the
    /// next frames, so the message grows below the top the person was reading from.
    pub fn unfold(self: &Rc<Self>, id: &str) {
        let position = self.rows.items().iter().position(|row| matches!(row, Row::Message(entry) if entry.message.id == id));
        let Some(position) = position else { return };
        {
            let mut state = self.state.borrow_mut();
            state.hold = Some(self.scroller.vadjustment().value());
            state.at_bottom = false;
        }
        self.rows.rebind(position);
        let (weak, frames) = (Rc::downgrade(self), Cell::new(0));
        self.scroller.add_tick_callback(move |_, _| {
            frames.set(frames.get() + 1);
            if frames.get() < HOLD_FRAMES {
                return glib::ControlFlow::Continue;
            }
            if let Some(conversation) = weak.upgrade() {
                conversation.state.borrow_mut().hold = None;
            }
            glib::ControlFlow::Break
        });
    }

    /// Follows the reader: the page before near the top, read and no jump button at the bottom.
    pub(super) fn scrolled(self: &Rc<Self>) {
        let adjustment = self.scroller.vadjustment();
        let from_bottom = adjustment.upper() - adjustment.page_size() - adjustment.value();
        let near_top = adjustment.value() < adjustment.page_size().max(NEAR_EDGE);
        let (older, newer) = {
            let mut state = self.state.borrow_mut();
            state.at_bottom = from_bottom <= NEAR_EDGE;
            if state.at_bottom && !state.more_after {
                state.new_below = 0;
            }
            let older = state.settled && near_top && state.more_before && !state.loading_older;
            (older, state.settled && state.at_bottom && state.more_after && !state.loading_newer)
        };
        self.show_jump();
        if older {
            self.load_older();
        }
        if newer {
            self.load_newer();
        }
        self.mark_read();
    }

    pub(super) fn show_jump(&self) {
        let state = self.state.borrow();
        self.jump.set_reveal_child(state.settled && (!state.at_bottom || state.more_after));
        self.jump_count.set_visible(state.new_below > 0);
        self.jump_count.set_label(&state.new_below.to_string());
    }
}
