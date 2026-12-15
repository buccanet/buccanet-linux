//! What the composer's text is for besides a new message: a reply, shown as a quote card above
//! the field, or an edit, shown as a banner with Cancel. Each room keeps its own. The field's
//! own area is built here too.

use std::cell::Cell;

use buccanet_sdk::{ChatMessage, Quote};
use gtk::prelude::*;

use crate::i18n::{tr, tr_f};

/// The most characters of the quoted text the card shows.
const EXCERPT_CHARS: usize = 120;

#[derive(Debug, Clone, PartialEq)]
pub enum Context {
    /// `gone` when the message answered was deleted or left this device: the text then goes
    /// without the quote, as the card says. `room` names the room the message was posted in,
    /// for a private reply.
    Reply { message_id: String, author: String, excerpt: String, gone: bool, room: Option<String> },
    /// `before` is what the field held when editing started, given back after.
    Edit { message_id: String, before: String },
}

impl Context {
    pub fn reply(message: &ChatMessage) -> Self {
        let author = if message.own { tr("You") } else { message.author_name.clone() };
        let excerpt: String = crate::ui::rich_text::plain(&message.text)
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .chars()
            .take(EXCERPT_CHARS)
            .collect();
        Self::Reply { message_id: message.id.clone(), author, excerpt, gone: false, room: None }
    }

    /// The reply a stored draft answers, as the core describes it now.
    pub fn from_quote(quote: &Quote) -> Self {
        let excerpt = if quote.deleted {
            tr("This message was deleted. Yours goes without the quote.")
        } else if !quote.available {
            tr("This message is no longer on this device. Yours goes without the quote.")
        } else {
            quote.excerpt.chars().take(EXCERPT_CHARS).collect()
        };
        let gone = quote.deleted || !quote.available;
        let author = if quote.own { tr("You") } else { quote.author_name.clone() };
        let room = quote.origin.as_ref().map(|origin| origin.room_title.clone().unwrap_or_else(|| tr("another room")));
        Self::Reply { message_id: quote.id.clone(), author, excerpt, gone, room }
    }

    /// The message a reply quotes, gone or not: the draft keeps it so the card comes back.
    pub fn quoting(&self) -> Option<&str> {
        match self {
            Self::Reply { message_id, .. } => Some(message_id),
            Self::Edit { .. } => None,
        }
    }

    /// The message a reply answers, while it is there to answer.
    pub fn answering(&self) -> Option<&str> {
        match self {
            Self::Reply { message_id, gone: false, .. } => Some(message_id),
            _ => None,
        }
    }
}

/// The card above the field: an icon, what the text is for, and a button that takes it away.
pub struct Banner {
    pub widget: gtk::Revealer,
    icon: gtk::Image,
    title: gtk::Label,
    excerpt: gtk::Label,
    pub close: gtk::Button,
}

impl Banner {
    pub fn new() -> Self {
        let icon = gtk::Image::builder().valign(gtk::Align::Center).css_classes(["accent"]).build();
        let title = gtk::Label::builder().xalign(0.0).css_classes(["caption-heading", "accent"]).build();
        let excerpt = gtk::Label::builder()
            .xalign(0.0)
            .ellipsize(gtk::pango::EllipsizeMode::End)
            .single_line_mode(true)
            .css_classes(["caption", "dim-label"])
            .build();
        let lines = gtk::Box::builder().orientation(gtk::Orientation::Vertical).hexpand(true).build();
        lines.append(&title);
        lines.append(&excerpt);
        let close = gtk::Button::builder()
            .icon_name("window-close-symbolic")
            .valign(gtk::Align::Center)
            .css_classes(["flat", "circular", "hit-area"])
            .build();
        close.set_widget_name("composer-context-close");
        let card = gtk::Box::builder().css_classes(["composer-context"]).build();
        card.append(&icon);
        card.append(&lines);
        card.append(&close);
        let widget = gtk::Revealer::builder().transition_type(gtk::RevealerTransitionType::SlideUp).child(&card).build();
        Self { widget, icon, title, excerpt, close }
    }

    pub fn show(&self, context: Option<&Context>) {
        let Some(context) = context else {
            self.widget.set_reveal_child(false);
            return;
        };
        let (icon, title, excerpt, close) = match context {
            Context::Reply { author, excerpt, room, .. } => {
                let title = match room {
                    Some(room) => tr_f("Replying to {name} · {room}", &[("name", author), ("room", room)]),
                    None => tr_f("Replying to {name}", &[("name", author)]),
                };
                ("mail-reply-sender-symbolic", title, excerpt.clone(), tr("Remove the quote"))
            }
            Context::Edit { .. } => ("document-edit-symbolic", tr("Edit message"), tr("Enter saves the change"), tr("Cancel editing")),
        };
        self.icon.set_icon_name(Some(icon));
        self.title.set_label(&title);
        self.excerpt.set_label(&excerpt);
        self.close.set_tooltip_text(Some(&close));
        self.widget.set_reveal_child(true);
    }
}

/// Keeps the cursor in view while the field grows or shrinks with its text. A paste scrolls to
/// the cursor at once, while the field is still a line tall, and the text view leaves its
/// adjustment alone while that scroll runs: the field grew with a page one line tall, showing
/// two lines over blank space. Once the scroll ends, the field is laid out again to take its
/// real height, and a new height scrolls to the cursor again.
fn follow_growth(scroller: &gtk::ScrolledWindow, field: &gtk::TextView) {
    let weak = field.downgrade();
    scroller.vadjustment().connect_value_changed(move |adjustment| {
        let Some(field) = weak.upgrade() else { return };
        if (adjustment.page_size() - f64::from(field.height())).abs() >= 1.0 {
            field.queue_allocate();
        }
    });
    let (weak, page) = (field.downgrade(), Cell::new(0.0));
    scroller.vadjustment().connect_changed(move |adjustment| {
        let Some(field) = weak.upgrade() else { return };
        if adjustment.page_size() != page.replace(adjustment.page_size()) && field.has_focus() {
            field.scroll_mark_onscreen(&field.buffer().get_insert());
        }
    });
}

/// The tallest the field grows, in pixels, before its text scrolls.
const FIELD_MAX_HEIGHT: i32 = 160;

/// The field that grows with its text up to a height, then scrolls, under its placeholder.
pub fn field_area(field: &gtk::TextView, placeholder: &gtk::Label) -> gtk::Overlay {
    let scroller = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        // No scrollbar to reserve height for: the field is one line tall until the text grows.
        .vscrollbar_policy(gtk::PolicyType::External)
        .propagate_natural_height(true)
        .max_content_height(FIELD_MAX_HEIGHT)
        .child(field)
        .build();
    let area = gtk::Overlay::builder().hexpand(true).child(&scroller).css_classes(["composer-field"]).build();
    follow_growth(&scroller, field);
    area.add_overlay(placeholder);
    area
}
