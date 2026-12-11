//! The person's lists of rooms: made from the "+" chip or a room's menu, renamed or deleted from
//! a right click on their chip. Every device of the person follows through `ListsUpdated`.

use std::rc::Rc;

use adw::prelude::*;
use buccanet_sdk::ChatList;
use gtk::glib;

use super::chat::Chat;
use super::dialogs::{entry_list, focus_later};
use super::plain_toast;
use crate::i18n::{tr, tr_f};
use crate::session::on_runtime;

/// The longest a list name runs, in characters.
const NAME_MAX: i32 = 40;

fn named(heading: &str, body: &str, confirm: &str, name: &str) -> (adw::AlertDialog, adw::EntryRow) {
    let dialog = adw::AlertDialog::new(Some(heading), Some(body));
    let (list, entry) = entry_list(&tr("Name"), "list-name");
    entry.set_text(name);
    entry.set_max_length(NAME_MAX);
    dialog.set_extra_child(Some(&list));
    dialog.add_responses(&[("cancel", &tr("Cancel")), ("confirm", confirm)]);
    dialog.set_response_appearance("confirm", adw::ResponseAppearance::Suggested);
    dialog.set_default_response(Some("confirm"));
    dialog.set_close_response("cancel");
    (dialog, entry)
}

pub fn create(chat: &Rc<Chat>) {
    let (dialog, entry) = named(&tr("New list"), &tr("Lists group rooms under a chip above the room list."), &tr("Create"), "");
    let (handler, field) = (chat.clone(), entry.clone());
    dialog.connect_response(Some("confirm"), move |_, _| {
        let name = field.text().trim().to_string();
        if !name.is_empty() {
            run(&handler, move |client| async move { client.create_list(&name).await.map(|_| ()) });
        }
    });
    dialog.present(Some(&chat.toasts));
    focus_later(&entry);
}

/// Rename and Delete, on the list's chip.
pub fn menu(chat: &Rc<Chat>, anchor: &gtk::Widget, list: ChatList) {
    let popover = gtk::Popover::builder().css_classes(["menu"]).build();
    let column = gtk::Box::builder().orientation(gtk::Orientation::Vertical).build();
    let rename = gtk::Button::builder().label(tr("Rename…")).css_classes(["flat"]).build();
    let delete = gtk::Button::builder().label(tr("Delete list")).css_classes(["flat", "error"]).build();
    column.append(&rename);
    column.append(&delete);
    popover.set_child(Some(&column));
    popover.set_parent(anchor);
    popover.connect_closed(|popover| {
        let popover = popover.clone();
        glib::idle_add_local_once(move || popover.unparent());
    });
    let (handler, shown, menu) = (chat.clone(), list.clone(), popover.clone());
    rename.connect_clicked(move |_| {
        menu.popdown();
        ask_rename(&handler, &shown);
    });
    let (handler, menu) = (chat.clone(), popover.clone());
    delete.connect_clicked(move |_| {
        menu.popdown();
        ask_delete(&handler, &list);
    });
    popover.popup();
}

fn ask_rename(chat: &Rc<Chat>, list: &ChatList) {
    let (dialog, entry) = named(&tr("Rename list"), "", &tr("Rename"), &list.name);
    let (handler, field, id) = (chat.clone(), entry.clone(), list.id.clone());
    dialog.connect_response(Some("confirm"), move |_, _| {
        let (name, id) = (field.text().trim().to_string(), id.clone());
        if !name.is_empty() {
            run(&handler, move |client| async move { client.rename_list(&id, &name).await });
        }
    });
    dialog.present(Some(&chat.toasts));
    focus_later(&entry);
}

fn ask_delete(chat: &Rc<Chat>, list: &ChatList) {
    let dialog = adw::AlertDialog::new(
        Some(&tr_f("Delete {name}?", &[("name", &list.name)])),
        Some(&tr("Its rooms stay in your room list on all your devices.")),
    );
    dialog.add_responses(&[("cancel", &tr("Cancel")), ("delete", &tr("Delete"))]);
    dialog.set_response_appearance("delete", adw::ResponseAppearance::Destructive);
    dialog.set_close_response("cancel");
    let (handler, id) = (chat.clone(), list.id.clone());
    dialog.connect_response(Some("delete"), move |_, _| {
        let id = id.clone();
        run(&handler, move |client| async move { client.delete_list(&id).await });
    });
    dialog.present(Some(&chat.toasts));
}

fn run<F, Fut>(chat: &Rc<Chat>, call: F)
where
    F: FnOnce(buccanet_sdk::Client) -> Fut,
    Fut: std::future::Future<Output = Result<(), buccanet_sdk::SdkError>> + Send + 'static,
{
    let (chat, future) = (chat.clone(), call(chat.client.clone()));
    glib::spawn_future_local(async move {
        if let Err(error) = on_runtime(future).await {
            chat.toasts.add_toast(plain_toast(&super::failure_text(&error)));
        }
    });
}
