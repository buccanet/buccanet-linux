pub mod chat;
pub mod contacts;
pub mod devices;
pub mod dialogs;
pub mod invitations;
pub mod window;

/// A toast that shows its text as written. Names, room titles and errors come from other
/// devices, and AdwToast parses its title as Pango markup unless told otherwise.
pub fn plain_toast(text: &str) -> adw::Toast {
    adw::Toast::builder().title(text).use_markup(false).build()
}

/// Empties a list box, row by row.
pub fn clear(list: &gtk::ListBox) {
    while let Some(row) = list.row_at_index(0) {
        list.remove(&row);
    }
}
