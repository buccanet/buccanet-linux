pub mod chat;
pub mod dialogs;
pub mod window;

/// A toast that shows its text as written. Names, room titles and errors come from other
/// devices, and AdwToast parses its title as Pango markup unless told otherwise.
pub fn plain_toast(text: &str) -> adw::Toast {
    adw::Toast::builder().title(text).use_markup(false).build()
}
