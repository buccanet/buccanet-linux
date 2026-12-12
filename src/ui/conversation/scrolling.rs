//! Following the reader's scrolling: the page before near the top, the page after near the
//! bottom while a jump left newer messages out, reading at the bottom, and the button back to the
//! newest message with the count of those below.

use std::rc::Rc;

use gtk::prelude::*;

use super::{Conversation, NEAR_EDGE};

impl Conversation {
    pub(super) fn follow_scrolling(self: &Rc<Self>, jump_button: &gtk::Button) {
        let weak = Rc::downgrade(self);
        self.scroller.vadjustment().connect_value_changed(move |_| {
            if let Some(conversation) = weak.upgrade() {
                conversation.scrolled();
            }
        });
        // A reader at the bottom stays there while rows come in or settle to their real height.
        let weak = Rc::downgrade(self);
        self.scroller.vadjustment().connect_changed(move |adjustment| {
            let Some(conversation) = weak.upgrade() else { return };
            let pinned = {
                let state = conversation.state.borrow();
                state.settled && state.at_bottom
            };
            if pinned {
                adjustment.set_value(adjustment.upper() - adjustment.page_size());
            }
        });
        let weak = Rc::downgrade(self);
        jump_button.connect_clicked(move |_| {
            if let Some(conversation) = weak.upgrade() {
                conversation.go_to_latest();
            }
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
