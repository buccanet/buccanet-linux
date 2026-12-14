//! Contact info: what a direct chat shows in place of a room's details. The other person's
//! profile (photo, name, safety number with Mark as verified), what only this person chooses
//! (notifications, Lock this chat, the look), disappearing messages, Block and Report, and Delete
//! chat; a second page gathers what the chat shared. A direct chat has no members list.

use std::rc::Rc;

use adw::prelude::*;
use buccanet_sdk::RoomInfo;

use super::{details, leaving, member, settings, shared};
use crate::i18n::tr;
use crate::ui::chat::Chat;
use crate::ui::rooms::room_name;

pub fn open(chat: &Rc<Chat>, room: &RoomInfo) {
    let dialog = adw::PreferencesDialog::builder().title(tr("Contact info")).search_enabled(false).build();
    dialog.set_widget_name("contact-info");
    let page = adw::PreferencesPage::builder().title(tr("Contact")).icon_name("avatar-default-symbolic").build();
    // The other person, once they joined; before that the chat shows what this person chooses.
    if let Some(other) = room.members.iter().find(|member| !member.own) {
        page.add(&member::identity(chat, other, true));
        page.add(&member::safety(chat, other));
        page.add(&details::for_you(chat, &dialog, room));
        if room.admin {
            page.add(&settings::group(chat, &dialog, room));
        }
        page.add(&member::safety_actions(chat, dialog.upcast_ref(), room, other));
    } else {
        page.add(&absent(room));
        page.add(&details::for_you(chat, &dialog, room));
    }
    page.add(&leaving::group(chat, &dialog, room));
    dialog.add(&page);
    dialog.add(&shared::page(chat, &dialog, room));
    dialog.present(Some(&chat.toasts));
}

/// The other person's name and where they are, while they are not in the chat: yet to join, or
/// gone. Their safety number waits for their device.
fn absent(room: &RoomInfo) -> adw::PreferencesGroup {
    let name = room_name(room);
    let column = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(8).css_classes(["member-identity"]).build();
    column.append(&adw::Avatar::builder().size(72).text(&name).show_initials(true).build());
    column.append(&gtk::Label::builder().label(&name).css_classes(["title-2"]).build());
    let state = if room.peer_left { tr("Left this chat") } else { tr("Has not joined yet") };
    column.append(&gtk::Label::builder().label(state).css_classes(["dim-label"]).build());
    let group = adw::PreferencesGroup::new();
    group.add(&column);
    group
}
