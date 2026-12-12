//! What a screen reader says for a message row: who wrote it and when, what it says or carries,
//! whether it was edited, and its reactions. The row's actions open from the keyboard with
//! Menu, Shift+F10 or Enter.

use buccanet_sdk::ChatMessage;

use crate::i18n::{tr, tr_f};
use crate::ui::{format, rooms};

pub fn spoken(message: &ChatMessage) -> String {
    let author = if message.own { tr("You") } else { message.author_name.clone() };
    let time = format::local_of_iso(&message.at).map(|moment| format::clock(&moment)).unwrap_or_default();
    let said = if message.deleted { tr("This message was deleted") } else { rooms::described(message) };
    let mut parts = vec![tr_f("{author} at {time}: {said}", &[("author", &author), ("time", &time), ("said", &said)])];
    if message.edited_at.is_some() && !message.deleted {
        parts.push(tr("Edited"));
    }
    if !message.reactions.is_empty() {
        let each: Vec<String> = message.reactions.iter().map(|reaction| format!("{} {}", reaction.emoji, reaction.count)).collect();
        parts.push(tr_f("Reactions: {list}", &[("list", &each.join(", "))]));
    }
    parts.join(". ")
}

#[cfg(test)]
mod tests {
    use buccanet_sdk::ReactionCount;

    use super::*;

    #[test]
    fn a_message_reads_with_its_author_time_and_reactions() {
        let message = ChatMessage {
            author_name: "Ada Lovelace".into(),
            text: "Hello".into(),
            at: "not a time".into(),
            reactions: vec![ReactionCount { emoji: "👍".into(), count: 2, mine: false }],
            ..ChatMessage::default()
        };
        assert_eq!(spoken(&message), "Ada Lovelace at : Hello. Reactions: 👍 2");
    }
}
