//! The busy state of a button whose action the person waits on: a spinner beside its label,
//! insensitive, and busy for screen readers, until the action ends. Dropping the guard gives the
//! button back as it was; `finish` leaves it with a new label, as for an action that changed
//! what the button can do.

use gtk::prelude::*;

pub struct Busy {
    button: gtk::Button,
    label: String,
    restored: bool,
}

impl Busy {
    pub fn start(button: &gtk::Button) -> Self {
        let label = button.label().map(|label| label.to_string()).unwrap_or_default();
        let content = gtk::Box::builder().spacing(6).halign(gtk::Align::Center).build();
        content.append(&adw::Spinner::new());
        content.append(&gtk::Label::new(Some(&label)));
        button.set_child(Some(&content));
        button.set_sensitive(false);
        button.update_state(&[gtk::accessible::State::Busy(true)]);
        Self { button: button.clone(), label, restored: false }
    }

    /// Ends the busy state with another label, the button staying insensitive.
    pub fn finish(mut self, label: &str) {
        self.restored = true;
        self.button.set_label(label);
        self.button.update_state(&[gtk::accessible::State::Busy(false)]);
    }
}

impl Drop for Busy {
    fn drop(&mut self) {
        if self.restored {
            return;
        }
        self.button.set_label(&self.label);
        self.button.set_sensitive(true);
        self.button.update_state(&[gtk::accessible::State::Busy(false)]);
    }
}
