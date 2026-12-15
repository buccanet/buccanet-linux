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
    /// This device, whose own arrival reads "You joined".
    pub own_device: String,
}

/// The preview line: who wrote, or that it is a draft, an icon of what the message carries,
/// then the text on one line. A note about the room shows apart from what members wrote.
#[derive(Debug, Default, PartialEq)]
pub struct Preview {
    pub prefix: Option<String>,
    pub text: String,
    pub draft: bool,
    pub icon: Option<&'static str>,
    pub system: bool,
}

/// The room's name, or for a direct chat the other person's name.
pub fn room_name(room: &RoomInfo) -> String {
    room.name().unwrap_or_else(|| tr("Untitled room"))
}

/// `voice_draft` is the length of the room's voice draft, when it keeps one.
pub fn preview(room: &RoomInfo, voice_draft: Option<u64>, own_device: &str) -> Preview {
    if room.locked {
        return Preview { text: tr("Locked"), ..Preview::default() };
    }
    if let Some(length) = voice_draft {
        let text = tr_f("Voice message {length}", &[("length", &crate::ui::conversation::duration(length))]);
        return Preview { prefix: Some(tr("Draft:")), text, draft: true, icon: Some(VOICE_ICON), system: false };
    }
    if let Some(draft) = &room.draft {
        return Preview { prefix: Some(tr("Draft:")), text: glimpse(draft), draft: true, ..Preview::default() };
    }
    let Some(message) = &room.last_message else {
        return Preview { text: tr("No messages yet"), ..Preview::default() };
    };
    if let Some(event) = &message.system {
        return Preview { text: crate::ui::notes::note(event, own_device), system: true, ..Preview::default() };
    }
    let prefix = if message.own {
        Some(tr("You:"))
    } else if room.peer.is_none() {
        let first = message.author_name.split_whitespace().next().unwrap_or(&message.author_name);
        Some(tr_f("{name}:", &[("name", first)]))
    } else {
        None
    };
    if message.deleted {
        return Preview { prefix, text: tr("This message was deleted"), ..Preview::default() };
    }
    Preview { prefix, text: glimpse_of(message), icon: kind_icon(message), ..Preview::default() }
}

const VOICE_ICON: &str = "audio-input-microphone-symbolic";
/// The most characters a room's preview line holds.
const GLIMPSE_MAX_CHARS: usize = 100;

/// The icon of what a message carries beyond text: a poll, an event, or its first attachment.
pub fn kind_icon(message: &ChatMessage) -> Option<&'static str> {
    if message.poll.is_some() {
        return Some("view-list-bullet-symbolic");
    }
    if message.event.is_some() {
        return Some("x-office-calendar-symbolic");
    }
    if message.contact.is_some() {
        return Some("avatar-default-symbolic");
    }
    message.attachments.first().map(|attachment| match attachment.kind {
        AttachmentKind::Image => "image-x-generic-symbolic",
        AttachmentKind::Video => "video-x-generic-symbolic",
        AttachmentKind::Voice | AttachmentKind::Audio => VOICE_ICON,
        AttachmentKind::File => "text-x-generic-symbolic",
    })
}

/// The text of a message on one line, or what it carries when it has no text.
pub fn described(message: &ChatMessage) -> String {
    described_as(message, one_line)
}

/// The start of a message for places that show a single short line: the room list and
/// notifications.
pub fn glimpse_of(message: &ChatMessage) -> String {
    described_as(message, glimpse)
}

fn described_as(message: &ChatMessage, line: fn(&str) -> String) -> String {
    if let Some(poll) = &message.poll {
        return tr_f("Poll: {question}", &[("question", &line(&poll.question))]);
    }
    if let Some(event) = &message.event {
        return tr_f("Event: {title}", &[("title", &line(&event.info.title))]);
    }
    if let Some(shared) = &message.contact {
        return tr_f("Contact: {name}", &[("name", &line(&shared.name))]);
    }
    let text = line(&message.text);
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

/// The first line of a text that has words, cut at `GLIMPSE_MAX_CHARS`, with an ellipsis when
/// more follows, in that line or in the next ones. The label and what a screen reader says then
/// hold the start of a long message only.
fn glimpse(text: &str) -> String {
    let mut lines = text.lines().skip_while(|line| line.trim().is_empty());
    let first = lines.next().unwrap_or_default();
    let more_lines = lines.any(|line| !line.trim().is_empty());
    // Style markers and spaces drop out of the line, so a little more than the glimpse is read.
    let read = first.char_indices().nth(GLIMPSE_MAX_CHARS * 2).map_or(first, |(at, _)| &first[..at]);
    let line = one_line(read);
    match line.char_indices().nth(GLIMPSE_MAX_CHARS) {
        Some((at, _)) => format!("{}…", line[..at].trim_end()),
        None if more_lines || read.len() < first.len() => format!("{line}…"),
        None => line,
    }
}

/// What a screen reader says for a room: its name, its preview, and how much waits unread.
pub fn spoken(row: &RoomRow) -> String {
    let room = &row.room;
    let shown = preview(room, row.voice_draft, &row.own_device);
    let mut parts = vec![room_name(room)];
    parts.extend(state_marks(room).into_iter().map(|(_, said)| said));
    parts.push(match &shown.prefix {
        Some(prefix) => format!("{prefix} {}", shown.text),
        None => shown.text,
    });
    if room.unread > 0 {
        parts.push(ntr_f("{count} unread message", "{count} unread messages", room.unread, &[]));
    } else if room.marked_unread {
        parts.push(tr("Marked unread"));
    }
    parts.join(". ")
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
    lines.append(&preview_line(row));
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
    for (mark, said) in state_marks(room) {
        let shown: gtk::Widget = match mark {
            Mark::Icon(icon) => gtk::Image::builder().icon_name(icon).build().upcast(),
            Mark::Text(text) => gtk::Label::builder().label(text).css_classes(["caption-heading", "mentions-only"]).build().upcast(),
        };
        shown.add_css_class("room-state");
        shown.add_css_class("dim-label");
        shown.set_tooltip_text(Some(&said));
        shown.update_property(&[gtk::accessible::Property::Label(&said)]);
        line.append(&shown);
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

/// A mark beside a room's name: an icon, or a short text such as the @ of mentions only.
enum Mark {
    Icon(&'static str),
    Text(&'static str),
}

/// Pinned, muted, mentions only and locked, each with what it says, shown when it applies. The
/// @ of mentions only is muted, apart from the @ badge of an unread mention.
fn state_marks(room: &RoomInfo) -> Vec<(Mark, String)> {
    let mentions_only = room.notifications == NotificationLevel::Mentions;
    let marks = [
        (room.pinned_at_ms.is_some(), Mark::Icon("view-pin-symbolic"), tr("Pinned")),
        (room.notifications != NotificationLevel::Every, Mark::Icon("notifications-disabled-symbolic"), tr("Muted")),
        (mentions_only, Mark::Text("@"), tr("Mentions only")),
        (room.locked, Mark::Icon("system-lock-screen-symbolic"), tr("Locked")),
    ];
    marks.into_iter().filter(|(shown, _, _)| *shown).map(|(_, mark, said)| (mark, said)).collect()
}

fn preview_line(row: &RoomRow) -> gtk::Box {
    let line = gtk::Box::builder().css_classes(["room-preview-line"]).build();
    let preview = preview(&row.room, row.voice_draft, &row.own_device);
    if let Some(prefix) = &preview.prefix {
        let label = gtk::Label::builder().label(prefix).max_width_chars(12).ellipsize(gtk::pango::EllipsizeMode::End).build();
        label.add_css_class(if preview.draft { "draft-prefix" } else { "dim-label" });
        line.append(&label);
    }
    if let Some(icon) = preview.icon {
        line.append(&gtk::Image::builder().icon_name(icon).pixel_size(14).css_classes(["dim-label", "preview-icon"]).build());
    }
    let text = gtk::Label::builder()
        .label(&preview.text)
        .hexpand(true)
        .xalign(0.0)
        .ellipsize(gtk::pango::EllipsizeMode::End)
        .single_line_mode(true)
        .css_classes(["dim-label"])
        .build();
    if preview.system {
        text.add_css_class("system-preview");
    }
    line.append(&text);
    for badge in badges(&row.room) {
        line.append(&badge);
    }
    line
}

/// The @ when the person was mentioned, then the unread count, or a dot when marked unread.
fn badges(room: &RoomInfo) -> Vec<gtk::Label> {
    let mut shown = Vec::new();
    if room.unread_mentions > 0 {
        let mention = gtk::Label::builder()
            .label("@")
            .valign(gtk::Align::Center)
            .css_classes(["caption-heading", "unread-badge", "mention-badge"])
            .build();
        mention.set_tooltip_text(Some(&tr("You were mentioned")));
        shown.push(mention);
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
        shown.push(badge);
    }
    shown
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
        let shown = preview(&room(None, Some(("Ada Lovelace", false)), None), None, "me");
        assert_eq!((shown.prefix.as_deref(), shown.text.as_str()), (Some("Ada:"), "Hello…"));
    }

    #[test]
    fn the_person_reads_you_and_a_direct_chat_names_nobody() {
        assert_eq!(preview(&room(None, Some(("Me", true)), None), None, "me").prefix.as_deref(), Some("You:"));
        assert_eq!(preview(&room(Some("p"), Some(("Ada", false)), None), None, "me").prefix, None);
    }

    #[test]
    fn a_draft_takes_the_place_of_the_newest_message() {
        let shown = preview(&room(None, Some(("Ada", false)), Some("half\nwritten")), None, "me");
        assert_eq!(shown, Preview { prefix: Some("Draft:".into()), text: "half…".into(), draft: true, ..Preview::default() });
    }

    #[test]
    fn a_long_message_previews_as_its_first_line_cut_short() {
        let unbroken = glimpse(&"e".repeat(16_000));
        assert_eq!((unbroken.chars().count(), unbroken.ends_with('…')), (GLIMPSE_MAX_CHARS + 1, true));
        assert_eq!(glimpse("\n  \nfirst *line*\nsecond"), "first line…");
        assert_eq!(glimpse("only line\n\n"), "only line");
        let accents = glimpse(&"é".repeat(150));
        assert_eq!(accents.chars().count(), GLIMPSE_MAX_CHARS + 1);
        assert_eq!(glimpse("short"), "short");
    }

    #[test]
    fn a_voice_draft_shows_with_its_length() {
        let shown = preview(&room(None, Some(("Ada", false)), Some("half")), Some(5_000), "me");
        let expected = Preview {
            prefix: Some("Draft:".into()),
            text: "Voice message 0:05".into(),
            draft: true,
            icon: Some(VOICE_ICON),
            system: false,
        };
        assert_eq!(shown, expected);
    }

    #[test]
    fn a_photo_carries_its_icon() {
        let mut photo = room(None, Some(("Ada", false)), None);
        if let Some(message) = photo.last_message.as_mut() {
            message.text.clear();
            message.attachments = vec![
                serde_json::from_value(serde_json::json!({
                    "id": "a", "kind": "image", "mime": "image/jpeg", "size": 1, "state": "ready", "done": 1, "total": 1
                }))
                .expect("an attachment"),
            ];
        }
        let shown = preview(&photo, None, "me");
        assert_eq!((shown.icon, shown.text.as_str()), (Some("image-x-generic-symbolic"), "Photo"));
    }

    #[test]
    fn a_mentions_only_room_says_so_apart_from_muted() {
        let mut quiet = room(None, None, None);
        quiet.notifications = NotificationLevel::Mentions;
        let said: Vec<String> = state_marks(&quiet).into_iter().map(|(_, said)| said).collect();
        assert_eq!(said, vec!["Muted".to_string(), "Mentions only".to_string()]);
        quiet.notifications = NotificationLevel::Off;
        assert!(!state_marks(&quiet).iter().any(|(mark, _)| matches!(mark, Mark::Text(_))));
    }
}
