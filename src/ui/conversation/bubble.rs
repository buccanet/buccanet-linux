//! The widgets of one conversation row: a day separator, the unread separator, a quiet note
//! about the room, or a message bubble with its author, quote, text, time, ticks and reactions.
//! A recycled row is emptied before it is filled, so it never shows a previous message. The
//! person's gestures on a bubble go to the row context.

use std::rc::Rc;

use adw::prelude::*;
use buccanet_sdk::{ChatMessage, Delivery};
use gtk::{gdk, glib};

use super::bubble_body::BubbleBody;
use super::bubble_parts as parts;
use super::context::{RowContext, RowEvent};
use super::timeline::{Entry, Row};
use crate::i18n::tr;
use crate::ui::format::{self, Day};
use crate::ui::notes;

/// The quick emoji a double tap sends.
pub const FIRST_QUICK_EMOJI: &str = "👍";

/// Fills a list row's slot with the widgets of `row`.
pub fn fill(slot: &gtk::Box, row: &Row, context: &Rc<RowContext>) {
    while let Some(child) = slot.first_child() {
        slot.remove(&child);
    }
    let widget: gtk::Widget = match row {
        Row::Day(day) => day_separator(*day).upcast(),
        Row::Unread => unread_separator().upcast(),
        Row::System(message) => system_note(message, context).upcast(),
        Row::Message(entry) => message_row(entry, context).upcast(),
    };
    slot.append(&widget);
}

/// What a screen reader says for a row that is not a message: the day, the unread mark, or the
/// note.
pub fn spoken_row(row: &Row, context: &RowContext) -> String {
    match row {
        Row::Day(day) => format::day_label(*day, Day::of(&format::now())),
        Row::Unread => tr("Unread messages"),
        Row::System(message) => system_text(message, context),
        Row::Message(entry) => super::spoken::spoken(&entry.message, super::long_text::folded(&entry.message, context)),
    }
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

fn system_text(message: &ChatMessage, context: &RowContext) -> String {
    message.system.as_ref().map(|event| notes::note(event, &context.client.device_id())).unwrap_or_default()
}

/// What happened to the room, centred and quiet.
fn system_note(message: &ChatMessage, context: &RowContext) -> gtk::Label {
    gtk::Label::builder()
        .label(system_text(message, context))
        .halign(gtk::Align::Center)
        .justify(gtk::Justification::Center)
        .wrap(true)
        .css_classes(["caption", "system-note"])
        .build()
}

/// The bubble's column beside the hover button, and a check while selecting.
fn message_row(entry: &Entry, context: &Rc<RowContext>) -> gtk::Box {
    let message = &entry.message;
    let row =
        gtk::Box::builder().css_classes(["message-row"]).halign(if message.own { gtk::Align::End } else { gtk::Align::Start }).build();
    if entry.starts_group {
        row.add_css_class("starts-group");
    }
    if context.arriving.borrow_mut().remove(&message.id) {
        row.add_css_class("arriving");
    }
    let column = gtk::Box::builder().orientation(gtk::Orientation::Vertical).css_classes(["message-column"]).build();
    if entry.show_author {
        column.append(&super::author::name(message, context));
    }
    let bubble = bubble(entry, context);
    column.append(&bubble);
    if !message.reactions.is_empty() && !message.deleted {
        column.append(&parts::reactions(message, context));
    }
    let more = hover_button(&bubble, message, context);
    if let Some(selected) = entry.selected {
        row.add_css_class("selecting");
        row.append(&gtk::CheckButton::builder().active(selected).can_target(false).valign(gtk::Align::Center).build());
        toggles_on_click(&row, message, context);
    }
    let shifted = super::swipe::SwipeShift::new(&column);
    if entry.lane {
        let lane: gtk::Widget =
            if entry.show_author { super::author::photo(message, context).upcast() } else { super::author::lane().upcast() };
        row.append(&lane);
    }
    if message.own {
        row.append(&more);
        row.append(&shifted);
    } else {
        row.append(&shifted);
        row.append(&more);
    }
    add_gestures(&bubble, message, context);
    super::swipe::follow(&bubble, &shifted, message, context);
    row
}

fn bubble(entry: &Entry, context: &Rc<RowContext>) -> gtk::Box {
    let message = &entry.message;
    let bubble = gtk::Box::builder().orientation(gtk::Orientation::Vertical).css_classes(["bubble"]).build();
    bubble.add_css_class(if message.own { "own" } else { "other" });
    if entry.starts_group {
        bubble.add_css_class("tail");
    }
    if entry.highlighted {
        bubble.add_css_class("highlighted");
    }
    if message.forwarded && !message.deleted {
        bubble.append(&parts::forwarded());
    }
    if let (Some(quoted), false) = (&message.reply_to, message.deleted) {
        bubble.append(&parts::quote(quoted, context));
    }
    if let (Some(preview), false) = (&message.link_preview, message.deleted) {
        bubble.append(&parts::link_preview(preview));
    }
    if !message.attachments.is_empty() && !message.deleted {
        bubble.add_css_class("with-media");
        bubble.append(&super::attachments::attachments(message, context));
    }
    if let Some(card) = card(message, context) {
        // The text is the description older versions show: the card says it all here.
        bubble.append(&card);
        let meta = parts::meta(message);
        meta.set_halign(gtk::Align::End);
        bubble.append(&meta);
    } else {
        let sizes = context.text_sizes(message, super::long_text::folded(message, context).is_some());
        bubble.append(&BubbleBody::new(parts::text(message, context), &parts::meta(message), sizes));
    }
    if message.unsupported {
        bubble.append(&parts::unsupported_note());
    }
    if message.delivery == Some(Delivery::Failed) {
        bubble.add_css_class("failed");
        bubble.append(&parts::failed_actions(message));
    }
    bubble
}

/// The card a poll, an event or a shared contact shows in place of its text.
fn card(message: &ChatMessage, context: &Rc<RowContext>) -> Option<gtk::Box> {
    match (&message.poll, &message.event, &message.contact, message.deleted) {
        (Some(poll), _, _, false) => Some(super::gatherings::poll_card(message, poll, context)),
        (None, Some(event), _, false) => Some(super::gatherings::event_card(message, event, context)),
        (None, None, Some(shared), false) => Some(super::contact_card::contact_card(message, shared, context)),
        _ => None,
    }
}

/// The button beside a bubble that opens its actions, shown while the pointer is over the row.
fn hover_button(bubble: &gtk::Box, message: &ChatMessage, context: &Rc<RowContext>) -> gtk::Button {
    let button = gtk::Button::builder()
        .icon_name("view-more-symbolic")
        .tooltip_text(tr("Message actions"))
        .valign(gtk::Align::Center)
        .css_classes(["flat", "circular", "hover-action"])
        .build();
    let (anchor, context, message) = (bubble.clone().upcast::<gtk::Widget>(), context.clone(), message.clone());
    button.connect_clicked(move |_| context.emit(RowEvent::Menu { anchor: anchor.clone(), message: message.clone() }));
    button
}

/// Right click and long press open the actions; on a touch screen a double tap reacts and a
/// swipe to the right replies.
fn add_gestures(bubble: &gtk::Box, message: &ChatMessage, context: &Rc<RowContext>) {
    let menu = gtk::GestureClick::builder().button(gdk::BUTTON_SECONDARY).propagation_phase(gtk::PropagationPhase::Capture).build();
    let (anchor, sink, shown) = (bubble.clone(), context.clone(), message.clone());
    menu.connect_pressed(move |gesture, _, _, _| {
        gesture.set_state(gtk::EventSequenceState::Claimed);
        sink.emit(RowEvent::Menu { anchor: anchor.clone().upcast(), message: shown.clone() });
    });
    bubble.add_controller(menu);
    // Touch gestures watch in the capture phase: the selectable text would take the touch first.
    let hold = gtk::GestureLongPress::builder().touch_only(true).propagation_phase(gtk::PropagationPhase::Capture).build();
    let (anchor, sink, shown) = (bubble.clone(), context.clone(), message.clone());
    hold.connect_pressed(move |gesture, _, _| {
        gesture.set_state(gtk::EventSequenceState::Claimed);
        sink.emit(RowEvent::Menu { anchor: anchor.clone().upcast(), message: shown.clone() });
    });
    bubble.add_controller(hold);
    let taps = gtk::GestureClick::builder().touch_only(true).propagation_phase(gtk::PropagationPhase::Capture).build();
    let (sink, shown) = (context.clone(), message.clone());
    taps.connect_pressed(move |gesture, presses, _, _| {
        if presses == 2 {
            gesture.set_state(gtk::EventSequenceState::Claimed);
            sink.emit(RowEvent::React { message: shown.clone(), emoji: FIRST_QUICK_EMOJI.into() });
        }
    });
    bubble.add_controller(taps);
}

/// While selecting, a click anywhere on the row selects or unselects its message.
fn toggles_on_click(row: &gtk::Box, message: &ChatMessage, context: &Rc<RowContext>) {
    let click = gtk::GestureClick::builder().propagation_phase(gtk::PropagationPhase::Capture).build();
    let (context, id) = (context.clone(), message.id.clone());
    click.connect_released(move |gesture, _, _, _| {
        gesture.set_state(gtk::EventSequenceState::Claimed);
        let (context, id) = (context.clone(), id.clone());
        // The list may redraw this row: the toggle waits until the click is done.
        glib::idle_add_local_once(move || context.emit(RowEvent::Toggle(id)));
    });
    row.add_controller(click);
}
