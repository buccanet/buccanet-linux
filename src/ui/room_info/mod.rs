//! About a room and its members: the room's details and what it shared, the member sheet, and
//! what an admin may do to a member.

mod contact_info;
mod details;
mod group_settings;
mod invite_links;
mod leaving;
mod member;
pub mod report;
pub mod rows;
mod settings;
mod shared;
mod successor;

use std::rc::Rc;

use adw::prelude::*;
use buccanet_sdk::{MemberInfo, RoomInfo};
use gtk::glib;

use crate::i18n::{tr, tr_f};
use crate::session::on_runtime;
use crate::ui::chat::Chat;
use crate::ui::plain_toast;
pub use details::open as open_details;
pub use member::member_sheet;

/// Whether this device runs the room as its admin: a direct chat and the person's devices room
/// have no roles to give, members to remove, or name, photo and settings to change.
pub fn manages(room: &RoomInfo) -> bool {
    room.admin && room.peer.is_none() && !room.devices
}

/// Make or stop being an admin, and remove from the room, for an admin looking at a member.
pub fn admin_rows(chat: &Rc<Chat>, dialog: &adw::Dialog, room: &RoomInfo, member: &MemberInfo) -> Vec<adw::ButtonRow> {
    let role = adw::ButtonRow::builder().title(if member.admin { tr("Dismiss as admin") } else { tr("Make group admin") }).build();
    role.set_widget_name("member-role");
    let (handler, sheet, room_id, device_id, admin) =
        (chat.clone(), dialog.clone(), room.room_id.clone(), member.device_id.clone(), !member.admin);
    role.connect_activated(move |_| {
        sheet.close();
        let (chat, client, room, device) = (handler.clone(), handler.client.clone(), room_id.clone(), device_id.clone());
        glib::spawn_future_local(async move {
            if let Err(error) = on_runtime(async move { client.set_admin(&room, &device, admin).await }).await {
                chat.toasts.add_toast(plain_toast(&crate::ui::failure_text(&error)));
            }
            chat.refresh_rooms().await;
        });
    });
    let remove = adw::ButtonRow::builder().title(tr("Remove from group")).build();
    remove.set_widget_name("member-remove");
    remove.add_css_class("destructive-action");
    let (handler, sheet, room_id, shown) = (chat.clone(), dialog.clone(), room.room_id.clone(), member.clone());
    remove.connect_activated(move |_| confirm_removal(&handler, &sheet, &room_id, &shown));
    vec![role, remove]
}

fn confirm_removal(chat: &Rc<Chat>, sheet: &adw::Dialog, room_id: &str, member: &MemberInfo) {
    let ask = adw::AlertDialog::new(
        Some(&tr_f("Remove {name} from the group?", &[("name", &member.name)])),
        Some(&tr("They stop receiving this group's messages. They can ask to join again with an invite link.")),
    );
    ask.add_responses(&[("cancel", &tr("Cancel")), ("remove", &tr("Remove"))]);
    ask.set_response_appearance("remove", adw::ResponseAppearance::Destructive);
    ask.set_close_response("cancel");
    let (chat_handle, sheet, room_id, device_id) = (chat.clone(), sheet.clone(), room_id.to_string(), member.device_id.clone());
    ask.connect_response(Some("remove"), move |_, _| {
        sheet.close();
        let (chat, client, room, device) = (chat_handle.clone(), chat_handle.client.clone(), room_id.clone(), device_id.clone());
        glib::spawn_future_local(async move {
            if let Err(error) = on_runtime(async move { client.remove_member(&room, &device).await }).await {
                chat.toasts.add_toast(plain_toast(&crate::ui::failure_text(&error)));
            }
            chat.refresh_rooms().await;
        });
    });
    ask.present(Some(&chat.toasts));
}
