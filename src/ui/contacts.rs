//! Contacts: the persons this person keeps, the direct chat with each, and the contact link that
//! adds this person on someone else's devices.

use std::rc::Rc;

use adw::prelude::*;
use buccanet_sdk::{Contact, MemberInfo};
use gtk::glib;

use super::chat::Chat;
use super::dialogs::{close_dialog_of, entry_list, focus_later, toast};
use crate::i18n::{ntr_f, tr, tr_f};
use crate::session::on_runtime;

/// The Contacts dialog: each contact with Message and Remove, a field for a contact link, and the
/// button that copies this person's own link.
pub fn open(chat: &Rc<Chat>) {
    let list = gtk::ListBox::builder().css_classes(["boxed-list"]).selection_mode(gtk::SelectionMode::None).build();
    list.set_widget_name("contacts");
    fill(chat, &list);
    let (fields, entry) = entry_list(&tr("Contact link"), "contact-link");
    let column = gtk::Box::builder().orientation(gtk::Orientation::Vertical).css_classes(["dialog-column"]).build();
    column.append(&list);
    column.append(&fields);
    let dialog = adw::AlertDialog::new(Some(&tr("Contacts")), Some(&tr("A direct chat or an invitation from a contact opens at once.")));
    dialog.set_extra_child(Some(&column));
    dialog.add_responses(&[("close", &tr("Close")), ("copy", &tr("_Copy my contact link")), ("add", &tr("Add contact"))]);
    dialog.set_response_appearance("add", adw::ResponseAppearance::Suggested);
    dialog.set_default_response(Some("add"));
    dialog.set_response_enabled("add", false);
    let field = dialog.clone();
    entry.connect_changed(move |entry| field.set_response_enabled("add", !entry.text().trim().is_empty()));
    let handler = chat.clone();
    let link = entry.clone();
    dialog.connect_response(Some("add"), move |_, _| add_link(&handler, link.text().trim().to_string()));
    let handler = chat.clone();
    dialog.connect_response(Some("copy"), move |_, _| copy_own_link(&handler));
    *chat.panels.contacts.borrow_mut() = Some(list);
    let handler = chat.clone();
    dialog.connect_closed(move |_| *handler.panels.contacts.borrow_mut() = None);
    dialog.present(Some(&chat.toasts));
    focus_later(&entry);
}

/// Keeps the contact list, and redraws the Contacts dialog when it is open.
pub fn updated(chat: &Rc<Chat>, contacts: Vec<Contact>) {
    *chat.conversation.context.contacts.borrow_mut() =
        contacts.iter().filter(|contact| !contact.blocked).map(|contact| contact.person_id.clone()).collect();
    *chat.contacts.borrow_mut() = contacts;
    let open = chat.panels.contacts.borrow().clone();
    if let Some(list) = open {
        fill(chat, &list);
    }
}

pub async fn load(chat: &Rc<Chat>) {
    let client = chat.client.clone();
    let contacts = on_runtime(async move { client.contacts().await }).await;
    updated(chat, contacts);
}

fn fill(chat: &Rc<Chat>, list: &gtk::ListBox) {
    super::clear(list);
    let contacts = chat.contacts.borrow().clone();
    if contacts.is_empty() {
        let empty = adw::ActionRow::builder()
            .title(tr("No contact yet"))
            .subtitle(tr("Paste a contact link below, or add someone from People in a room."))
            .build();
        list.append(&empty);
    }
    for contact in contacts.iter().filter(|contact| !contact.blocked) {
        list.append(&contact_row(chat, contact));
    }
}

/// Names are chosen by each person, so rows show them as plain text.
fn contact_row(chat: &Rc<Chat>, contact: &Contact) -> adw::ActionRow {
    let count = u32::try_from(contact.devices.len()).unwrap_or(u32::MAX);
    let devices = ntr_f("{count} device", "{count} devices", count, &[]);
    let row = adw::ActionRow::builder().title(&contact.name).subtitle(devices).use_markup(false).build();
    let message = flat_button(&tr("Message"));
    let (handler, person) = (chat.clone(), contact.person_id.clone());
    message.connect_clicked(move |button| {
        close_dialog_of(button);
        open_direct(&handler, person.clone());
    });
    // An icon, so the name keeps its line in a narrow dialog; its tooltip and name say whom.
    let remove_said = tr_f("Remove {name} from your contacts", &[("name", &contact.name)]);
    let remove = gtk::Button::builder()
        .icon_name("user-trash-symbolic")
        .tooltip_text(&remove_said)
        .valign(gtk::Align::Center)
        .css_classes(["flat", "circular"])
        .build();
    remove.update_property(&[gtk::accessible::Property::Label(&remove_said)]);
    let (handler, person) = (chat.clone(), contact.person_id.clone());
    remove.connect_clicked(move |_| remove_contact(&handler, person.clone()));
    // Message comes last: the row's main action, at its edge and first on Shift+Tab. Enter on
    // the row, or a click on it, does the same.
    row.add_suffix(&remove);
    row.add_suffix(&message);
    row.set_activatable_widget(Some(&message));
    row
}

fn flat_button(label: &str) -> gtk::Button {
    gtk::Button::builder().label(label).css_classes(["flat"]).valign(gtk::Align::Center).build()
}

/// The action People shows beside a member: Message for a contact, Add contact for anyone else
/// whose person is known. This person's own devices get none.
pub fn member_action(chat: &Rc<Chat>, member: &MemberInfo) -> Option<gtk::Button> {
    let person = member.person_id.clone()?;
    if is_own(chat, member) {
        return None;
    }
    let handler = chat.clone();
    if is_contact(chat, &person) {
        let message = flat_button(&tr("Message"));
        message.connect_clicked(move |button| {
            close_dialog_of(button);
            open_direct(&handler, person.clone());
        });
        return Some(message);
    }
    let add = flat_button(&tr("Add contact"));
    let name = member.name.clone();
    add.connect_clicked(move |button| {
        button.set_sensitive(false);
        let button = button.clone();
        add_person(&handler, person.clone(), name.clone(), move |added| {
            if added {
                button.set_label(&tr("In your contacts"));
            } else {
                button.set_sensitive(true);
            }
        });
    });
    Some(add)
}

/// Whether a member is one of this person's own devices.
pub fn is_own(chat: &Chat, member: &MemberInfo) -> bool {
    member.device_id == chat.client.device_id() || chat.devices.borrow().iter().any(|device| device.device_id == member.device_id)
}

/// Whether a person is among the contacts, and not blocked.
pub fn is_contact(chat: &Chat, person: &str) -> bool {
    chat.contacts.borrow().iter().any(|contact| contact.person_id == person && !contact.blocked)
}

/// Adds a person to the contacts and says so; `done` hears whether it worked.
pub fn add_person(chat: &Rc<Chat>, person: String, name: String, done: impl Fn(bool) + 'static) {
    let chat = chat.clone();
    glib::spawn_future_local(async move {
        let client = chat.client.clone();
        match on_runtime(async move { client.add_contact(&person).await }).await {
            Ok(contacts) => {
                updated(&chat, contacts);
                toast(&chat, &tr_f("{name} is now a contact.", &[("name", &name)]));
                done(true);
            }
            Err(error) => {
                toast(&chat, &super::failure_text(&error));
                done(false);
            }
        }
    });
}

/// Asks before taking a person out of the contacts; `done` runs once they are out.
pub fn confirm_removal(chat: &Rc<Chat>, parent: &impl IsA<gtk::Widget>, person: String, name: &str, done: impl Fn() + 'static) {
    let ask = adw::AlertDialog::new(
        Some(&tr_f("Remove {name} from your contacts?", &[("name", name)])),
        Some(&tr("Your chats stay as they are.")),
    );
    ask.add_responses(&[("cancel", &tr("Cancel")), ("remove", &tr("Remove"))]);
    ask.set_response_appearance("remove", adw::ResponseAppearance::Destructive);
    ask.set_close_response("cancel");
    let chat = chat.clone();
    let done = Rc::new(done);
    ask.connect_response(Some("remove"), move |_, _| {
        let (chat, person, done) = (chat.clone(), person.clone(), done.clone());
        glib::spawn_future_local(async move {
            let client = chat.client.clone();
            match on_runtime(async move { client.remove_contact(&person).await }).await {
                Ok(contacts) => {
                    updated(&chat, contacts);
                    done();
                }
                Err(error) => toast(&chat, &super::failure_text(&error)),
            }
        });
    });
    ask.present(Some(parent));
}

/// Opens the direct chat with a person, made on the spot when there is none yet, and shows it.
pub fn open_direct(chat: &Rc<Chat>, person: String) {
    let chat = chat.clone();
    glib::spawn_future_local(async move {
        let client = chat.client.clone();
        match on_runtime(async move { client.open_direct(&person).await }).await {
            Ok(room) => {
                chat.refresh_rooms().await;
                chat.open_room(&room.room_id, true);
            }
            Err(error) => toast(&chat, &super::failure_text(&error)),
        }
    });
}

fn add_link(chat: &Rc<Chat>, link: String) {
    let chat = chat.clone();
    glib::spawn_future_local(async move {
        let client = chat.client.clone();
        match on_runtime(async move { client.add_contact_link(&link).await }).await {
            Ok(_) => toast(&chat, &tr("Contact added.")),
            Err(error) => toast(&chat, &super::failure_text(&error)),
        }
    });
}

fn remove_contact(chat: &Rc<Chat>, person: String) {
    let chat = chat.clone();
    glib::spawn_future_local(async move {
        let client = chat.client.clone();
        if let Err(error) = on_runtime(async move { client.remove_contact(&person).await }).await {
            toast(&chat, &super::failure_text(&error));
        }
    });
}

fn copy_own_link(chat: &Rc<Chat>) {
    let chat = chat.clone();
    glib::spawn_future_local(async move {
        let client = chat.client.clone();
        match on_runtime(async move { client.contact_link().await }).await {
            Ok(link) => {
                chat.toasts.clipboard().set_text(&link);
                toast(&chat, &tr("Contact link copied. Whoever opens it can add you and message you."));
            }
            Err(error) => toast(&chat, &super::failure_text(&error)),
        }
    });
}
