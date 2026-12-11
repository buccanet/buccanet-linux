//! The app's own date and time picker: a calendar in a popover and hours and minutes, giving an
//! RFC 3339 time in UTC from the person's local time.

use std::rc::Rc;

use gtk::glib;
use gtk::prelude::*;

pub struct WhenPicker {
    pub widget: gtk::Box,
    calendar: gtk::Calendar,
    day: gtk::MenuButton,
    hours: gtk::SpinButton,
    minutes: gtk::SpinButton,
}

impl WhenPicker {
    /// A picker set to `at`, a local time.
    pub fn new(at: &glib::DateTime) -> Rc<Self> {
        let calendar = gtk::Calendar::new();
        let day = gtk::MenuButton::builder().popover(&gtk::Popover::builder().child(&calendar).build()).build();
        let hours = gtk::SpinButton::with_range(0.0, 23.0, 1.0);
        let minutes = gtk::SpinButton::with_range(0.0, 55.0, 5.0);
        for spin in [&hours, &minutes] {
            spin.set_numeric(true);
            spin.set_wrap(true);
            spin.set_valign(gtk::Align::Center);
            spin.connect_output(|spin| {
                spin.set_text(&format!("{:02}", spin.value() as i32));
                glib::Propagation::Stop
            });
        }
        let widget = gtk::Box::builder().css_classes(["when-picker"]).valign(gtk::Align::Center).build();
        widget.append(&day);
        widget.append(&hours);
        widget.append(&gtk::Label::new(Some(":")));
        widget.append(&minutes);
        let picker = Rc::new(Self { widget, calendar, day, hours, minutes });
        picker.set(at);
        let weak = Rc::downgrade(&picker);
        picker.calendar.connect_day_selected(move |_| {
            if let Some(picker) = weak.upgrade() {
                picker.day.popdown();
                picker.show_day();
            }
        });
        picker
    }

    pub fn set(&self, at: &glib::DateTime) {
        self.calendar.select_day(at);
        self.hours.set_value(f64::from(at.hour()));
        self.minutes.set_value(f64::from(at.minute() / 5 * 5));
        self.show_day();
    }

    fn show_day(&self) {
        let day = self.calendar.date();
        // Translators: a day in the date picker, as a strftime pattern.
        self.day.set_label(&day.format(&crate::i18n::tr("%a %e %b %Y")).map(|text| text.to_string()).unwrap_or_default());
    }

    /// The chosen time, local.
    pub fn local(&self) -> Option<glib::DateTime> {
        let day = self.calendar.date();
        glib::DateTime::from_local(day.year(), day.month(), day.day_of_month(), self.hours.value() as i32, self.minutes.value() as i32, 0.0)
            .ok()
    }
}

pub fn rfc3339(at: &glib::DateTime) -> Option<String> {
    at.to_utc().ok()?.format("%Y-%m-%dT%H:%M:%SZ").ok().map(|text| text.to_string())
}

/// The time of day of an RFC 3339 time, local.
pub fn clock_of(at: &str) -> String {
    crate::ui::format::local_of_iso(at).map(|moment| crate::ui::format::clock(&moment)).unwrap_or_default()
}
