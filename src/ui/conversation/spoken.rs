//! What a screen reader says for a message row: who wrote it and when, what it says or carries,
//! whether it was edited, and its reactions. A folded long message reads as its bubble shows it,
//! up to its Read more link. The row's actions open from the keyboard with
//! Menu, Shift+F10 or Enter.

use buccanet_sdk::ChatMessage;

use crate::i18n::{tr, tr_f};
use crate::ui::{format, rooms};

/// `folded` is what the bubble shows of a long message it folds.
pub fn spoken(message: &ChatMessage, folded: Option<&str>) -> String {
    let author = if message.own { tr("You") } else { message.author_name.clone() };
    let time = format::local_of_iso(&message.at).map(|moment| format::clock(&moment)).unwrap_or_default();
    let said = match (message.deleted, folded) {
        (true, _) => tr("This message was deleted"),
        (false, Some(head)) => super::long_text::spoken_fold(head),
        (false, None) => rooms::described(message),
    };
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
        assert_eq!(spoken(&message, None), "Ada Lovelace at : Hello. Reactions: 👍 2");
        assert_eq!(spoken(&message, Some("He")), "Ada Lovelace at : He… Read more. Reactions: 👍 2");
    }
}
