//! Sharing a contact into the open room: the person picks one of its contacts and the core
//! sends that person's card. A shared card in the conversation offers Add when its person is not
//! a contact yet, and Message.

use std::rc::Rc;

use adw::prelude::*;
use buccanet_sdk::ChatMessage;
use gtk::glib;

use super::chat::Chat;
use super::{contacts, plain_toast};
use crate::i18n::{tr, tr_f};
use crate::session::on_runtime;

/// The contacts in a list; a click sends that one to the open room.
pub fn pick(chat: &Rc<Chat>) {
    let Some(room_id) = chat.composer.room() else { return };
    let list = gtk::ListBox::builder().css_classes(["boxed-list"]).selection_mode(gtk::SelectionMode::None).build();
    list.set_widget_name("share-contact-list");
    let shown: Vec<_> = chat.contacts.borrow().iter().filter(|contact| !contact.blocked).cloned().collect();
    if shown.is_empty() {
        list.append(&adw::ActionRow::builder().title(tr("No contact yet")).build());
    }
    let ask = adw::AlertDialog::new(Some(&tr("Share a contact")), Some(&tr("Members of this room can add them or write to them.")));
    for contact in shown {
        let row = adw::ActionRow::builder().title(&contact.name).use_markup(false).activatable(true).build();
        row.add_prefix(&adw::Avatar::builder().size(32).text(&contact.name).show_initials(true).build());
        let (handler, dialog, room, person) = (chat.clone(), ask.clone(), room_id.clone(), contact.person_id.clone());
        row.connect_activated(move |_| {
            dialog.close();
            send(&handler, room.clone(), person.clone());
        });
        list.append(&row);
    }
    let scroller = gtk::ScrolledWindow::builder().child(&list).max_content_height(360).propagate_natural_height(true).build();
    ask.set_extra_child(Some(&scroller));
    ask.add_response("cancel", &tr("Cancel"));
    ask.present(Some(&chat.toasts));
}

fn send(chat: &Rc<Chat>, room_id: String, person: String) {
    let (chat, client) = (chat.clone(), chat.client.clone());
    glib::spawn_future_local(async move {
        match on_runtime(async move { client.queue_contact(&room_id, &person).await }).await {
            Ok(message) => {
                chat.conversation.add(message);
                chat.refresh_rooms().await;
            }
            Err(error) => chat.toasts.add_toast(plain_toast(&super::failure_text(&error))),
        }
    });
}

/// Adds the person a message shares to the contacts; its button says so once done.
pub fn add(chat: &Rc<Chat>, message: &ChatMessage, button: &gtk::Button) {
    let Some(shared) = &message.contact else { return };
    button.set_sensitive(false);
    let (chat, client, room, id, name) =
        (chat.clone(), chat.client.clone(), message.room_id.clone(), message.id.clone(), shared.name.clone());
    let button = button.clone();
    glib::spawn_future_local(async move {
        match on_runtime(async move { client.add_shared_contact(&room, &id).await }).await {
            Ok(list) => {
                contacts::updated(&chat, list);
                button.set_label(&tr("In your contacts"));
                chat.toasts.add_toast(plain_toast(&tr_f("{name} is now a contact.", &[("name", &name)])));
            }
            Err(error) => {
                button.set_sensitive(true);
                chat.toasts.add_toast(plain_toast(&super::failure_text(&error)));
            }
        }
    });
}
