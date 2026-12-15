//! The longest text a message carries, as the core sets it (`TEXT_MAX_CHARS`): the field stops
//! there instead of failing at send. Typing past it inserts nothing; a paste that would pass it
//! is cut at the limit with a notice; within the last stretch a quiet counter shows how much is
//! left. A message being edited has the same cap, as it is the same field.

use std::cell::Cell;
use std::rc::Rc;

use buccanet_sdk::TEXT_MAX_CHARS;
use gtk::prelude::*;

use super::{Composer, Request};
use crate::i18n::tr_f;

/// The counter shows once this few characters remain.
const COUNTER_FROM: usize = 500;

/// How many characters of `inserted` fit in a field holding `held`, at most `max`.
pub fn room_for(held: usize, inserted: &str, max: usize) -> usize {
    max.saturating_sub(held).min(inserted.chars().count())
}

/// A number as the person reads it, grouped with their locale's thousands separator: 16,000
/// in English, 16 000 in French.
fn grouped(count: usize) -> String {
    let digits = count.to_string();
    let separator = thousands_separator();
    let mut out = String::new();
    for (at, digit) in digits.chars().enumerate() {
        if at > 0 && (digits.len() - at).is_multiple_of(3) {
            out.push_str(&separator);
        }
        out.push(digit);
    }
    out
}

/// The locale's thousands separator, as the C library reads it from the environment GTK set.
fn thousands_separator() -> String {
    // SAFETY: localeconv returns a pointer to static storage, valid until the locale changes;
    // its thousands_sep is a NUL terminated string, copied out at once.
    unsafe {
        let conv = libc::localeconv();
        if conv.is_null() || (*conv).thousands_sep.is_null() {
            return String::new();
        }
        std::ffi::CStr::from_ptr((*conv).thousands_sep).to_string_lossy().into_owned()
    }
}

impl Composer {
    /// The counter, hidden until the last stretch.
    pub(super) fn counter() -> gtk::Label {
        let counter = gtk::Label::builder().css_classes(["caption", "numeric", "dim-label"]).visible(false).build();
        counter.set_widget_name("text-counter");
        counter
    }

    /// The send button with the counter stacked above it, so the counter takes height the long
    /// text already gave the line and leaves the field its width on a narrow window.
    pub(super) fn send_column(&self) -> gtk::Box {
        let column = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(6).valign(gtk::Align::End).build();
        self.counter.set_halign(gtk::Align::End);
        self.action.set_halign(gtk::Align::End);
        column.append(&self.counter);
        column.append(&self.action);
        column
    }

    /// Cuts what would pass the limit before it reaches the field.
    pub(super) fn wire_limit(self: &Rc<Self>) {
        let cutting = Rc::new(Cell::new(false));
        let weak = Rc::downgrade(self);
        self.field.buffer().connect_insert_text(move |buffer, place, inserted| {
            if cutting.get() {
                return;
            }
            let fits = room_for(buffer.char_count() as usize, inserted, TEXT_MAX_CHARS);
            if fits == inserted.chars().count() {
                return;
            }
            buffer.stop_signal_emission_by_name("insert-text");
            let kept: String = inserted.chars().take(fits).collect();
            cutting.set(true);
            buffer.insert(place, &kept);
            cutting.set(false);
            // A keystroke at the limit simply does nothing; a paste says it was cut.
            let (Some(composer), true) = (weak.upgrade(), inserted.chars().count() > 1) else { return };
            let said = tr_f("Text cut at {count} characters", &[("count", &grouped(TEXT_MAX_CHARS))]);
            let _ = composer.requests.try_send(Request::Problem(said));
        });
    }

    /// Shows how much of the limit is used once the text nears it.
    pub(super) fn follow_limit(&self, length: usize) {
        let near = length + COUNTER_FROM > TEXT_MAX_CHARS;
        self.counter.set_visible(near);
        if near {
            let said = format!("{} / {}", grouped(length), grouped(TEXT_MAX_CHARS));
            self.counter.set_label(&said);
            self.counter.update_property(&[gtk::accessible::Property::Label(&said)]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::room_for;

    #[test]
    fn what_passes_the_limit_is_cut() {
        assert_eq!(room_for(10, "abc", 12), 2);
        assert_eq!(room_for(12, "a", 12), 0);
        assert_eq!(room_for(0, "été", 16), 3);
    }
}
