//! One room in the room list: avatar, name, contextual time, a one line preview of the newest
//! message or of the draft, and the unread badge.

use adw::prelude::*;
use buccanet_sdk::RoomInfo;
use gtk::gdk;

use crate::i18n::{tr, tr_f};
use crate::ui::format;

/// The avatar's diameter in the room list.
const AVATAR_SIZE: i32 = 40;

/// What a row shows; the photo is the other person's in a direct chat, once loaded.
#[derive(Debug, Clone, PartialEq)]
pub struct RoomRow {
    pub room: RoomInfo,
    pub photo: Option<gdk::Texture>,
}

/// The preview line: who wrote, or that it is a draft, then the text on one line.
#[derive(Debug, PartialEq)]
pub struct Preview {
    pub prefix: Option<String>,
    pub text: String,
    pub draft: bool,
}

/// The room's name, or for a direct chat the other person's name.
pub fn room_name(room: &RoomInfo) -> String {
    room.name().unwrap_or_else(|| tr("Untitled room"))
}

pub fn preview(room: &RoomInfo) -> Preview {
    if let Some(draft) = &room.draft {
        return Preview { prefix: Some(tr("Draft:")), text: one_line(draft), draft: true };
    }
    let Some(message) = &room.last_message else {
        return Preview { prefix: None, text: tr("No messages yet"), draft: false };
    };
    let prefix = if message.own {
        Some(tr("You:"))
    } else if room.peer.is_none() {
        let first = message.author_name.split_whitespace().next().unwrap_or(&message.author_name);
        Some(tr_f("{name}:", &[("name", first)]))
    } else {
        None
    };
    Preview { prefix, text: one_line(&message.text), draft: false }
}

fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Fills a list row's slot with the room's widgets. Names and texts come from other devices:
/// plain text only.
pub fn fill(slot: &gtk::Box, row: &RoomRow) {
    while let Some(child) = slot.first_child() {
        slot.remove(&child);
    }
    let room = &row.room;
    let name = room_name(room);
    let avatar = adw::Avatar::builder().size(AVATAR_SIZE).text(&name).show_initials(true).build();
    avatar.set_custom_image(row.photo.as_ref());
    let lines = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .hexpand(true)
        .valign(gtk::Align::Center)
        .css_classes(["room-lines"])
        .build();
    lines.append(&title_line(room, &name));
    lines.append(&preview_line(room));
    slot.append(&avatar);
    slot.append(&lines);
}

fn title_line(room: &RoomInfo, name: &str) -> gtk::Box {
    let line = gtk::Box::builder().css_classes(["room-line"]).build();
    let title = gtk::Label::builder()
        .label(name)
        .hexpand(true)
        .xalign(0.0)
        .ellipsize(gtk::pango::EllipsizeMode::End)
        .css_classes(["heading"])
        .build();
    line.append(&title);
    let time = format::local_of_ms(room.last_activity_ms).map(|moment| format::contextual(&moment, &format::now())).unwrap_or_default();
    let time = gtk::Label::builder().label(time).css_classes(["caption", "numeric", "dim-label", "room-time"]).build();
    if room.unread > 0 {
        time.remove_css_class("dim-label");
        time.add_css_class("unread");
    }
    line.append(&time);
    line
}

fn preview_line(room: &RoomInfo) -> gtk::Box {
    let line = gtk::Box::builder().css_classes(["room-preview-line"]).build();
    let preview = preview(room);
    if let Some(prefix) = &preview.prefix {
        let label = gtk::Label::builder().label(prefix).max_width_chars(12).ellipsize(gtk::pango::EllipsizeMode::End).build();
        label.add_css_class(if preview.draft { "draft-prefix" } else { "dim-label" });
        line.append(&label);
    }
    let text = gtk::Label::builder()
        .label(&preview.text)
        .hexpand(true)
        .xalign(0.0)
        .ellipsize(gtk::pango::EllipsizeMode::End)
        .single_line_mode(true)
        .css_classes(["dim-label"])
        .build();
    line.append(&text);
    if room.unread > 0 {
        let badge = gtk::Label::builder()
            .label(room.unread.to_string())
            .valign(gtk::Align::Center)
            .css_classes(["caption-heading", "numeric", "unread-badge"])
            .build();
        line.append(&badge);
    }
    line
}

#[cfg(test)]
mod tests {
    use buccanet_sdk::{ChatMessage, DeviceKind, RoomPolicy};

    use super::*;

    fn room(peer: Option<&str>, last: Option<(&str, bool)>, draft: Option<&str>) -> RoomInfo {
        let last_message = last.map(|(author, own)| ChatMessage {
            room_id: "r".into(),
            id: "m".into(),
            seq: 1,
            sender_device_id: "d".into(),
            author_name: author.into(),
            author_kind: DeviceKind::Human,
            text: "Hello\nthere".into(),
            at: "2026-12-11T12:00:00Z".into(),
            own,
            shared: false,
            mentions: Vec::new(),
            unreadable: false,
            delivery: None,
            failure: None,
        });
        RoomInfo {
            room_id: "r".into(),
            title: Some("Room".into()),
            policy: RoomPolicy::default(),
            members: Vec::new(),
            admin: false,
            last_seq: 1,
            rules: None,
            listed: false,
            read_seq: 0,
            unread: 0,
            peer: peer.map(str::to_string),
            devices: false,
            notifications: Default::default(),
            last_activity_ms: 0,
            last_message,
            draft: draft.map(str::to_string),
        }
    }

    #[test]
    fn a_group_names_the_author_by_first_name() {
        let shown = preview(&room(None, Some(("Ada Lovelace", false)), None));
        assert_eq!((shown.prefix.as_deref(), shown.text.as_str()), (Some("Ada:"), "Hello there"));
    }

    #[test]
    fn the_person_reads_you_and_a_direct_chat_names_nobody() {
        assert_eq!(preview(&room(None, Some(("Me", true)), None)).prefix.as_deref(), Some("You:"));
        assert_eq!(preview(&room(Some("p"), Some(("Ada", false)), None)).prefix, None);
    }

    #[test]
    fn a_draft_takes_the_place_of_the_newest_message() {
        let shown = preview(&room(None, Some(("Ada", false)), Some("half\nwritten")));
        assert_eq!(shown, Preview { prefix: Some("Draft:".into()), text: "half written".into(), draft: true });
    }
}
