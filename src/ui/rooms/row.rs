//! One room in the room list: avatar, name, contextual time, a one line preview of the newest
//! message or of the draft, and the unread badge.

use adw::prelude::*;
use buccanet_sdk::{AttachmentKind, ChatMessage, NotificationLevel, RoomInfo};
use gtk::gdk;

use crate::i18n::{ntr_f, tr, tr_f};
use crate::ui::format;

/// The avatar's diameter in the room list.
const AVATAR_SIZE: i32 = 40;

/// What a row shows; the photo is the other person's in a direct chat, once loaded.
#[derive(Debug, Clone, PartialEq)]
pub struct RoomRow {
    pub room: RoomInfo,
    pub photo: Option<gdk::Texture>,
    /// The length of the room's voice draft, when it keeps one.
    pub voice_draft: Option<u64>,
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

/// `voice_draft` is the length of the room's voice draft, when it keeps one.
pub fn preview(room: &RoomInfo, voice_draft: Option<u64>) -> Preview {
    if room.locked {
        return Preview { prefix: None, text: tr("Locked"), draft: false };
    }
    if let Some(length) = voice_draft {
        let text = tr_f("Voice message {length}", &[("length", &crate::ui::conversation::duration(length))]);
        return Preview { prefix: Some(tr("Draft:")), text, draft: true };
    }
    if let Some(draft) = &room.draft {
        return Preview { prefix: Some(tr("Draft:")), text: one_line(draft), draft: true };
    }
    let Some(message) = &room.last_message else {
        return Preview { prefix: None, text: tr("No messages yet"), draft: false };
    };
    if let Some(event) = &message.system {
        return Preview { prefix: None, text: crate::ui::notes::note(event), draft: false };
    }
    let prefix = if message.own {
        Some(tr("You:"))
    } else if room.peer.is_none() {
        let first = message.author_name.split_whitespace().next().unwrap_or(&message.author_name);
        Some(tr_f("{name}:", &[("name", first)]))
    } else {
        None
    };
    let text = if message.deleted { tr("This message was deleted") } else { described(message) };
    Preview { prefix, text, draft: false }
}

/// The text of a message, or what it carries when it has no text.
pub fn described(message: &ChatMessage) -> String {
    if let Some(poll) = &message.poll {
        return tr_f("Poll: {question}", &[("question", &one_line(&poll.question))]);
    }
    if let Some(event) = &message.event {
        return tr_f("Event: {title}", &[("title", &one_line(&event.info.title))]);
    }
    let text = one_line(&message.text);
    if !text.is_empty() || message.attachments.is_empty() {
        return text;
    }
    let first = &message.attachments[0];
    match first.kind {
        AttachmentKind::Image if message.attachments.len() > 1 => {
            ntr_f("{count} photo", "{count} photos", message.attachments.len() as u32, &[])
        }
        AttachmentKind::Image => tr("Photo"),
        AttachmentKind::Video => tr("Video"),
        AttachmentKind::Voice | AttachmentKind::Audio => {
            let length = crate::ui::conversation::duration(first.duration_ms.unwrap_or(0));
            tr_f("Voice message {length}", &[("length", &length)])
        }
        AttachmentKind::File => first.name.clone().unwrap_or_else(|| tr("File")),
    }
}

fn one_line(text: &str) -> String {
    crate::ui::rich_text::plain(text).split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Fills a list row's slot with the room's widgets. Names and texts come from other devices:
/// plain text only.
pub fn fill(slot: &gtk::Box, row: &RoomRow) {
    crate::ui::clear_box(slot);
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
    lines.append(&preview_line(room, row.voice_draft));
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
    for (shown, icon, said) in state_icons(room) {
        if shown {
            let image = gtk::Image::builder().icon_name(icon).tooltip_text(&said).css_classes(["room-state", "dim-label"]).build();
            image.update_property(&[gtk::accessible::Property::Label(&said)]);
            line.append(&image);
        }
    }
    let time = format::local_of_ms(room.last_activity_ms).map(|moment| format::contextual(&moment, &format::now())).unwrap_or_default();
    let time = gtk::Label::builder().label(time).css_classes(["caption", "numeric", "dim-label", "room-time"]).build();
    if room.unread > 0 {
        time.remove_css_class("dim-label");
        time.add_css_class("unread");
    }
    line.append(&time);
    line
}

/// Pinned, muted and locked, each shown when it applies.
fn state_icons(room: &RoomInfo) -> [(bool, &'static str, String); 3] {
    [
        (room.pinned_at_ms.is_some(), "view-pin-symbolic", tr("Pinned")),
        (room.notifications != NotificationLevel::Every, "notifications-disabled-symbolic", tr("Muted")),
        (room.locked, "system-lock-screen-symbolic", tr("Locked")),
    ]
}

fn preview_line(room: &RoomInfo, voice_draft: Option<u64>) -> gtk::Box {
    let line = gtk::Box::builder().css_classes(["room-preview-line"]).build();
    let preview = preview(room, voice_draft);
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
    if room.unread_mentions > 0 {
        let mention = gtk::Label::builder()
            .label("@")
            .valign(gtk::Align::Center)
            .css_classes(["caption-heading", "unread-badge", "mention-badge"])
            .build();
        mention.set_tooltip_text(Some(&tr("You were mentioned")));
        line.append(&mention);
    }
    if room.unread > 0 || room.marked_unread {
        // Marked unread with nothing new: a dot without a count.
        let count = if room.unread > 0 { room.unread.to_string() } else { String::new() };
        let badge = gtk::Label::builder()
            .label(count)
            .valign(gtk::Align::Center)
            .css_classes(["caption-heading", "numeric", "unread-badge"])
            .build();
        if room.unread == 0 {
            badge.add_css_class("dot");
            badge.set_tooltip_text(Some(&tr("Marked as unread")));
        }
        line.append(&badge);
    }
    line
}

#[cfg(test)]
mod tests {
    use buccanet_sdk::{ChatMessage, RoomPolicy};

    use super::*;

    fn room(peer: Option<&str>, last: Option<(&str, bool)>, draft: Option<&str>) -> RoomInfo {
        let mut room: RoomInfo = serde_json::from_value(serde_json::json!({
            "roomId": "r", "title": "Room", "policy": RoomPolicy::default(), "members": [], "admin": false, "lastSeq": 1, "rules": null
        }))
        .expect("a room");
        room.last_message = last.map(|(author, own)| ChatMessage {
            room_id: "r".into(),
            id: "m".into(),
            seq: 1,
            author_name: author.into(),
            text: "Hello\nthere".into(),
            at: "2026-12-11T12:00:00Z".into(),
            own,
            ..ChatMessage::default()
        });
        room.peer = peer.map(str::to_string);
        room.draft = draft.map(str::to_string);
        room
    }

    #[test]
    fn a_group_names_the_author_by_first_name() {
        let shown = preview(&room(None, Some(("Ada Lovelace", false)), None), None);
        assert_eq!((shown.prefix.as_deref(), shown.text.as_str()), (Some("Ada:"), "Hello there"));
    }

    #[test]
    fn the_person_reads_you_and_a_direct_chat_names_nobody() {
        assert_eq!(preview(&room(None, Some(("Me", true)), None), None).prefix.as_deref(), Some("You:"));
        assert_eq!(preview(&room(Some("p"), Some(("Ada", false)), None), None).prefix, None);
    }

    #[test]
    fn a_draft_takes_the_place_of_the_newest_message() {
        let shown = preview(&room(None, Some(("Ada", false)), Some("half\nwritten")), None);
        assert_eq!(shown, Preview { prefix: Some("Draft:".into()), text: "half written".into(), draft: true });
    }

    #[test]
    fn a_voice_draft_shows_with_its_length() {
        let shown = preview(&room(None, Some(("Ada", false)), Some("half")), Some(5_000));
        assert_eq!(shown, Preview { prefix: Some("Draft:".into()), text: "Voice message 0:05".into(), draft: true });
    }
}
