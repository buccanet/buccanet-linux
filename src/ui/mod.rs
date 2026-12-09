pub mod chat;
pub mod contacts;
pub mod devices;
pub mod dialogs;
pub mod invitations;
pub mod window;

use buccanet_sdk::{ALREADY_MEMBER_CODE, SdkError};

/// A toast that shows its text as written. Names, room titles and errors come from other
/// devices, and AdwToast parses its title as Pango markup unless told otherwise.
pub fn plain_toast(text: &str) -> adw::Toast {
    adw::Toast::builder().title(text).use_markup(false).build()
}

/// What the app says about a failed call: its own sentence for a code the person acts on, the
/// core's words otherwise.
pub fn failure_text(error: &SdkError) -> String {
    match error.code() {
        Some(ALREADY_MEMBER_CODE) => "You're already in this room.".into(),
        _ => error.to_string(),
    }
}

/// Empties a list box, row by row.
pub fn clear(list: &gtk::ListBox) {
    while let Some(row) = list.row_at_index(0) {
        list.remove(&row);
    }
}
