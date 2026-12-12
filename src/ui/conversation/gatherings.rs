//! Polls and events inside their bubble. A poll lists its options with bars and counts that
//! slide to new values, the person's choices marked, how long answers stay open when it has a
//! deadline, who voted behind the count, and Close for its author. An event shows its date in the person's time zone, where it is, the answers and
//! the person's own, with Edit and Cancel for its author.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Duration;

use adw::prelude::*;
use buccanet_sdk::{ChatMessage, EventView, PollView, RsvpAnswer};

use super::context::{RowContext, RowEvent};
use crate::i18n::{ntr_f, tr, tr_f};
use crate::ui::format;

/// How long a bar takes to reach its new value.
const BAR_MOTION: Duration = Duration::from_millis(220);
/// The widest a poll or event card runs, in pixels.
const CARD_WIDTH: i32 = 300;

thread_local! {
    /// Each bar's last share, so a new count slides from where the bar stood.
    static BARS: RefCell<HashMap<(String, usize), f64>> = RefCell::new(HashMap::new());
}

/// The choices after a tap on option `index`: one choice replaces another, or comes off when
/// tapped again; with several allowed, a tap adds or takes one.
pub fn choices_after(poll: &PollView, index: usize) -> Vec<u32> {
    let mine: Vec<u32> = poll.options.iter().enumerate().filter(|(_, option)| option.mine).map(|(at, _)| at as u32).collect();
    let tapped = index as u32;
    match (poll.multiple, mine.contains(&tapped)) {
        (_, true) => mine.into_iter().filter(|at| *at != tapped).collect(),
        (true, false) => mine.into_iter().chain([tapped]).collect(),
        (false, false) => vec![tapped],
    }
}

pub fn poll_card(message: &ChatMessage, poll: &PollView, context: &Rc<RowContext>) -> gtk::Box {
    let card = gtk::Box::builder().orientation(gtk::Orientation::Vertical).width_request(CARD_WIDTH).css_classes(["gathering"]).build();
    card.append(&gtk::Label::builder().label(&poll.question).xalign(0.0).wrap(true).css_classes(["heading"]).build());
    let hint = if poll.closed {
        tr("Poll closed")
    } else if poll.multiple {
        tr("Choose one or more")
    } else {
        tr("Choose one")
    };
    card.append(&gtk::Label::builder().label(hint).xalign(0.0).css_classes(["caption", "dim-label"]).build());
    if let Some(left) = poll.closes_at_ms.filter(|_| !poll.closed).map(|end| end.saturating_sub(format::now_ms())) {
        let deadline = gtk::Label::builder().label(closes_in(left)).xalign(0.0).css_classes(["caption", "poll-deadline"]).build();
        card.append(&deadline);
    }
    let most = poll.options.iter().map(|option| option.votes).max().unwrap_or(0).max(1);
    for (index, option) in poll.options.iter().enumerate() {
        card.append(&option_row(message, poll, index, f64::from(option.votes) / f64::from(most), context));
    }
    let footer = gtk::Box::builder().css_classes(["gathering-footer"]).build();
    let voters =
        gtk::Button::builder().label(ntr_f("{count} vote", "{count} votes", poll.voters, &[])).css_classes(["flat", "caption"]).build();
    let (sink, shown) = (context.clone(), message.clone());
    voters.connect_clicked(move |_| sink.emit(RowEvent::PollVoters(shown.clone())));
    footer.append(&voters);
    if message.own && !poll.closed {
        let close =
            gtk::Button::builder().label(tr("Close poll")).hexpand(true).halign(gtk::Align::End).css_classes(["flat", "caption"]).build();
        let (sink, shown) = (context.clone(), message.clone());
        close.connect_clicked(move |_| sink.emit(RowEvent::ClosePoll(shown.clone())));
        footer.append(&close);
    }
    card.append(&footer);
    card
}

fn option_row(message: &ChatMessage, poll: &PollView, index: usize, share: f64, context: &Rc<RowContext>) -> gtk::Button {
    let option = &poll.options[index];
    let mark = match (poll.multiple, option.mine) {
        (true, true) => "checkbox-checked-symbolic",
        (true, false) => "checkbox-symbolic",
        (false, true) => "radio-checked-symbolic",
        (false, false) => "radio-symbolic",
    };
    let line = gtk::Box::builder().css_classes(["poll-line"]).build();
    line.append(&gtk::Image::from_icon_name(mark));
    line.append(&gtk::Label::builder().label(&option.text).hexpand(true).xalign(0.0).wrap(true).build());
    line.append(&gtk::Label::builder().label(option.votes.to_string()).css_classes(["caption", "numeric"]).build());
    let bar = gtk::ProgressBar::builder().css_classes(["poll-bar"]).build();
    slide(&bar, (message.id.clone(), index), share);
    let column = gtk::Box::builder().orientation(gtk::Orientation::Vertical).build();
    column.append(&line);
    column.append(&bar);
    let row = gtk::Button::builder().child(&column).sensitive(!poll.closed).css_classes(["flat", "poll-option"]).build();
    if option.mine {
        row.add_css_class("mine");
    }
    let (sink, shown, poll) = (context.clone(), message.clone(), poll.clone());
    row.connect_clicked(move |_| sink.emit(RowEvent::Vote { message: shown.clone(), choices: choices_after(&poll, index) }));
    row
}

/// How long a poll's answers stay open, rounded down to the largest whole unit.
pub fn closes_in(left_ms: u64) -> String {
    const MINUTE: u64 = 60_000;
    const HOUR: u64 = 60 * MINUTE;
    const DAY: u64 = 24 * HOUR;
    let count = |unit: u64| u32::try_from(left_ms / unit).unwrap_or(u32::MAX);
    match left_ms {
        ms if ms < MINUTE => tr("Closes in less than a minute"),
        ms if ms < HOUR => ntr_f("Closes in {count} minute", "Closes in {count} minutes", count(MINUTE), &[]),
        ms if ms < DAY => ntr_f("Closes in {count} hour", "Closes in {count} hours", count(HOUR), &[]),
        _ => ntr_f("Closes in {count} day", "Closes in {count} days", count(DAY), &[]),
    }
}

/// Moves a bar from its last share to the new one.
fn slide(bar: &gtk::ProgressBar, key: (String, usize), share: f64) {
    let from = BARS.with(|bars| bars.borrow_mut().insert(key, share)).unwrap_or(share);
    bar.set_fraction(from);
    if (from - share).abs() < f64::EPSILON {
        return;
    }
    let target = adw::CallbackAnimationTarget::new({
        let bar = bar.clone();
        move |value| bar.set_fraction(value)
    });
    let animation = adw::TimedAnimation::new(bar, from, share, BAR_MOTION.as_millis() as u32, target);
    animation.play();
}

/// "Fri 12 Dec, 09:00" in the person's time zone.
pub fn when(at: &str) -> String {
    format::local_of_iso(at)
        .map(|moment| {
            // Translators: an event's date and time, as a strftime pattern.
            moment.format(&tr("%a %e %b, %H:%M")).map(|text| text.to_string()).unwrap_or_default()
        })
        .unwrap_or_default()
}

/// An end on the start's day shows its time only.
fn end_of(start: &str, end: &str) -> String {
    let day = |at: &str| format::local_of_iso(at).map(|moment| format::Day::of(&moment));
    match (day(start), day(end)) {
        (Some(first), Some(last)) if first == last => format::local_of_iso(end).map(|moment| format::clock(&moment)).unwrap_or_default(),
        _ => when(end),
    }
}

pub fn event_card(message: &ChatMessage, event: &EventView, context: &Rc<RowContext>) -> gtk::Box {
    let card = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .width_request(CARD_WIDTH)
        .css_classes(["gathering", "event-card"])
        .build();
    let info = &event.info;
    let title = gtk::Label::builder().label(&info.title).xalign(0.0).wrap(true).css_classes(["heading"]).build();
    if info.cancelled {
        title.add_css_class("cancelled");
    }
    card.append(&title);
    let time = match &info.ends_at {
        Some(end) => tr_f("{start} to {end}", &[("start", &when(&info.starts_at)), ("end", &end_of(&info.starts_at, end))]),
        None => when(&info.starts_at),
    };
    card.append(&detail("x-office-calendar-symbolic", &time));
    if let Some(place) = info.location.as_deref().filter(|place| !place.is_empty()) {
        card.append(&detail("mark-location-symbolic", place));
    }
    if let Some(about) = info.description.as_deref().filter(|about| !about.is_empty()) {
        card.append(&gtk::Label::builder().label(about).xalign(0.0).wrap(true).css_classes(["body"]).build());
    }
    if info.cancelled {
        card.append(&gtk::Label::builder().label(tr("This event was cancelled")).xalign(0.0).css_classes(["caption", "error"]).build());
        return card;
    }
    card.append(&answers(message, event, context));
    if message.own {
        card.append(&author_actions(message, context));
    }
    card
}

fn detail(icon: &str, text: &str) -> gtk::Box {
    let line = gtk::Box::builder().css_classes(["event-detail"]).build();
    line.append(&gtk::Image::from_icon_name(icon));
    line.append(&gtk::Label::builder().label(text).xalign(0.0).wrap(true).build());
    line
}

/// Going, Maybe and Declined with their counts, the person's answer pressed; tapping it again
/// takes it back.
fn answers(message: &ChatMessage, event: &EventView, context: &Rc<RowContext>) -> gtk::Box {
    let row = gtk::Box::builder().homogeneous(true).css_classes(["linked", "event-answers"]).build();
    let choices = [
        (RsvpAnswer::Going, tr("Going"), event.going.len()),
        (RsvpAnswer::Maybe, tr("Maybe"), event.maybe.len()),
        (RsvpAnswer::Declined, tr("Declined"), event.declined.len()),
    ];
    for (answer, label, count) in choices {
        let button = gtk::ToggleButton::builder().label(format!("{label} {count}")).active(event.mine == answer).build();
        let (sink, shown, mine) = (context.clone(), message.clone(), event.mine);
        button.connect_clicked(move |_| {
            let answer = if mine == answer { RsvpAnswer::None } else { answer };
            sink.emit(RowEvent::Rsvp { message: shown.clone(), answer });
        });
        row.append(&button);
    }
    row
}

fn author_actions(message: &ChatMessage, context: &Rc<RowContext>) -> gtk::Box {
    let row = gtk::Box::builder().halign(gtk::Align::End).css_classes(["gathering-footer"]).build();
    let edit = gtk::Button::builder().label(tr("Edit")).css_classes(["flat", "caption"]).build();
    let (sink, shown) = (context.clone(), message.clone());
    edit.connect_clicked(move |_| sink.emit(RowEvent::EditEvent(shown.clone())));
    let cancel = gtk::Button::builder().label(tr("Cancel event")).css_classes(["flat", "caption", "error"]).build();
    let (sink, shown) = (context.clone(), message.clone());
    cancel.connect_clicked(move |_| sink.emit(RowEvent::CancelEvent(shown.clone())));
    row.append(&edit);
    row.append(&cancel);
    row
}

#[cfg(test)]
mod tests {
    use buccanet_sdk::PollOption;

    use super::*;

    #[test]
    fn a_deadline_reads_in_its_largest_whole_unit() {
        assert_eq!(closes_in(30_000), "Closes in less than a minute");
        assert_eq!(closes_in(5 * 60_000), "Closes in 5 minutes");
        assert_eq!(closes_in(2 * 3_600_000 + 59 * 60_000), "Closes in 2 hours");
        assert_eq!(closes_in(3 * 86_400_000), "Closes in 3 days");
    }

    fn poll(multiple: bool, mine: &[usize]) -> PollView {
        let options =
            (0..3).map(|at| PollOption { text: format!("o{at}"), votes: 0, mine: mine.contains(&at), voters: Vec::new() }).collect();
        PollView { question: "q".into(), options, multiple, closed: false, voters: 0, closes_at_ms: None }
    }

    #[test]
    fn one_choice_replaces_another_and_comes_off_when_tapped_again() {
        assert_eq!(choices_after(&poll(false, &[0]), 2), vec![2]);
        assert_eq!(choices_after(&poll(false, &[2]), 2), Vec::<u32>::new());
    }

    #[test]
    fn several_choices_add_and_take() {
        assert_eq!(choices_after(&poll(true, &[0]), 2), vec![0, 2]);
        assert_eq!(choices_after(&poll(true, &[0, 2]), 0), vec![2]);
    }
}
