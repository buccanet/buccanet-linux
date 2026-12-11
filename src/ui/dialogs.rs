//! New room, join, invite and people, as libadwaita dialogs, and the pieces other dialogs share.

use std::rc::Rc;

use adw::prelude::*;
use buccanet_sdk::{DeviceKind, MemberInfo, PendingJoin, RoomPolicy, invite_message};
use gtk::glib;

use super::chat::Chat;
use super::plain_toast;
use crate::i18n::{tr, tr_f};
use crate::session::on_runtime;

/// One entry field in a boxed list; Enter in it answers the dialog's default response.
pub fn entry_list(field: &str, name: &str) -> (gtk::ListBox, adw::EntryRow) {
    let entry = adw::EntryRow::builder().title(field).activates_default(true).build();
    entry.set_widget_name(name);
    let list = gtk::ListBox::builder().css_classes(["boxed-list"]).build();
    list.append(&entry);
    (list, entry)
}

/// Closes the dialog a button sits in, before the button's action changes the view behind it.
pub fn close_dialog_of(button: &gtk::Button) {
    if let Some(dialog) = button.ancestor(adw::AlertDialog::static_type()).and_downcast::<adw::AlertDialog>() {
        dialog.close();
    }
}

fn entry_dialog(heading: &str, body: &str, field: &str, name: &str, confirm: &str) -> (adw::AlertDialog, adw::EntryRow) {
    let dialog = adw::AlertDialog::new(Some(heading), Some(body));
    let (list, entry) = entry_list(field, name);
    dialog.set_extra_child(Some(&list));
    dialog.add_responses(&[("cancel", &tr("Cancel")), ("confirm", confirm)]);
    dialog.set_response_appearance("confirm", adw::ResponseAppearance::Suggested);
    dialog.set_default_response(Some("confirm"));
    (dialog, entry)
}

pub fn toast(chat: &Chat, text: &str) {
    chat.toasts.add_toast(plain_toast(text));
}

pub fn new_room(chat: &Rc<Chat>) {
    let (dialog, entry) = entry_dialog(&tr("New room"), &tr("Joins wait for your approval."), &tr("Name"), "room-title", &tr("Create"));
    let field = entry.clone();
    let handler = chat.clone();
    dialog.connect_response(Some("confirm"), move |_, _| {
        let title = entry.text().trim().to_string();
        let chat = handler.clone();
        glib::spawn_future_local(async move {
            let client = chat.client.clone();
            let title = (!title.is_empty()).then_some(title);
            match on_runtime(async move { client.create_room(title, RoomPolicy::default()).await }).await {
                Ok(room) => {
                    chat.refresh_rooms().await;
                    chat.open_room(&room.room_id, true);
                }
                Err(error) => toast(&chat, &super::failure_text(&error)),
            }
        });
    });
    dialog.present(Some(&chat.toasts));
    focus_later(&field);
}

pub fn join(chat: &Rc<Chat>) {
    let (dialog, entry) = entry_dialog(
        &tr("Join a room"),
        &tr("An admin lets you in; the room appears as soon as they do."),
        &tr("Invite link"),
        "invite-link",
        &tr("Ask to join"),
    );
    let field = entry.clone();
    let handler = chat.clone();
    dialog.connect_response(Some("confirm"), move |_, _| {
        let link = entry.text().trim().to_string();
        let chat = handler.clone();
        glib::spawn_future_local(async move {
            let client = chat.client.clone();
            match on_runtime(async move { client.join(&link).await }).await {
                Ok(_) => toast(&chat, &tr("Join requested.")),
                Err(error) => toast(&chat, &super::failure_text(&error)),
            }
        });
    });
    dialog.present(Some(&chat.toasts));
    focus_later(&field);
}

/// Puts the keyboard in the dialog's field once the dialog is shown (it focuses its default
/// button while opening), so typing and Enter work right away.
pub fn focus_later(field: &adw::EntryRow) {
    let field = field.clone();
    glib::idle_add_local_once(move || {
        field.grab_focus();
    });
}

pub fn invite(chat: &Rc<Chat>) {
    let Some(room) = chat.selected.borrow().clone() else {
        return;
    };
    let chat = chat.clone();
    glib::spawn_future_local(async move {
        let client = chat.client.clone();
        let link = match on_runtime(async move { client.create_invite(&room).await }).await {
            Ok(link) => link,
            Err(error) => return toast(&chat, &super::failure_text(&error)),
        };
        let dialog = adw::AlertDialog::new(
            Some(&tr("Invite to this room")),
            Some(&tr_f(
                "Send this link to a person. Copy invite also copies the command an AI agent runs to join.\n\n{link}",
                &[("link", &link)],
            )),
        );
        dialog.add_responses(&[("close", &tr("Close")), ("copy", &tr("Copy invite"))]);
        dialog.set_response_appearance("copy", adw::ResponseAppearance::Suggested);
        let clipboard_owner = chat.toasts.clone();
        // The whole link travels, with its fragment: it holds the admins' keys that seal the join request.
        let message = invite_message(&link);
        dialog.connect_response(Some("copy"), move |_, _| clipboard_owner.clipboard().set_text(&message));
        dialog.present(Some(&chat.toasts));
    });
}

pub fn people(chat: &Rc<Chat>) {
    let Some(room_id) = chat.selected.borrow().clone() else {
        return;
    };
    let Some(room) = chat.rooms.borrow().iter().find(|room| room.room_id == room_id).cloned() else {
        return;
    };
    let list = gtk::ListBox::builder().css_classes(["boxed-list"]).build();
    for request in chat.pending.borrow().iter().filter(|request| request.room_id == room_id) {
        list.append(&pending_row(chat, &room_id, request));
    }
    let dialog = adw::AlertDialog::new(
        Some(&tr("People")),
        Some(&tr("Messages and names are end to end encrypted with MLS. The relay stores sealed messages and knows no member list.")),
    );
    for member in &room.members {
        list.append(&member_row(chat, &dialog, member));
    }
    dialog.set_extra_child(Some(&list));
    dialog.add_response("close", &tr("Close"));
    dialog.present(Some(&chat.toasts));
}

/// A member with the contact action; activating the row opens the member's sheet.
fn member_row(chat: &Rc<Chat>, dialog: &adw::AlertDialog, member: &MemberInfo) -> adw::ActionRow {
    let row = member_line(member);
    if let Some(action) = super::contacts::member_action(chat, member) {
        row.add_suffix(&action);
    }
    if member.verified {
        row.add_suffix(&gtk::Image::builder().icon_name("security-high-symbolic").tooltip_text(tr("Verified")).build());
    }
    row.set_activatable(true);
    let (chat, dialog, device_id) = (chat.clone(), dialog.clone(), member.device_id.clone());
    row.connect_activated(move |_| {
        dialog.close();
        super::room_info::member_sheet(&chat, &device_id);
    });
    row
}

/// Names are chosen by the devices that join, so rows show them as plain text.
fn member_line(member: &MemberInfo) -> adw::ActionRow {
    let role = match (member.kind == DeviceKind::Agent, member.admin) {
        (true, true) => tr("agent, admin"),
        (true, false) => tr("agent"),
        (false, true) => tr("person, admin"),
        (false, false) => tr("person"),
    };
    adw::ActionRow::builder().title(&member.name).subtitle(role).use_markup(false).build()
}

fn pending_row(chat: &Rc<Chat>, room_id: &str, request: &PendingJoin) -> adw::ActionRow {
    let row = adw::ActionRow::builder().title(tr_f("{name} asks to join", &[("name", &request.name)])).use_markup(false).build();
    let approve = gtk::Button::builder().label(tr("Let in")).css_classes(["suggested-action"]).valign(gtk::Align::Center).build();
    let (chat, room_id, request_id) = (chat.clone(), room_id.to_string(), request.request_id.clone());
    approve.connect_clicked(move |button| {
        button.set_sensitive(false);
        let (chat, room_id, request_id) = (chat.clone(), room_id.clone(), request_id.clone());
        glib::spawn_future_local(async move {
            let client = chat.client.clone();
            let (room, request) = (room_id.clone(), request_id.clone());
            match on_runtime(async move { client.approve(&room, &request).await }).await {
                Ok(()) => chat.pending.borrow_mut().retain(|pending| pending.request_id != request_id),
                Err(error) => toast(&chat, &super::failure_text(&error)),
            }
            chat.refresh_rooms().await;
        });
    });
    row.add_suffix(&approve);
    row
}
