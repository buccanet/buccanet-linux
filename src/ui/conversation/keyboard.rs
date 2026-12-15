//! The conversation from the keyboard: arrows move between messages, Tab reaches what the
//! focused message holds, such as its author's photo and name, and Menu, Shift+F10 or Enter open
//! the focused message's actions, as a right click does.

use std::rc::Rc;

use gtk::gdk;
use gtk::prelude::*;

use super::Conversation;
use super::context::RowEvent;

impl Conversation {
    pub(super) fn follow_keys(self: &Rc<Self>) {
        let keys = gtk::EventControllerKey::new();
        let weak = Rc::downgrade(self);
        keys.connect_key_pressed(move |_, key, _, modifiers| {
            let opens = matches!(key, gdk::Key::Menu | gdk::Key::Return | gdk::Key::KP_Enter)
                || (key == gdk::Key::F10 && modifiers.contains(gdk::ModifierType::SHIFT_MASK));
            match weak.upgrade() {
                Some(conversation) if opens && conversation.open_focused_menu() => gtk::glib::Propagation::Stop,
                _ => gtk::glib::Propagation::Proceed,
            }
        });
        self.view.add_controller(keys);
    }

    /// The focused row's slot is named after its message; its bubble anchors the menu.
    fn open_focused_menu(&self) -> bool {
        let Some(slot) = self.view.focus_child().and_then(|row| row.first_child()) else { return false };
        let Some(message) = self.message(&slot.widget_name()) else { return false };
        let Some(bubble) = bubble_in(&slot) else { return false };
        self.context.emit(RowEvent::Menu { anchor: bubble, message });
        true
    }
}

/// The first widget under `root` styled as a bubble.
fn bubble_in(root: &gtk::Widget) -> Option<gtk::Widget> {
    let mut child = root.first_child();
    while let Some(widget) = child {
        if widget.has_css_class("bubble") {
            return Some(widget);
        }
        if let Some(found) = bubble_in(&widget) {
            return Some(found);
        }
        child = widget.next_sibling();
    }
    None
}
