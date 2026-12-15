//! Leaving a group one is the only admin of: the person names a new group admin first, as
//! WhatsApp asks. The core hands that member an admin key the relay knows, so they act as admin
//! once the person is gone; a member who cannot take the role over yet is refused, and the
//! person picks another.

use std::cell::RefCell;
use std::rc::Rc;

use adw::prelude::*;
use buccanet_sdk::{RoomInfo, SUCCESSOR_NOT_READY_CODE};
use gtk::glib;

use crate::i18n::tr;
use crate::session::on_runtime;
use crate::ui::chat::Chat;

/// Whether this device is the group's only admin while others remain.
pub fn needed(room: &RoomInfo) -> bool {
    let others = room.members.iter().any(|member| !member.own);
    room.admin && room.peer.is_none() && !room.devices && others && !room.members.iter().any(|member| member.admin && !member.own)
}

/// Asks which member becomes group admin; Leave hands them the role, then leaves. `refused`
/// says why the member chosen before could not take it.
pub fn ask(chat: &Rc<Chat>, sheet: &adw::PreferencesDialog, room: &RoomInfo, refused: Option<&str>) {
    let list = gtk::ListBox::builder().css_classes(["boxed-list"]).selection_mode(gtk::SelectionMode::None).build();
    list.set_widget_name("new-admin");
    let chosen = Rc::new(RefCell::new(None::<String>));
    let mut first: Option<gtk::CheckButton> = None;
    for member in room.members.iter().filter(|member| !member.own) {
        let pick = gtk::CheckButton::builder().valign(gtk::Align::Center).build();
        pick.set_group(first.as_ref());
        let row = adw::ActionRow::builder().title(&member.name).activatable_widget(&pick).build();
        row.add_prefix(&pick);
        let (chosen, device_id) = (chosen.clone(), member.device_id.clone());
        pick.connect_toggled(move |pick| {
            if pick.is_active() {
                chosen.replace(Some(device_id.clone()));
            }
        });
        if first.is_none() {
            pick.set_active(true);
            first = Some(pick);
        }
        list.append(&row);
    }
    let why = tr("You're the only admin of this group. The member you choose becomes group admin, then you leave.");
    let body = match refused {
        Some(reason) => format!("{reason}\n\n{}", tr("Choose another member, or try again later.")),
        None => why,
    };
    let dialog = adw::AlertDialog::new(Some(&tr("Choose a new group admin")), Some(&body));
    dialog.set_extra_child(Some(&list));
    dialog.add_responses(&[("stay", &tr("Stay")), ("leave", &tr("Make admin and leave"))]);
    dialog.set_response_appearance("leave", adw::ResponseAppearance::Destructive);
    dialog.set_close_response("stay");
    let (chat, parent, room_id) = (chat.clone(), sheet.clone(), room.room_id.clone());
    dialog.connect_response(Some("leave"), move |_, _| {
        if let Some(device_id) = chosen.borrow().clone() {
            hand_over_and_leave(&chat, &parent, room_id.clone(), device_id);
        }
    });
    dialog.present(Some(sheet));
}

fn hand_over_and_leave(chat: &Rc<Chat>, sheet: &adw::PreferencesDialog, room_id: String, device_id: String) {
    let (chat, client, sheet) = (chat.clone(), chat.client.clone(), sheet.clone());
    glib::spawn_future_local(async move {
        let room = room_id.clone();
        let left = on_runtime(async move { client.leave_room_handing_over(&room, &device_id).await }).await;
        match left {
            Ok(()) => {
                sheet.close();
                chat.refresh_rooms().await;
            }
            Err(error) => {
                // A member who cannot take the role over yet leaves the choice open; anything
                // else keeps the person in the group and says why.
                let shown = chat.rooms.borrow().iter().find(|room| room.room_id == room_id).cloned();
                match (error.code(), shown) {
                    (Some(SUCCESSOR_NOT_READY_CODE), Some(room)) => ask(&chat, &sheet, &room, Some(&crate::ui::failure_text(&error))),
                    _ => super::leaving::refused(&sheet, &crate::ui::failure_text(&error)),
                }
            }
        }
    });
}
