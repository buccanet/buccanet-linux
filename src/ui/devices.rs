//! This person's devices: the list, the link that adds one, the code a new device shows, letting
//! a waiting device in once both screens show the same code, and unlinking.

use std::rc::Rc;

use adw::prelude::*;
use buccanet_sdk::{DeviceInfo, PendingJoin};
use gtk::glib;

use super::chat::Chat;
use super::dialogs::{entry_list, focus_later, toast};
use crate::i18n::{tr, tr_f};
use crate::session::on_runtime;

/// The Devices dialog: the devices with Unlink, the waiting devices with their codes, a field
/// for a device link opened on this computer, and the button that copies a new device link.
pub fn open(chat: &Rc<Chat>) {
    let list = gtk::ListBox::builder().css_classes(["boxed-list"]).selection_mode(gtk::SelectionMode::None).build();
    list.set_widget_name("devices");
    fill(chat, &list);
    let (fields, entry) = entry_list(&tr("Device link from your other device"), "device-link");
    let column = gtk::Box::builder().orientation(gtk::Orientation::Vertical).css_classes(["dialog-column"]).build();
    column.append(&list);
    column.append(&fields);
    let dialog = adw::AlertDialog::new(
        Some(&tr("Devices")),
        Some(&tr("Your devices share your contacts and direct chats. A new device joins once both screens show the same code.")),
    );
    dialog.set_extra_child(Some(&column));
    dialog.add_responses(&[("close", &tr("Close")), ("link", &tr("_Link a device")), ("join", &tr("Join as a device"))]);
    dialog.set_response_appearance("join", adw::ResponseAppearance::Suggested);
    dialog.set_default_response(Some("join"));
    dialog.set_response_enabled("join", false);
    let field = dialog.clone();
    entry.connect_changed(move |entry| field.set_response_enabled("join", !entry.text().trim().is_empty()));
    let (handler, link) = (chat.clone(), entry.clone());
    dialog.connect_response(Some("join"), move |_, _| join_as_device(&handler, link.text().trim().to_string()));
    let handler = chat.clone();
    dialog.connect_response(Some("link"), move |_, _| copy_device_link(&handler));
    *chat.panels.devices.borrow_mut() = Some(list);
    let handler = chat.clone();
    dialog.connect_closed(move |_| *handler.panels.devices.borrow_mut() = None);
    dialog.present(Some(&chat.toasts));
    focus_later(&entry);
}

/// Keeps the device list and redraws the open dialog. Once this computer counts more than
/// itself, a code it showed was accepted, so the code dialog closes.
pub fn updated(chat: &Rc<Chat>, devices: Vec<DeviceInfo>) {
    let linked = devices.len() > 1;
    *chat.devices.borrow_mut() = devices;
    redraw(chat);
    let shown = chat.panels.code.borrow().clone();
    if let (true, Some(dialog)) = (linked, shown) {
        dialog.close();
        toast(chat, &tr("This computer is now one of your devices."));
    }
}

pub async fn load(chat: &Rc<Chat>) {
    let client = chat.client.clone();
    let devices = on_runtime(async move { client.devices().await }).await;
    *chat.devices.borrow_mut() = devices;
    redraw(chat);
}

/// Redraws the open Devices dialog, as devices and waiting requests change.
pub fn redraw(chat: &Rc<Chat>) {
    let open = chat.panels.devices.borrow().clone();
    if let Some(list) = open {
        fill(chat, &list);
    }
}

fn fill(chat: &Rc<Chat>, list: &gtk::ListBox) {
    super::clear(list);
    for device in chat.devices.borrow().iter() {
        list.append(&device_row(chat, device));
    }
    let waiting: Vec<PendingJoin> = chat.pending.borrow().iter().filter(|request| request.code.is_some()).cloned().collect();
    for request in &waiting {
        list.append(&waiting_row(chat, request));
    }
}

/// Device names are chosen on each device, so rows show them as plain text.
fn device_row(chat: &Rc<Chat>, device: &DeviceInfo) -> adw::ActionRow {
    let row = adw::ActionRow::builder().title(&device.name).use_markup(false).build();
    if device.this_device {
        row.set_subtitle(&tr("This device"));
        return row;
    }
    let unlink = gtk::Button::builder().label(tr("Unlink")).css_classes(["flat", "destructive-action"]).valign(gtk::Align::Center).build();
    let (handler, device_id) = (chat.clone(), device.device_id.clone());
    unlink.connect_clicked(move |button| {
        button.set_sensitive(false);
        unlink_device(&handler, device_id.clone());
    });
    row.add_suffix(&unlink);
    row
}

fn waiting_row(chat: &Rc<Chat>, request: &PendingJoin) -> adw::ActionRow {
    let code = request.code.clone().unwrap_or_default();
    let row = adw::ActionRow::builder()
        .title(tr_f("{name} asks to join", &[("name", &request.name)]))
        .subtitle(tr_f("Its screen shows {code}. Let it in once the codes match.", &[("code", &code)]))
        .use_markup(false)
        .build();
    let let_in = gtk::Button::builder().label(tr("Let in")).css_classes(["suggested-action"]).valign(gtk::Align::Center).build();
    let_in.set_widget_name("let-in");
    let (handler, room_id, request_id) = (chat.clone(), request.room_id.clone(), request.request_id.clone());
    let_in.connect_clicked(move |button| {
        button.set_sensitive(false);
        let_device_in(&handler, room_id.clone(), request_id.clone());
    });
    row.add_suffix(&let_in);
    // Enter on the row, or a click on it, does what its main button does.
    row.set_activatable_widget(Some(&let_in));
    row
}

fn let_device_in(chat: &Rc<Chat>, room_id: String, request_id: String) {
    let chat = chat.clone();
    glib::spawn_future_local(async move {
        let client = chat.client.clone();
        let request = request_id.clone();
        match on_runtime(async move { client.approve(&room_id, &request).await }).await {
            Ok(()) => {
                chat.pending.borrow_mut().retain(|pending| pending.request_id != request_id);
                toast(&chat, &tr("Let in. It becomes one of your devices in a moment."));
            }
            Err(error) => toast(&chat, &super::failure_text(&error)),
        }
        redraw(&chat);
    });
}

fn unlink_device(chat: &Rc<Chat>, device_id: String) {
    let chat = chat.clone();
    glib::spawn_future_local(async move {
        let client = chat.client.clone();
        match on_runtime(async move { client.unlink_device(&device_id).await }).await {
            Ok(()) => toast(&chat, &tr("Unlinked. That device left your rooms, and your contact link changed.")),
            Err(error) => toast(&chat, &super::failure_text(&error)),
        }
    });
}

fn copy_device_link(chat: &Rc<Chat>) {
    let chat = chat.clone();
    glib::spawn_future_local(async move {
        let client = chat.client.clone();
        match on_runtime(async move { client.link_device().await }).await {
            Ok(link) => {
                chat.toasts.clipboard().set_text(&link);
                toast(&chat, &tr("Device link copied. Open it in Buccanet on the new device, then compare the codes."));
            }
            Err(error) => toast(&chat, &super::failure_text(&error)),
        }
    });
}

/// Asks to join the person of a device link, then shows the code to compare on the other device.
fn join_as_device(chat: &Rc<Chat>, link: String) {
    let chat = chat.clone();
    glib::spawn_future_local(async move {
        let client = chat.client.clone();
        match on_runtime(async move { client.join_as_device(&link).await }).await {
            Ok(code) => show_code(&chat, &code),
            Err(error) => toast(&chat, &super::failure_text(&error)),
        }
    });
}

fn show_code(chat: &Rc<Chat>, code: &str) {
    let dialog = adw::AlertDialog::new(
        Some(&tr("Check this code")),
        Some(&tr("Your other device shows the same code: let this computer in there. Keep Buccanet open meanwhile.")),
    );
    // The code comes from the SDK as digits and a space, shown as plain text in the title size.
    let shown = gtk::Label::builder().label(code).selectable(true).css_classes(["title-1", "numeric"]).build();
    dialog.set_extra_child(Some(&shown));
    dialog.add_response("close", &tr("Close"));
    let handler = chat.clone();
    dialog.connect_closed(move |_| *handler.panels.code.borrow_mut() = None);
    *chat.panels.code.borrow_mut() = Some(dialog.clone());
    dialog.present(Some(&chat.toasts));
}
