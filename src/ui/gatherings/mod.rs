//! Polls and events: voting, closing, answering, editing and cancelling through the SDK, who
//! voted, and a local reminder before an event starts.

mod event_form;
mod poll_form;
mod reminders;
mod when;

use std::rc::Rc;

use adw::prelude::*;
use buccanet_sdk::{ChatMessage, EventInfo};

use super::acting::apply;
use super::chat::Chat;
use super::conversation::context::RowEvent;
use crate::i18n::{tr, tr_f};

pub use event_form::{edit_event, new_event};
pub use poll_form::{edit_question, new_poll};
pub use reminders::Reminders;

pub fn on_row_event(chat: &Rc<Chat>, event: RowEvent) {
    match event {
        RowEvent::Vote { message, choices } => {
            let (room, id) = (message.room_id, message.id);
            apply(chat, move |client| async move { client.vote(&room, &id, choices).await });
        }
        RowEvent::ClosePoll(message) => {
            let (room, id) = (message.room_id, message.id);
            apply(chat, move |client| async move { client.close_poll(&room, &id).await });
        }
        RowEvent::PollVoters(message) => voters(chat, &message),
        RowEvent::Rsvp { message, answer } => {
            let (room, id) = (message.room_id, message.id);
            apply(chat, move |client| async move { client.rsvp(&room, &id, answer).await });
        }
        RowEvent::EditEvent(message) => edit_event(chat, &message),
        RowEvent::CancelEvent(message) => confirm_cancel(chat, message),
        _ => {}
    }
}

/// Who chose each option, or who answered the event.
fn voters(chat: &Rc<Chat>, message: &ChatMessage) {
    let page = adw::PreferencesPage::new();
    if let Some(poll) = &message.poll {
        for option in &poll.options {
            page.add(&names_group(&option.text, &option.voters));
        }
    }
    let dialog = adw::PreferencesDialog::builder().title(tr("Votes")).build();
    dialog.add(&page);
    dialog.present(Some(&chat.toasts));
}

fn names_group(title: &str, names: &[String]) -> adw::PreferencesGroup {
    let group = adw::PreferencesGroup::builder().title(title).build();
    if names.is_empty() {
        let empty = adw::ActionRow::builder().title(tr("Nobody yet")).build();
        empty.add_css_class("dim-label");
        group.add(&empty);
    }
    for name in names {
        group.add(&adw::ActionRow::builder().title(name).use_markup(false).build());
    }
    group
}

fn confirm_cancel(chat: &Rc<Chat>, message: ChatMessage) {
    let Some(event) = message.event.clone() else { return };
    let ask = adw::AlertDialog::new(
        Some(&tr_f("Cancel {title}?", &[("title", &event.info.title)])),
        Some(&tr("Everyone in the room sees it cancelled.")),
    );
    ask.add_responses(&[("keep", &tr("Keep it")), ("cancel", &tr("Cancel event"))]);
    ask.set_response_appearance("cancel", adw::ResponseAppearance::Destructive);
    ask.set_close_response("keep");
    let handler = chat.clone();
    ask.connect_response(Some("cancel"), move |_, _| {
        let info = EventInfo { cancelled: true, ..event.info.clone() };
        let (room, id) = (message.room_id.clone(), message.id.clone());
        apply(&handler, move |client| async move { client.update_event(&room, &id, info).await });
    });
    ask.present(Some(&chat.toasts));
}
