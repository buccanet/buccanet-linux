//! Pinned messages: Pin asks for how long, Unpin takes the pin away, and a bar under the
//! header shows the room's pins from `RoomInfo.pinned`. A click goes to the pin shown and moves
//! the bar to the next one.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use adw::prelude::*;
use buccanet_sdk::{ChatMessage, Quote, RoomInfo};

use crate::i18n::{tr, tr_f};
use crate::ui::chat::Chat;

const HOUR_MS: u64 = 3_600_000;
/// The lengths a pin is offered for: 24 hours, 7 days and 30 days.
const DURATIONS: [(&str, u64); 3] = [("day", 24 * HOUR_MS), ("week", 7 * 24 * HOUR_MS), ("month", 30 * 24 * HOUR_MS)];

pub fn ask(chat: &Rc<Chat>, message: &ChatMessage) {
    let (room, id) = (message.room_id.clone(), message.id.clone());
    if message.pinned {
        super::apply(chat, move |client| async move { client.pin_message(&room, &id, 0).await });
        return;
    }
    let dialog = adw::AlertDialog::new(Some(&tr("Pin for how long?")), Some(&tr("Everyone in the room sees the pin under its name.")));
    dialog.add_response("cancel", &tr("Cancel"));
    let labels = [tr("24 hours"), tr("7 days"), tr("30 days")];
    // Stacked responses show the last added on top: the shortest comes last.
    for ((name, _), label) in DURATIONS.iter().zip(&labels).rev() {
        dialog.add_response(name, label);
    }
    dialog.set_response_appearance("week", adw::ResponseAppearance::Suggested);
    dialog.set_default_response(Some("week"));
    dialog.set_close_response("cancel");
    let handler = chat.clone();
    dialog.connect_response(None, move |_, response| {
        let Some((_, duration)) = DURATIONS.iter().find(|(name, _)| *name == response) else { return };
        let (room, id, duration) = (room.clone(), id.clone(), *duration);
        super::apply(&handler, move |client| async move { client.pin_message(&room, &id, duration).await });
    });
    dialog.present(Some(&chat.toasts));
}

/// The bar of pinned messages under the conversation's header.
pub struct PinnedBar {
    pub widget: gtk::Revealer,
    button: gtk::Button,
    title: gtk::Label,
    excerpt: gtk::Label,
    pins: RefCell<Vec<Quote>>,
    index: Cell<usize>,
}

impl PinnedBar {
    pub fn new() -> Rc<Self> {
        let title = gtk::Label::builder().xalign(0.0).css_classes(["caption-heading", "accent"]).build();
        let excerpt = gtk::Label::builder()
            .xalign(0.0)
            .ellipsize(gtk::pango::EllipsizeMode::End)
            .single_line_mode(true)
            .css_classes(["caption"])
            .build();
        let lines = gtk::Box::builder().orientation(gtk::Orientation::Vertical).hexpand(true).build();
        lines.append(&title);
        lines.append(&excerpt);
        let content = gtk::Box::builder().css_classes(["pinned-content"]).build();
        content.append(&gtk::Image::from_icon_name("view-pin-symbolic"));
        content.append(&lines);
        let button = gtk::Button::builder().child(&content).css_classes(["flat", "pinned-bar"]).build();
        button.set_widget_name("pinned-bar");
        let widget = gtk::Revealer::builder().transition_type(gtk::RevealerTransitionType::SlideDown).child(&button).build();
        Rc::new(Self { widget, button, title, excerpt, pins: RefCell::new(Vec::new()), index: Cell::new(0) })
    }

    /// Goes to the pin shown, then shows the next.
    pub fn connect(self: &Rc<Self>, chat: &Rc<Chat>) {
        let (bar, chat) = (Rc::downgrade(self), Rc::downgrade(chat));
        self.button.connect_clicked(move |_| {
            let (Some(bar), Some(chat)) = (bar.upgrade(), chat.upgrade()) else { return };
            let current = bar.pins.borrow().get(bar.index.get()).map(|pin| pin.id.clone());
            if let Some(id) = current {
                chat.conversation.jump_to(&id);
            }
            let count = bar.pins.borrow().len().max(1);
            bar.index.set((bar.index.get() + 1) % count);
            bar.draw();
        });
    }

    pub fn show(&self, room: &RoomInfo) {
        let changed = *self.pins.borrow() != room.pinned;
        if changed {
            *self.pins.borrow_mut() = room.pinned.clone();
            self.index.set(0);
        }
        self.draw();
    }

    pub fn hide(&self) {
        self.pins.borrow_mut().clear();
        self.draw();
    }

    fn draw(&self) {
        let pins = self.pins.borrow();
        let Some(pin) = pins.get(self.index.get()) else {
            self.widget.set_reveal_child(false);
            return;
        };
        let title = if pins.len() == 1 {
            tr("Pinned message")
        } else {
            let (at, count) = ((self.index.get() + 1).to_string(), pins.len().to_string());
            tr_f("Pinned message {at} of {count}", &[("at", &at), ("count", &count)])
        };
        self.title.set_label(&title);
        self.excerpt.set_label(&format!("{}: {}", pin.author_name, crate::ui::rich_text::plain(&pin.excerpt)));
        self.widget.set_reveal_child(true);
    }
}
