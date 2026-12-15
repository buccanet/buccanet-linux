//! A member's sheet, opened from their photo or name beside a message, a mention or the room's
//! members: photo, name and role, Message and the contact action, the safety number shared by the
//! two devices with Mark as verified, silencing in this group, admin actions offered by role, and
//! Block and Report, each confirmed first.

use std::rc::Rc;

use adw::prelude::*;
use buccanet_sdk::{DeviceKind, MemberInfo, RoomInfo};
use gtk::glib;

use super::report;
use crate::i18n::{tr, tr_f};
use crate::session::on_runtime;
use crate::ui::chat::Chat;
use crate::ui::{contacts, plain_toast};

const SHEET_WIDTH: i32 = 420;
const SHEET_HEIGHT: i32 = 640;
const AVATAR_SIZE: i32 = 72;
/// Digits per group of the safety number, and groups per line.
const GROUP_DIGITS: usize = 5;
const GROUPS_PER_LINE: usize = 4;

/// Opens the sheet of a member of the open room, by device id.
pub fn member_sheet(chat: &Rc<Chat>, device_id: &str) {
    let Some(room) = chat.open_room_info() else { return };
    let Some(member) = room.members.iter().find(|member| member.device_id == device_id).cloned() else { return };
    let page = adw::PreferencesPage::new();
    let dialog = adw::Dialog::builder().title(&member.name).content_width(SHEET_WIDTH).content_height(SHEET_HEIGHT).build();
    let view = adw::ToolbarView::new();
    view.add_top_bar(&adw::HeaderBar::new());
    view.set_content(Some(&page));
    dialog.set_child(Some(&view));
    page.add(&identity(chat, &member, room.peer.is_some()));
    if !member.own {
        if let Some(actions) = person_actions(chat, &dialog, &member) {
            page.add(&actions);
        }
        page.add(&safety(chat, &member));
        page.add(&in_room(chat, &dialog, &room, &member));
        page.add(&safety_actions(chat, &dialog, &room, &member));
    }
    dialog.present(Some(&chat.toasts));
}

/// Groups the digits of a safety number by five, four groups to a line.
pub fn grouped(number: &str) -> String {
    let digits: Vec<char> = number.chars().filter(char::is_ascii_digit).collect();
    let groups: Vec<String> = digits.chunks(GROUP_DIGITS).map(|group| group.iter().collect()).collect();
    groups.chunks(GROUPS_PER_LINE).map(|line| line.join(" ")).collect::<Vec<_>>().join("\n")
}

fn role(member: &MemberInfo) -> String {
    match (member.kind == DeviceKind::Agent, member.admin) {
        (true, true) => tr("Agent, group admin"),
        (true, false) => tr("Agent"),
        (false, true) => tr("Person, group admin"),
        (false, false) => tr("Person"),
    }
}

/// The member's photo, name and what they are; `direct` leaves out a role, which a direct
/// chat does not have.
pub(super) fn identity(chat: &Rc<Chat>, member: &MemberInfo, direct: bool) -> adw::PreferencesGroup {
    let group = adw::PreferencesGroup::new();
    let column = gtk::Box::builder().orientation(gtk::Orientation::Vertical).css_classes(["member-identity"]).build();
    let avatar = adw::Avatar::builder().size(AVATAR_SIZE).text(&member.name).show_initials(true).build();
    load_photo(chat, member, &avatar);
    column.append(&avatar);
    let name = gtk::Box::builder().halign(gtk::Align::Center).css_classes(["member-name"]).build();
    name.append(&gtk::Label::builder().label(&member.name).css_classes(["title-2"]).build());
    if member.verified {
        let mark = gtk::Image::builder().icon_name("security-high-symbolic").tooltip_text(tr("Verified")).css_classes(["accent"]).build();
        name.append(&mark);
    }
    column.append(&name);
    let subtitle = match (member.own, direct, member.kind == DeviceKind::Agent) {
        (true, _, _) => tr("One of your devices"),
        (false, true, true) => tr("Agent"),
        (false, true, false) => tr("Person"),
        (false, false, _) => role(member),
    };
    column.append(&gtk::Label::builder().label(subtitle).css_classes(["dim-label"]).build());
    group.add(&column);
    group
}

/// Puts the member's photo in `avatar` once read, when the member shares one with this room.
pub(super) fn load_photo(chat: &Rc<Chat>, member: &MemberInfo, avatar: &adw::Avatar) {
    let Some(photo) = member.photo.clone() else { return };
    let (client, avatar) = (chat.client.clone(), avatar.clone());
    glib::spawn_future_local(async move {
        let Some(bytes) = on_runtime(async move { client.photo(&photo).await }).await else { return };
        if let Ok(texture) = gtk::gdk::Texture::from_bytes(&glib::Bytes::from_owned(bytes)) {
            avatar.set_custom_image(Some(&texture));
        }
    });
}

/// The 60 digits both devices compute from their keys, and the switch that marks the member
/// verified on every device of the person.
pub(super) fn safety(chat: &Rc<Chat>, member: &MemberInfo) -> adw::PreferencesGroup {
    let group = adw::PreferencesGroup::builder()
        .title(tr("Safety number"))
        .description(tr_f(
            "Compare these digits with the ones {name} sees for you, in person or on a call. When they match, nobody sits between you.",
            &[("name", &member.name)],
        ))
        .build();
    let digits =
        gtk::Label::builder().selectable(true).justify(gtk::Justification::Center).css_classes(["safety-number", "monospace"]).build();
    digits.set_widget_name("safety-number");
    // A row of its own, so it reads before the switch in one list.
    group.add(&adw::PreferencesRow::builder().child(&digits).activatable(false).build());
    let verified = adw::SwitchRow::builder().title(tr("Mark as verified")).active(member.verified).build();
    verified.set_widget_name("verified");
    group.add(&verified);
    let (client, device_id) = (chat.client.clone(), member.device_id.clone());
    glib::spawn_future_local(async move {
        let device = device_id.clone();
        if let Ok(number) = on_runtime(async move { client.safety_number(&device).await }).await {
            digits.set_label(&grouped(&number));
        }
    });
    let (chat, device_id) = (chat.clone(), member.device_id.clone());
    verified.connect_active_notify(move |row| {
        let (client, device, on, chat) = (chat.client.clone(), device_id.clone(), row.is_active(), chat.clone());
        glib::spawn_future_local(async move {
            if let Err(error) = on_runtime(async move { client.set_verified(&device, on).await }).await {
                chat.toasts.add_toast(plain_toast(&crate::ui::failure_text(&error)));
            }
        });
    });
    group
}

/// Message, and Add contact or Remove contact, for a member whose person is known and is not
/// this person.
fn person_actions(chat: &Rc<Chat>, dialog: &adw::Dialog, member: &MemberInfo) -> Option<adw::PreferencesGroup> {
    let person = member.person_id.clone()?;
    if contacts::is_own(chat, member) {
        return None;
    }
    let group = adw::PreferencesGroup::new();
    let message = adw::ButtonRow::builder().title(tr("Message")).build();
    message.set_widget_name("member-message");
    let (handler, sheet, shown) = (chat.clone(), dialog.clone(), person.clone());
    message.connect_activated(move |_| {
        sheet.close();
        contacts::open_direct(&handler, shown.clone());
    });
    group.add(&message);
    let contact = adw::ButtonRow::builder().build();
    contact.set_widget_name("member-contact");
    show_contact(&contact, contacts::is_contact(chat, &person));
    let (handler, sheet, name) = (chat.clone(), dialog.clone(), member.name.clone());
    contact.connect_activated(move |row| {
        let shown = row.clone();
        if contacts::is_contact(&handler, &person) {
            contacts::confirm_removal(&handler, &sheet, person.clone(), &name, move || show_contact(&shown, false));
        } else {
            row.set_sensitive(false);
            contacts::add_person(&handler, person.clone(), name.clone(), move |added| {
                shown.set_sensitive(true);
                show_contact(&shown, added);
            });
        }
    });
    group.add(&contact);
    Some(group)
}

fn show_contact(row: &adw::ButtonRow, contact: bool) {
    row.set_title(&if contact { tr("Remove contact") } else { tr("Add contact") });
}

/// Silencing, and what an admin may do to the member.
fn in_room(chat: &Rc<Chat>, dialog: &adw::Dialog, room: &RoomInfo, member: &MemberInfo) -> adw::PreferencesGroup {
    let group = adw::PreferencesGroup::builder().title(tr("In this group")).build();
    let silenced = adw::SwitchRow::builder()
        .title(tr("Silence"))
        .subtitle(tr("Their messages do not notify you in this group."))
        .active(member.silenced)
        .build();
    let (handler, room_id, device_id) = (chat.clone(), room.room_id.clone(), member.device_id.clone());
    silenced.connect_active_notify(move |row| {
        let (client, room, device, on) = (handler.client.clone(), room_id.clone(), device_id.clone(), row.is_active());
        glib::spawn_future_local(async move {
            let _ = on_runtime(async move { client.set_member_silenced(&room, &device, on).await }).await;
        });
    });
    group.add(&silenced);
    if super::manages(room) {
        super::admin_rows(chat, dialog, room, member).into_iter().for_each(|row| group.add(&row));
    }
    group
}

/// Block and Report, two separate actions, each saying what it does before doing it.
pub(super) fn safety_actions(chat: &Rc<Chat>, dialog: &adw::Dialog, room: &RoomInfo, member: &MemberInfo) -> adw::PreferencesGroup {
    let group = adw::PreferencesGroup::new();
    let block = adw::ButtonRow::builder().title(tr("Block")).build();
    block.add_css_class("destructive-action");
    block.set_widget_name("block");
    block.set_sensitive(member.person_id.is_some());
    let (handler, sheet, shown, room_id) = (chat.clone(), dialog.clone(), member.clone(), room.room_id.clone());
    block.connect_activated(move |_| report::confirm_block(&handler, Some(&sheet), &room_id, &shown));
    let report_row = adw::ButtonRow::builder().title(tr("Report")).build();
    report_row.add_css_class("destructive-action");
    report_row.set_widget_name("report");
    let (handler, sheet, shown, room_id) = (chat.clone(), dialog.clone(), member.clone(), room.room_id.clone());
    report_row.connect_activated(move |_| report::open(&handler, Some(&sheet), &room_id, &shown));
    group.add(&block);
    group.add(&report_row);
    group
}

#[cfg(test)]
mod tests {
    use super::grouped;

    #[test]
    fn sixty_digits_read_as_three_lines_of_four_groups() {
        let number: String = (0..60).map(|index| char::from(b'0' + (index % 10) as u8)).collect();
        let shown = grouped(&number);
        assert_eq!(shown.lines().count(), 3);
        assert_eq!(shown.lines().next(), Some("01234 56789 01234 56789"));
    }
}
