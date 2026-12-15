//! The conversation as rows: messages keyed by id, a separator where each day starts and where
//! unread messages start, what happened to the room as a quiet line, and consecutive messages of
//! one author grouped. Pure functions, so the rows can be computed again after any insertion,
//! removal or change.

use std::collections::BTreeSet;

use buccanet_sdk::{ChatMessage, Delivery};

use crate::ui::format::{Day, local_of_iso};

#[derive(Debug, Clone, PartialEq)]
pub enum Row {
    Day(Day),
    Unread,
    /// What happened to the room: a member joined, a setting changed.
    System(Box<ChatMessage>),
    Message(Box<Entry>),
}

/// A message and its place in its group.
#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub message: ChatMessage,
    /// The first message of a run by one author: more space above, and the name in a group.
    pub starts_group: bool,
    pub show_author: bool,
    /// Someone else's message in a group: it keeps a lane for the author's photo, which the
    /// first bubble of the run shows.
    pub lane: bool,
    /// Shown briefly after a jump to the message.
    pub highlighted: bool,
    /// While messages are being selected: whether this one is.
    pub selected: Option<bool>,
}

/// How the rows are drawn around the messages.
#[derive(Default)]
pub struct Shape<'a> {
    /// Unread messages start after this seq, frozen when the room opened.
    pub unread_after: Option<u64>,
    /// A direct chat names nobody above the bubbles.
    pub direct: bool,
    /// The message a jump landed on.
    pub highlight: Option<&'a str>,
    /// The messages selected, while the person selects.
    pub selection: Option<&'a BTreeSet<String>>,
}

pub fn rows(messages: &[ChatMessage], shape: &Shape) -> Vec<Row> {
    let mut rows = Vec::with_capacity(messages.len() + 4);
    let mut unread_placed = false;
    let mut previous: Option<(&ChatMessage, Option<Day>)> = None;
    for message in messages {
        let day = local_of_iso(&message.at).map(|moment| Day::of(&moment));
        let mut broken = previous.is_none_or(|(_, previous_day)| previous_day != day);
        if broken && let Some(day) = day {
            rows.push(Row::Day(day));
        }
        if !unread_placed && unread_starts(message, shape.unread_after) {
            rows.push(Row::Unread);
            unread_placed = true;
            broken = true;
        }
        if message.system.is_some() {
            rows.push(Row::System(Box::new(message.clone())));
            // A note between two messages of one author starts a new group.
            previous = Some((message, day));
            continue;
        }
        let starts_group = broken || previous.is_some_and(|(before, _)| !same_author(before, message));
        rows.push(Row::Message(Box::new(Entry {
            message: message.clone(),
            starts_group,
            show_author: starts_group && !message.own && !shape.direct,
            lane: !message.own && !shape.direct,
            highlighted: shape.highlight == Some(message.id.as_str()),
            selected: shape.selection.map(|selection| selection.contains(&message.id)),
        })));
        previous = Some((message, day));
    }
    rows
}

/// Notes about the room never count as unread.
fn unread_starts(message: &ChatMessage, unread_after: Option<u64>) -> bool {
    unread_after.is_some_and(|after| !message.own && message.system.is_none() && message.seq > after)
}

/// The person's devices write as one author; anyone else by device. A note has no author.
fn same_author(a: &ChatMessage, b: &ChatMessage) -> bool {
    if a.system.is_some() || b.system.is_some() {
        return false;
    }
    (a.own && b.own) || (!a.own && !b.own && a.sender_device_id == b.sender_device_id)
}

/// How far a copy of a message got, to keep the furthest of two copies of one id.
fn progress(message: &ChatMessage) -> (bool, u8) {
    let rank = match message.delivery {
        Some(Delivery::Read) => 3,
        Some(Delivery::Delivered) => 2,
        Some(Delivery::Sent) => 1,
        _ => 0,
    };
    (message.seq > 0, rank)
}

/// Puts a message in the list by its id. Copies of one id can arrive in any order, an answer
/// to the person's own action racing the event about it: the list keeps the content of the
/// furthest copy (stored over pending, deleted over edited over unchanged, else the latest
/// heard) with the furthest delivery of either, so any order gives the same message. Stored
/// messages follow their seq and outbox messages come last, in the order written.
pub fn merge(messages: &mut Vec<ChatMessage>, incoming: ChatMessage) {
    match messages.iter_mut().find(|message| message.id == incoming.id) {
        Some(existing) => *existing = reconcile(existing, incoming),
        None => messages.push(incoming),
    }
    messages.sort_by_key(|message| if message.seq == 0 { u64::MAX } else { message.seq });
}

/// How far a copy's content got: stored, then deleted, then its latest edit.
fn content(message: &ChatMessage) -> (bool, bool, Option<&str>) {
    (message.seq > 0, message.deleted, message.edited_at.as_deref())
}

/// One copy from two: the content that got further, the delivery that got further.
fn reconcile(existing: &ChatMessage, incoming: ChatMessage) -> ChatMessage {
    let furthest = if progress(existing) > progress(&incoming) { existing.delivery } else { incoming.delivery };
    let mut kept = if content(&incoming) >= content(existing) { incoming } else { existing.clone() };
    kept.delivery = furthest.or(kept.delivery);
    kept
}

/// Older messages read from history, put before those shown.
pub fn prepend(messages: &mut Vec<ChatMessage>, older: Vec<ChatMessage>) {
    for message in older {
        merge(messages, message);
    }
}

/// Moves the ticks of the person's messages up to what the others received and read. Ticks
/// only go up: a delivery heard late never takes a read tick back.
pub fn raise(messages: &mut [ChatMessage], delivered_seq: u64, read_seq: u64) {
    for message in messages.iter_mut().filter(|message| message.own && message.seq > 0) {
        let reached = if message.seq <= read_seq {
            Delivery::Read
        } else if message.seq <= delivered_seq {
            Delivery::Delivered
        } else {
            continue;
        };
        let raised = ChatMessage { delivery: Some(reached), ..message.clone() };
        if progress(&raised) > progress(message) {
            *message = raised;
        }
    }
}

/// Takes messages out of the list, those deleted for the person or gone with their timer.
pub fn remove(messages: &mut Vec<ChatMessage>, ids: &[String]) {
    messages.retain(|message| !ids.contains(&message.id));
}

/// The newest seq among the messages, what reading the room up to its end means.
pub fn newest_seq(messages: &[ChatMessage]) -> Option<u64> {
    messages.iter().map(|message| message.seq).filter(|seq| *seq > 0).max()
}

#[cfg(test)]
mod tests {
    use buccanet_sdk::SystemEvent;

    use super::*;

    /// Every order of `copies`, each a permutation of their indexes.
    fn orders(count: usize) -> Vec<Vec<usize>> {
        if count == 0 {
            return vec![Vec::new()];
        }
        let mut all = Vec::new();
        for shorter in orders(count - 1) {
            for at in 0..=shorter.len() {
                let mut order = shorter.clone();
                order.insert(at, count - 1);
                all.push(order);
            }
        }
        all
    }

    #[test]
    fn copies_heard_in_any_order_end_as_one_message() {
        let pending = ChatMessage { seq: 0, delivery: Some(Delivery::Pending), ..message("m", 0, "me", true, NOON) };
        let sent = message("m", 5, "me", true, NOON);
        let delivered = ChatMessage { delivery: Some(Delivery::Delivered), ..sent.clone() };
        let edited = ChatMessage { text: "fixed".into(), edited_at: Some(NEXT_NOON.into()), ..sent.clone() };
        let deleted = ChatMessage { deleted: true, text: String::new(), ..edited.clone() };
        let copies = [pending, sent, delivered, edited, deleted];
        for order in orders(copies.len()) {
            let mut messages = vec![message("before", 4, "ada", false, NOON)];
            for index in &order {
                merge(&mut messages, copies[*index].clone());
            }
            assert_eq!(messages.len(), 2, "one message per id, in order {order:?}");
            let kept = &messages[1];
            assert!(kept.deleted && kept.seq == 5, "the deletion wins, in order {order:?}");
            assert_eq!(kept.delivery, Some(Delivery::Delivered), "ticks keep the furthest, in order {order:?}");
        }
    }

    fn message(id: &str, seq: u64, sender: &str, own: bool, at: &str) -> ChatMessage {
        ChatMessage {
            room_id: "room".into(),
            id: id.into(),
            seq,
            sender_device_id: sender.into(),
            author_name: sender.into(),
            text: id.into(),
            at: at.into(),
            own,
            delivery: own.then_some(Delivery::Sent),
            ..ChatMessage::default()
        }
    }

    const NOON: &str = "2026-12-10T12:00:00Z";
    const NEXT_NOON: &str = "2026-12-11T12:00:00Z";

    fn kinds(rows: &[Row]) -> Vec<String> {
        rows.iter()
            .map(|row| match row {
                Row::Day(_) => "day".to_string(),
                Row::Unread => "unread".to_string(),
                Row::System(_) => "note".to_string(),
                Row::Message(entry) => format!("{}{}", entry.message.id, if entry.starts_group { "*" } else { "" }),
            })
            .collect()
    }

    #[test]
    fn days_and_authors_start_groups() {
        let list = [message("a", 1, "x", false, NOON), message("b", 2, "x", false, NOON), message("c", 3, "y", false, NOON)];
        let more = [message("d", 4, "y", false, NEXT_NOON)];
        let all: Vec<_> = list.iter().chain(&more).cloned().collect();
        let shape = Shape::default();
        assert_eq!(kinds(&rows(&all, &shape)), ["day", "a*", "b", "c*", "day", "d*"]);
    }

    #[test]
    fn the_unread_separator_sits_before_the_first_unread_message_of_others() {
        let list = [message("a", 1, "x", false, NOON), message("b", 2, "me", true, NOON), message("c", 3, "x", false, NOON)];
        let shape = Shape { unread_after: Some(1), ..Shape::default() };
        assert_eq!(kinds(&rows(&list, &shape)), ["day", "a*", "b*", "unread", "c*"]);
    }

    #[test]
    fn names_show_once_per_group_and_never_in_a_direct_chat() {
        let list = [message("a", 1, "x", false, NOON), message("b", 2, "x", false, NOON)];
        let names = |direct| -> Vec<bool> {
            rows(&list, &Shape { direct, ..Shape::default() })
                .iter()
                .filter_map(|row| if let Row::Message(entry) = row { Some(entry.show_author) } else { None })
                .collect()
        };
        assert_eq!(names(false), [true, false]);
        assert_eq!(names(true), [false, false]);
    }

    #[test]
    fn a_sent_copy_replaces_the_pending_one_and_a_late_pending_copy_does_not() {
        let mut pending = message("o", 0, "me", true, NOON);
        pending.delivery = Some(Delivery::Pending);
        let sent = message("o", 7, "me", true, NOON);
        let mut list = vec![message("a", 5, "x", false, NOON), pending.clone()];
        merge(&mut list, sent.clone());
        merge(&mut list, pending);
        assert_eq!(list[1], sent);
    }

    #[test]
    fn outbox_messages_stay_after_stored_ones_in_order() {
        let mut list = Vec::new();
        for (id, seq) in [("p1", 0), ("s9", 9), ("p2", 0), ("s3", 3)] {
            merge(&mut list, message(id, seq, "me", true, NOON));
        }
        let ids: Vec<_> = list.iter().map(|message| message.id.as_str()).collect();
        assert_eq!(ids, ["s3", "s9", "p1", "p2"]);
    }

    #[test]
    fn ticks_rise_and_never_fall() {
        let mut list = vec![message("a", 1, "me", true, NOON), message("b", 2, "me", true, NOON), message("c", 3, "x", false, NOON)];
        raise(&mut list, 2, 1);
        assert_eq!(list[0].delivery, Some(Delivery::Read));
        assert_eq!(list[1].delivery, Some(Delivery::Delivered));
        assert_eq!(list[2].delivery, None);
        raise(&mut list, 1, 0);
        assert_eq!(list[0].delivery, Some(Delivery::Read));
    }

    #[test]
    fn a_note_about_the_room_splits_a_group_and_never_starts_unread() {
        let mut note = message("n", 2, "", false, NOON);
        note.system = Some(SystemEvent::TitleChanged { title: "New".into() });
        let list = [message("a", 1, "x", false, NOON), note, message("b", 3, "x", false, NOON)];
        let shape = Shape { unread_after: Some(1), ..Shape::default() };
        assert_eq!(kinds(&rows(&list, &shape)), ["day", "a*", "note", "unread", "b*"]);
    }

    #[test]
    fn a_selection_marks_every_message_and_a_jump_highlights_one() {
        let list = [message("a", 1, "x", false, NOON), message("b", 2, "x", false, NOON)];
        let chosen = BTreeSet::from(["b".to_string()]);
        let shape = Shape { highlight: Some("a"), selection: Some(&chosen), ..Shape::default() };
        let entries: Vec<(bool, Option<bool>)> = rows(&list, &shape)
            .iter()
            .filter_map(|row| if let Row::Message(entry) = row { Some((entry.highlighted, entry.selected)) } else { None })
            .collect();
        assert_eq!(entries, [(true, Some(false)), (false, Some(true))]);
    }
}
