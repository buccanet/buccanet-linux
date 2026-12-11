//! The widgets of one conversation row: a day separator, the unread separator, or a message
//! bubble with its author, text, time and ticks. A recycled row is emptied before it is filled,
//! so it never shows a previous message.

use adw::prelude::*;
use buccanet_sdk::{ChatMessage, Delivery, DeviceKind};
use gtk::glib;

use super::bubble_body::BubbleBody;
use super::links;
use super::timeline::{Entry, Row};
use crate::i18n::tr;
use crate::ui::format::{self, Day};

/// The widest a line of text runs in a bubble, in characters, for comfortable reading.
const LINE_MAX_CHARS: i32 = 56;

/// Fills a list row's slot with the widgets of `row`.
pub fn fill(slot: &gtk::Box, row: &Row) {
    while let Some(child) = slot.first_child() {
        slot.remove(&child);
    }
    let widget: gtk::Widget = match row {
        Row::Day(day) => day_separator(*day).upcast(),
        Row::Unread => unread_separator().upcast(),
        Row::Message(entry) => message_row(entry).upcast(),
    };
    slot.append(&widget);
}

fn day_separator(day: Day) -> gtk::Box {
    let row = gtk::Box::builder().halign(gtk::Align::Center).css_classes(["day-separator"]).build();
    let label = gtk::Label::builder().label(format::day_label(day, Day::of(&format::now()))).css_classes(["caption-heading"]).build();
    row.append(&label);
    row
}

fn unread_separator() -> gtk::Box {
    let row = gtk::Box::builder().css_classes(["unread-separator"]).build();
    let label = gtk::Label::builder().label(tr("Unread messages")).css_classes(["caption-heading"]).build();
    row.append(&rule());
    row.append(&label);
    row.append(&rule());
    row
}

fn rule() -> gtk::Separator {
    gtk::Separator::builder().hexpand(true).valign(gtk::Align::Center).build()
}

fn message_row(entry: &Entry) -> gtk::Box {
    let message = &entry.message;
    let column = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .halign(if message.own { gtk::Align::End } else { gtk::Align::Start })
        .css_classes(["message-row"])
        .build();
    if entry.starts_group {
        column.add_css_class("starts-group");
    }
    if entry.show_author {
        column.append(&author(message));
    }
    column.append(&bubble(entry));
    column
}

/// Names are chosen by each member's device, so they show as plain text.
fn author(message: &ChatMessage) -> gtk::Label {
    let label = gtk::Label::builder().label(&message.author_name).xalign(0.0).css_classes(["caption-heading", "author"]).build();
    if message.author_kind == DeviceKind::Agent {
        label.add_css_class("accent");
    }
    label
}

fn bubble(entry: &Entry) -> gtk::Box {
    let message = &entry.message;
    let bubble = gtk::Box::builder().orientation(gtk::Orientation::Vertical).css_classes(["bubble"]).build();
    bubble.add_css_class(if message.own { "own" } else { "other" });
    if !entry.starts_group {
        bubble.add_css_class("continues");
    }
    bubble.append(&BubbleBody::new(&text(message), &meta(message)));
    if message.delivery == Some(Delivery::Failed) {
        bubble.add_css_class("failed");
        bubble.append(&failed_actions(message));
    }
    bubble
}

fn text(message: &ChatMessage) -> gtk::Label {
    let label = gtk::Label::builder()
        .xalign(0.0)
        .wrap(true)
        .wrap_mode(gtk::pango::WrapMode::WordChar)
        .max_width_chars(LINE_MAX_CHARS)
        .selectable(true)
        .css_classes(["body"])
        .build();
    // The SDK words a message this device could not decrypt in `text`; it reads as a notice.
    if message.unreadable {
        label.set_label(&message.text);
        label.set_selectable(false);
        label.add_css_class("dim-label");
    } else {
        label.set_markup(&links::markup(&message.text));
    }
    label
}

/// The time, and for the person's own messages the tick that says how far it got.
fn meta(message: &ChatMessage) -> gtk::Box {
    let meta = gtk::Box::builder().valign(gtk::Align::End).css_classes(["meta"]).build();
    let time = format::local_of_iso(&message.at).map(|moment| format::clock(&moment)).unwrap_or_default();
    meta.append(&gtk::Label::builder().label(time).css_classes(["caption", "numeric"]).build());
    if let Some(delivery) = message.delivery {
        meta.append(&tick(delivery));
    }
    meta
}

fn tick(delivery: Delivery) -> gtk::Image {
    let (icon, state, said) = match delivery {
        Delivery::Pending => ("buccanet-pending-symbolic", "pending", tr("Sending")),
        Delivery::Sent => ("buccanet-sent-symbolic", "sent", tr("Sent")),
        Delivery::Delivered => ("buccanet-delivered-symbolic", "delivered", tr("Delivered")),
        Delivery::Read => ("buccanet-delivered-symbolic", "read", tr("Read")),
        Delivery::Failed => ("buccanet-failed-symbolic", "failed", tr("Not sent")),
    };
    let image = gtk::Image::builder().icon_name(icon).css_classes(["tick", state]).tooltip_text(&said).build();
    image.update_property(&[gtk::accessible::Property::Label(&said)]);
    image
}

/// Under a message the relay refused: what happened, Retry and Discard. The text stays.
fn failed_actions(message: &ChatMessage) -> gtk::Box {
    let row = gtk::Box::builder().css_classes(["failed-actions"]).build();
    let note = gtk::Label::builder().label(tr("Not sent")).hexpand(true).xalign(0.0).css_classes(["caption", "failure-note"]).build();
    note.set_tooltip_text(message.failure.as_deref());
    row.append(&note);
    let target = glib::Variant::from(message.id.as_str());
    for (label, action) in [(tr("Retry"), "conversation.retry"), (tr("Discard"), "conversation.discard")] {
        let button =
            gtk::Button::builder().label(label).action_name(action).action_target(&target).css_classes(["flat", "caption"]).build();
        row.append(&button);
    }
    row
}
