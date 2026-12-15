mod acting;
mod busy;
pub mod chat;
mod chat_layout;
mod chat_wiring;
mod composer;
pub mod contacts;
mod conversation;
pub mod devices;
pub mod dialogs;
mod events;
mod format;
mod gatherings;
pub mod invitations;
mod joining;
mod keys;
mod links;
mod list_model;
mod lists;
mod lock;
mod media;
mod new_group;
mod notes;
mod notification_levels;
mod notifications;
mod preferences;
mod privacy;
mod rich_text;
mod room_info;
mod room_status;
mod room_view;
mod rooms;
mod search;
mod sending;
mod settings;
mod share_contact;
mod stranger;
mod timings;
mod waiting;
mod wallpaper;
pub mod window;

use buccanet_sdk::{ADMIN_PENDING_CODE, ALREADY_MEMBER_CODE, ATTACHMENT_TOO_LARGE_CODE, SUCCESSOR_NOT_READY_CODE, SdkError};
use gtk::glib;
use gtk::prelude::*;

use crate::i18n::{tr, tr_f};

/// A toast that shows its text as written. Names, room titles and errors come from other
/// devices, and AdwToast parses its title as Pango markup unless told otherwise.
pub fn plain_toast(text: &str) -> adw::Toast {
    adw::Toast::builder().custom_title(&toast_text(text)).build()
}

/// A toast's words, wrapped on a narrow window where a single line would cut them off.
pub fn toast_text(text: &str) -> gtk::Label {
    gtk::Label::builder()
        .label(text)
        .wrap(true)
        .wrap_mode(gtk::pango::WrapMode::WordChar)
        // Its natural width is the whole line, so a short toast wraps only when the window is narrow.
        .natural_wrap_mode(gtk::NaturalWrapMode::None)
        .justify(gtk::Justification::Center)
        .css_classes(["heading"])
        .build()
}

/// What the app says about a failed call: its own sentence for a code the person acts on, the
/// core's words otherwise.
pub fn failure_text(error: &SdkError) -> String {
    match (error.code(), error) {
        (Some(ALREADY_MEMBER_CODE), _) => tr("You're already in this room."),
        (Some(ADMIN_PENDING_CODE), _) => tr("Your admin role is being set up. Try again in a moment."),
        (Some(SUCCESSOR_NOT_READY_CODE), SdkError::SuccessorNotReady(name)) => {
            tr_f("{name} can't take the admin role over yet.", &[("name", name)])
        }
        (Some(ATTACHMENT_TOO_LARGE_CODE), SdkError::AttachmentTooLarge { max_bytes }) => {
            tr_f("An attachment can be {size} at most.", &[("size", &glib::format_size(*max_bytes))])
        }
        // The core's reason is a sentence for the person; its kind is for logs.
        (_, SdkError::Invalid(reason)) => sentence(reason),
        _ => error.to_string(),
    }
}

/// The text with its first letter in capitals.
fn sentence(text: &str) -> String {
    let mut letters = text.chars();
    letters.next().map(|first| first.to_uppercase().chain(letters).collect()).unwrap_or_default()
}

/// Empties a box, child by child.
pub fn clear_box(container: &gtk::Box) {
    while let Some(child) = container.first_child() {
        container.remove(&child);
    }
}

/// Empties a list box, row by row.
pub fn clear(list: &gtk::ListBox) {
    while let Some(row) = list.row_at_index(0) {
        list.remove(&row);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_member_who_cannot_take_the_role_over_yet_is_named_plainly() {
        let refused = SdkError::SuccessorNotReady("Ivan".into());
        assert_eq!(refused.code(), Some(SUCCESSOR_NOT_READY_CODE));
        assert_eq!(failure_text(&refused), "Ivan can't take the admin role over yet.");
    }
}
