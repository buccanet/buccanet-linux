//! Leaving a group one is the only admin of: the person names a new group admin first, as
//! WhatsApp asks, and leaves once that member holds the role.

use std::cell::RefCell;
use std::rc::Rc;

use adw::prelude::*;
use buccanet_sdk::RoomInfo;
use gtk::glib;

use crate::i18n::tr;
use crate::session::on_runtime;
use crate::ui::chat::Chat;

/// Whether this device is the group's only admin while others remain.
pub fn needed(room: &RoomInfo) -> bool {
    let others = room.members.iter().any(|member| !member.own);
    room.admin && room.peer.is_none() && !room.devices && others && !room.members.iter().any(|member| member.admin && !member.own)
}

/// Asks which member becomes group admin; Leave makes them admin, then leaves.
pub fn ask(chat: &Rc<Chat>, sheet: &adw::PreferencesDialog, room: &RoomInfo) {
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
    let dialog = adw::AlertDialog::new(
        Some(&tr("Choose a new group admin")),
        Some(&tr("You're the only admin of this group. The member you choose becomes group admin, then you leave.")),
    );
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
        let left = on_runtime(async move {
            client.set_admin(&room_id, &device_id, true).await?;
            client.leave_room(&room_id).await
        })
        .await;
        match left {
            Ok(()) => {
                sheet.close();
                chat.refresh_rooms().await;
            }
            Err(error) => super::leaving::refused(&sheet, &crate::ui::failure_text(&error)),
        }
    });
}
