//! What happened to a room, in the person's language: the quiet lines among the messages and
//! the room list's preview when the newest thing in a room is one of them.

use buccanet_sdk::{NO_AGENT_BURST, SystemEvent};

use crate::i18n::{ntr_f, tr, tr_f};

const DAY_SECS: u32 = 86_400;
const HOUR_SECS: u32 = 3_600;

/// The note for `event`, seen from the device `own_device`: its own arrival reads "You joined".
pub fn note(event: &SystemEvent, own_device: &str) -> String {
    match event {
        SystemEvent::MemberJoined { device_id, .. } if device_id == own_device => tr("You joined"),
        SystemEvent::MemberJoined { name, .. } => tr_f("{name} joined", &[("name", name)]),
        SystemEvent::MemberLeft { name, .. } => tr_f("{name} left", &[("name", name)]),
        SystemEvent::AdminAdded { name, .. } => tr_f("{name} is now an admin", &[("name", name)]),
        SystemEvent::AdminRemoved { name, .. } => tr_f("{name} is no longer an admin", &[("name", name)]),
        SystemEvent::TitleChanged { title } => tr_f("The room is now called {title}", &[("title", title)]),
        SystemEvent::DescriptionChanged => tr("The room description changed"),
        SystemEvent::PhotoChanged => tr("The room photo changed"),
        SystemEvent::AdminsOnly { on: true } => tr("Only admins can send messages now"),
        SystemEvent::AdminsOnly { on: false } => tr("Everyone can send messages now"),
        SystemEvent::Disappearing { secs: 0 } => tr("Messages no longer disappear"),
        SystemEvent::Disappearing { secs } => tr_f("Messages now disappear after {duration}", &[("duration", &duration(*secs))]),
        SystemEvent::HistorySharing { on: true } => tr("New members now receive earlier messages"),
        SystemEvent::HistorySharing { on: false } => tr("New members no longer receive earlier messages"),
        SystemEvent::Approval { on: true } => tr("New members now wait for an admin"),
        SystemEvent::Approval { on: false } => tr("New members now join without an admin"),
        SystemEvent::MemberLimit { max } => {
            ntr_f("The group now holds up to {count} member", "The group now holds up to {count} members", *max, &[])
        }
        SystemEvent::AgentBurst { burst } if *burst == NO_AGENT_BURST => tr("Agents now write without waiting for a person"),
        SystemEvent::AgentBurst { burst } => ntr_f(
            "Agents now write {count} message in a row before a person writes",
            "Agents now write {count} messages in a row before a person writes",
            *burst,
            &[],
        ),
    }
}

/// How long messages last, in whole days or hours.
pub fn duration(secs: u32) -> String {
    // A single day reads as 24 hours, as the choice is offered.
    if secs > DAY_SECS && secs.is_multiple_of(DAY_SECS) {
        ntr_f("{count} day", "{count} days", secs / DAY_SECS, &[])
    } else {
        ntr_f("{count} hour", "{count} hours", (secs / HOUR_SECS).max(1), &[])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn durations_read_in_days_or_hours() {
        assert_eq!(duration(86_400), "24 hours");
        assert_eq!(duration(7 * 86_400), "7 days");
        assert_eq!(duration(3_600 * 5), "5 hours");
    }

    #[test]
    fn a_setting_change_names_the_new_value() {
        assert_eq!(note(&SystemEvent::Disappearing { secs: 90 * 86_400 }, "me"), "Messages now disappear after 90 days");
        assert_eq!(note(&SystemEvent::MemberJoined { device_id: "d".into(), name: "Ada".into() }, "me"), "Ada joined");
        assert_eq!(note(&SystemEvent::MemberJoined { device_id: "me".into(), name: "Lina".into() }, "me"), "You joined");
    }
}
