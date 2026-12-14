//! The line under a room's name: who records a voice message, else who types, else "online"
//! for the other person of a direct chat when it shares its presence, else the members; a direct
//! chat says instead when the other person has not joined yet or left. It reads only what
//! `Activity` reports, which expires on its own.

use buccanet_sdk::{Activity, MemberInfo, Presence, RoomInfo};

use crate::i18n::{tr, tr_f};

pub fn status_line(room: &RoomInfo, activity: &[Activity]) -> String {
    acting_line(room, activity, |activity| activity.recording, Doing::Recording)
        .or_else(|| acting_line(room, activity, |activity| activity.typing && !activity.recording, Doing::Typing))
        .or_else(|| online(room, activity))
        .or_else(|| direct(room))
        .unwrap_or_else(|| room.members.iter().map(|member| member.name.clone()).collect::<Vec<_>>().join(", "))
}

/// A direct chat names no members: only whether the other person is yet to join or left.
fn direct(room: &RoomInfo) -> Option<String> {
    room.peer.as_ref()?;
    Some(if room.peer_left {
        tr("Left this chat")
    } else if room.members.iter().all(|member| member.own) {
        tr("Has not joined yet")
    } else {
        String::new()
    })
}

#[derive(Clone, Copy)]
enum Doing {
    Recording,
    Typing,
}

/// The members, the person's own devices aside, whose activity matches, by first name.
fn acting_line(room: &RoomInfo, activity: &[Activity], wanted: impl Fn(&Activity) -> bool, doing: Doing) -> Option<String> {
    let names: Vec<&str> = activity
        .iter()
        .filter(|activity| wanted(activity))
        .filter_map(|activity| other(room, &activity.device_id))
        .map(first_name)
        .collect();
    match (doing, names.as_slice()) {
        (_, []) => None,
        (Doing::Recording, [one]) => Some(tr_f("{name} is recording a voice message…", &[("name", one)])),
        (Doing::Recording, _) => Some(tr("Several people are recording voice messages…")),
        (Doing::Typing, [one]) => Some(tr_f("{name} is typing…", &[("name", one)])),
        (Doing::Typing, [first, second]) => Some(tr_f("{first} and {second} are typing…", &[("first", first), ("second", second)])),
        (Doing::Typing, _) => Some(tr("Several people are typing…")),
    }
}

/// "online" in a direct chat while the other person shares that it is.
fn online(room: &RoomInfo, activity: &[Activity]) -> Option<String> {
    room.peer.as_ref()?;
    activity
        .iter()
        .any(|activity| activity.presence == Presence::Online && other(room, &activity.device_id).is_some())
        .then(|| tr("online"))
}

fn other<'a>(room: &'a RoomInfo, device_id: &str) -> Option<&'a MemberInfo> {
    room.members.iter().find(|member| member.device_id == device_id && !member.own)
}

fn first_name(member: &MemberInfo) -> &str {
    member.name.split_whitespace().next().unwrap_or(&member.name)
}

#[cfg(test)]
mod tests {
    use buccanet_sdk::DeviceKind;

    use super::*;

    fn room(peer: bool) -> RoomInfo {
        let mut room: RoomInfo = serde_json::from_value(serde_json::json!({
            "roomId": "r", "title": "Room", "policy": buccanet_sdk::RoomPolicy::default(), "members": [], "admin": false, "lastSeq": 1, "rules": null
        }))
        .expect("a room");
        room.peer = peer.then(|| "ada".to_string());
        room.members = [("me", "Lina Martin", true), ("ada", "Ada Lovelace", false)]
            .into_iter()
            .map(|(id, name, own)| MemberInfo {
                device_id: id.into(),
                name: name.into(),
                kind: DeviceKind::Human,
                admin: false,
                person_id: None,
                photo: None,
                silenced: false,
                own,
                verified: false,
                invitable: true,
            })
            .collect();
        room
    }

    fn activity(device: &str, presence: Presence, typing: bool, recording: bool) -> Activity {
        Activity { device_id: device.into(), presence, typing, recording, read_seq: None, step: None }
    }

    #[test]
    fn recording_comes_before_typing_and_online() {
        let line = status_line(&room(true), &[activity("ada", Presence::Online, true, true)]);
        assert_eq!(line, "Ada is recording a voice message…");
    }

    #[test]
    fn online_shows_only_in_a_direct_chat_from_shared_presence() {
        assert_eq!(status_line(&room(true), &[activity("ada", Presence::Online, false, false)]), "online");
        assert_eq!(status_line(&room(false), &[activity("ada", Presence::Online, false, false)]), "Lina Martin, Ada Lovelace");
        assert_eq!(status_line(&room(true), &[activity("me", Presence::Online, false, false)]), "");
    }

    #[test]
    fn a_direct_chat_says_when_the_other_person_is_yet_to_join_or_left() {
        let mut waiting = room(true);
        waiting.members.retain(|member| member.own);
        assert_eq!(status_line(&waiting, &[]), "Has not joined yet");
        let mut left = room(true);
        left.peer_left = true;
        assert_eq!(status_line(&left, &[]), "Left this chat");
    }
}
