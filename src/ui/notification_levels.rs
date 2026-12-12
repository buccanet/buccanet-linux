//! The notification levels a room takes, with their names, and the default a room follows until
//! the person chooses one for it: the level for direct chats or the one for groups.

use buccanet_sdk::{NotificationLevel, RoomInfo};

use crate::i18n::{tr, tr_f};

/// The levels in the order every list offers them, with their action names.
pub const LEVELS: [(NotificationLevel, &str); 5] = [
    (NotificationLevel::Every, "every"),
    (NotificationLevel::Mentions, "mentions"),
    (NotificationLevel::TenMinutes, "ten-minutes"),
    (NotificationLevel::Hourly, "hourly"),
    (NotificationLevel::Off, "off"),
];

/// The action name of following the default.
pub const DEFAULT: &str = "default";

pub fn label(level: NotificationLevel) -> String {
    match level {
        NotificationLevel::Every => tr("Every message"),
        NotificationLevel::Mentions => tr("Mentions only"),
        NotificationLevel::TenMinutes => tr("At most every 10 minutes"),
        NotificationLevel::Hourly => tr("At most every hour"),
        NotificationLevel::Off => tr("Off"),
    }
}

/// The entry that follows the default: the level it gives while the room follows it, else an
/// offer to go back to it.
pub fn default_label(room: &RoomInfo) -> String {
    if room.notifications_chosen { tr("Use default") } else { tr_f("Default ({level})", &[("level", &label(room.notifications))]) }
}

/// The default entry, then every level; and which one the room has.
pub fn choices(room: &RoomInfo) -> (Vec<String>, usize) {
    let names = std::iter::once(default_label(room)).chain(LEVELS.iter().map(|(level, _)| label(*level))).collect();
    let at = if room.notifications_chosen { 1 + position(room.notifications) } else { 0 };
    (names, at)
}

/// The level at `index` of `choices`, or None for the default.
pub fn chosen_at(index: usize) -> Option<NotificationLevel> {
    index.checked_sub(1).and_then(|at| LEVELS.get(at)).map(|(level, _)| *level)
}

pub fn position(level: NotificationLevel) -> usize {
    LEVELS.iter().position(|(known, _)| *known == level).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_choice_is_the_default_then_each_level() {
        assert_eq!(chosen_at(0), None);
        assert_eq!(chosen_at(1), Some(NotificationLevel::Every));
        assert_eq!(chosen_at(5), Some(NotificationLevel::Off));
        assert_eq!(chosen_at(6), None);
    }
}
