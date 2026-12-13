//! Times and dates as the person reads them, in the local time zone and the person's language:
//! the time today, "Yesterday", a weekday within the week, then a date.

use gtk::glib;

use crate::i18n::{tr, tr_f};

/// A calendar day in the local time zone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Day {
    pub year: i32,
    pub month: i32,
    pub day: i32,
}

impl Day {
    pub fn of(moment: &glib::DateTime) -> Self {
        let (year, month, day) = moment.ymd();
        Self { year, month, day }
    }

    fn noon(self) -> Option<glib::DateTime> {
        glib::DateTime::from_local(self.year, self.month, self.day, 12, 0, 0.0).ok()
    }

    /// Whole days from `self` to `later`, counted on the calendar.
    fn days_until(self, later: Day) -> i64 {
        match (self.noon(), later.noon()) {
            (Some(start), Some(end)) => (end.difference(&start).as_seconds() as f64 / 86_400.0).round() as i64,
            _ => i64::MAX,
        }
    }
}

/// A message's `at`, an RFC 3339 time, in the local time zone.
pub fn local_of_iso(at: &str) -> Option<glib::DateTime> {
    glib::DateTime::from_iso8601(at, None).ok()?.to_local().ok()
}

/// Milliseconds since the epoch, in the local time zone.
pub fn local_of_ms(ms: u64) -> Option<glib::DateTime> {
    glib::DateTime::from_unix_local(i64::try_from(ms / 1000).ok()?).ok()
}

pub fn now() -> glib::DateTime {
    glib::DateTime::now_local().expect("the local time")
}

/// Now, in milliseconds since the epoch.
pub fn now_ms() -> u64 {
    u64::try_from(glib::real_time() / 1000).unwrap_or(0)
}

fn formatted(moment: &glib::DateTime, pattern: &str) -> String {
    moment.format(pattern).map(|text| text.to_string()).unwrap_or_default()
}

/// The time of day, as a bubble shows it.
pub fn clock(moment: &glib::DateTime) -> String {
    // Translators: the time of a message, as a strftime pattern; "%H:%M" is 14:05 and
    // "%l:%M %p" is 2:05 PM.
    formatted(moment, &tr("%H:%M"))
}

/// The room list's time: the time today, Yesterday, a weekday within the week, a short date.
pub fn contextual(moment: &glib::DateTime, now: &glib::DateTime) -> String {
    let days = Day::of(moment).days_until(Day::of(now));
    match days {
        0 => clock(moment),
        1 => tr("Yesterday"),
        2..=6 => formatted(moment, "%A"),
        // Translators: a short date in the room list, as a strftime pattern.
        _ if moment.year() == now.year() => formatted(moment, &tr("%b %-e")),
        _ => formatted(moment, "%x"),
    }
}

/// When an invite link stops working: the time if that is today, else the day.
pub fn expiry(until: &glib::DateTime, now: &glib::DateTime) -> String {
    if Day::of(until) == Day::of(now) {
        return tr_f("This link works until {time} today", &[("time", &clock(until))]);
    }
    // Translators: the day an invite link stops working, as a strftime pattern.
    tr_f("This link works until {day}", &[("day", &formatted(until, &tr("%A, %B %-e")))])
}

/// The label of the separator that opens a day in a conversation.
pub fn day_label(day: Day, today: Day) -> String {
    let Some(noon) = day.noon() else { return String::new() };
    match day.days_until(today) {
        0 => tr("Today"),
        1 => tr("Yesterday"),
        2..=6 => formatted(&noon, "%A"),
        // Translators: the date over a day of messages this year, as a strftime pattern.
        _ if day.year == today.year => formatted(&noon, &tr("%A, %B %-e")),
        // Translators: the date over a day of messages of an earlier year, as a strftime pattern.
        _ => formatted(&noon, &tr("%B %-e, %Y")),
    }
}

/// Seconds until the next local midnight, when "Today" becomes "Yesterday".
pub fn seconds_to_midnight(now: &glib::DateTime) -> u32 {
    let elapsed = now.hour() * 3600 + now.minute() * 60 + now.second();
    (86_400 - elapsed).max(1) as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(year: i32, month: i32, day: i32, hour: i32) -> glib::DateTime {
        glib::DateTime::from_local(year, month, day, hour, 5, 0.0).unwrap()
    }

    #[test]
    fn today_shows_the_time_and_yesterday_its_name() {
        let now = at(2026, 12, 11, 18);
        assert_eq!(contextual(&at(2026, 12, 11, 9), &now), "09:05");
        assert_eq!(contextual(&at(2026, 12, 10, 23), &now), "Yesterday");
    }

    #[test]
    fn within_a_week_a_weekday_then_a_date() {
        let now = at(2026, 12, 11, 18);
        assert_eq!(contextual(&at(2026, 12, 7, 9), &now), "Monday");
        assert_eq!(contextual(&at(2026, 11, 2, 9), &now), "Nov 2");
    }

    #[test]
    fn day_separators_name_recent_days() {
        let today = Day { year: 2026, month: 12, day: 11 };
        assert_eq!(day_label(today, today), "Today");
        assert_eq!(day_label(Day { year: 2026, month: 12, day: 10 }, today), "Yesterday");
        assert_eq!(day_label(Day { year: 2026, month: 3, day: 4 }, today), "Wednesday, March 4");
        assert_eq!(day_label(Day { year: 2025, month: 3, day: 4 }, today), "March 4, 2025");
    }

    #[test]
    fn a_new_year_counts_whole_days() {
        let now = at(2027, 1, 1, 0);
        assert_eq!(contextual(&at(2026, 12, 31, 23), &now), "Yesterday");
    }

    #[test]
    fn midnight_is_counted_from_the_local_clock() {
        assert_eq!(seconds_to_midnight(&at(2026, 12, 11, 23)), 3300);
    }
}
