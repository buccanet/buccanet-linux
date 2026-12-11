//! The conversation as rows: messages keyed by id, a separator where each day starts and where
//! unread messages start, and consecutive messages of one author grouped. Pure functions, so
//! the rows can be computed again after any insertion, removal or change.

use buccanet_sdk::{ChatMessage, Delivery};

use crate::ui::format::{Day, local_of_iso};

#[derive(Debug, Clone, PartialEq)]
pub enum Row {
    Day(Day),
    Unread,
    Message(Box<Entry>),
}

/// A message and its place in its group.
#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub message: ChatMessage,
    /// The first message of a run by one author: more space above, and the name in a group.
    pub starts_group: bool,
    pub show_author: bool,
}

/// How the rows are drawn around the messages.
pub struct Shape {
    /// Unread messages start after this seq, frozen when the room opened.
    pub unread_after: Option<u64>,
    /// A direct chat names nobody above the bubbles.
    pub direct: bool,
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
        let starts_group = broken || previous.is_some_and(|(before, _)| !same_author(before, message));
        rows.push(Row::Message(Box::new(Entry {
            message: message.clone(),
            starts_group,
            show_author: starts_group && !message.own && !shape.direct,
        })));
        previous = Some((message, day));
    }
    rows
}

fn unread_starts(message: &ChatMessage, unread_after: Option<u64>) -> bool {
    unread_after.is_some_and(|after| !message.own && message.seq > after)
}

/// The person's devices write as one author; anyone else by device.
fn same_author(a: &ChatMessage, b: &ChatMessage) -> bool {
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

/// Puts a message in the list by its id. Of two copies of one id the one that got further wins,
/// so a late pending copy never replaces a sent one. Stored messages follow their seq and
/// outbox messages come last, in the order written.
pub fn merge(messages: &mut Vec<ChatMessage>, incoming: ChatMessage) {
    match messages.iter_mut().find(|message| message.id == incoming.id) {
        Some(existing) if progress(&incoming) >= progress(existing) => *existing = incoming,
        Some(_) => return,
        None => messages.push(incoming),
    }
    messages.sort_by_key(|message| if message.seq == 0 { u64::MAX } else { message.seq });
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

/// The newest seq among the messages, what reading the room up to its end means.
pub fn newest_seq(messages: &[ChatMessage]) -> Option<u64> {
    messages.iter().map(|message| message.seq).filter(|seq| *seq > 0).max()
}

#[cfg(test)]
mod tests {
    use buccanet_sdk::DeviceKind;

    use super::*;

    fn message(id: &str, seq: u64, sender: &str, own: bool, at: &str) -> ChatMessage {
        ChatMessage {
            room_id: "room".into(),
            id: id.into(),
            seq,
            sender_device_id: sender.into(),
            author_name: sender.into(),
            author_kind: DeviceKind::Human,
            text: id.into(),
            at: at.into(),
            own,
            shared: false,
            mentions: Vec::new(),
            unreadable: false,
            delivery: own.then_some(Delivery::Sent),
            failure: None,
        }
    }

    const NOON: &str = "2026-12-10T12:00:00Z";
    const NEXT_NOON: &str = "2026-12-11T12:00:00Z";

    fn kinds(rows: &[Row]) -> Vec<String> {
        rows.iter()
            .map(|row| match row {
                Row::Day(_) => "day".to_string(),
                Row::Unread => "unread".to_string(),
                Row::Message(entry) => format!("{}{}", entry.message.id, if entry.starts_group { "*" } else { "" }),
            })
            .collect()
    }

    #[test]
    fn days_and_authors_start_groups() {
        let list = [message("a", 1, "x", false, NOON), message("b", 2, "x", false, NOON), message("c", 3, "y", false, NOON)];
        let more = [message("d", 4, "y", false, NEXT_NOON)];
        let all: Vec<_> = list.iter().chain(&more).cloned().collect();
        let shape = Shape { unread_after: None, direct: false };
        assert_eq!(kinds(&rows(&all, &shape)), ["day", "a*", "b", "c*", "day", "d*"]);
    }

    #[test]
    fn the_unread_separator_sits_before_the_first_unread_message_of_others() {
        let list = [message("a", 1, "x", false, NOON), message("b", 2, "me", true, NOON), message("c", 3, "x", false, NOON)];
        let shape = Shape { unread_after: Some(1), direct: false };
        assert_eq!(kinds(&rows(&list, &shape)), ["day", "a*", "b*", "unread", "c*"]);
    }

    #[test]
    fn names_show_once_per_group_and_never_in_a_direct_chat() {
        let list = [message("a", 1, "x", false, NOON), message("b", 2, "x", false, NOON)];
        let names = |direct| -> Vec<bool> {
            rows(&list, &Shape { unread_after: None, direct })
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
}
