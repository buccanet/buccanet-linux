//! Locked rooms open only after the app passcode, which this device keeps as a salted Argon2
//! hash in the person's configuration folder. Locking a room the first time asks for a new
//! passcode; unlocking one, or opening it, asks for the passcode.

use std::path::PathBuf;
use std::rc::Rc;

use adw::prelude::*;
use argon2::Argon2;
use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use gtk::glib;
use rand_core::OsRng;

use super::chat::Chat;
use super::dialogs::focus_later;
use super::plain_toast;
use crate::i18n::{tr, tr_f};
use crate::session::on_runtime;

/// The fewest characters a passcode holds.
const PASSCODE_MIN: usize = 4;

fn passcode_path() -> PathBuf {
    glib::user_config_dir().join("buccanet").join("passcode")
}

pub fn has_passcode() -> bool {
    passcode_path().is_file()
}

/// Hashes the passcode with a fresh salt and keeps only the hash.
fn store(passcode: &str) -> Result<(), String> {
    let salt = SaltString::generate(&mut OsRng);
    let hash = Argon2::default().hash_password(passcode.as_bytes(), &salt).map_err(|error| error.to_string())?.to_string();
    let path = passcode_path();
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder).map_err(|error| error.to_string())?;
    }
    std::fs::write(&path, hash).map_err(|error| error.to_string())
}

fn matches(passcode: &str) -> bool {
    let Ok(stored) = std::fs::read_to_string(passcode_path()) else { return false };
    PasswordHash::new(stored.trim()).is_ok_and(|hash| Argon2::default().verify_password(passcode.as_bytes(), &hash).is_ok())
}

fn password_list(fields: &[(&str, &str)]) -> (gtk::ListBox, Vec<adw::PasswordEntryRow>) {
    let list = gtk::ListBox::builder().css_classes(["boxed-list"]).build();
    let entries: Vec<adw::PasswordEntryRow> = fields
        .iter()
        .map(|(title, name)| {
            let entry = adw::PasswordEntryRow::builder().title(*title).activates_default(true).build();
            entry.set_widget_name(name);
            list.append(&entry);
            entry
        })
        .collect();
    (list, entries)
}

/// Asks for the passcode and runs `then` once it matches; a wrong one asks again.
pub fn ask_passcode(chat: &Rc<Chat>, heading: &str, then: Rc<dyn Fn()>) {
    let dialog = adw::AlertDialog::new(Some(heading), Some(&tr("Enter your Buccanet passcode.")));
    let (list, entries) = password_list(&[(&tr("Passcode"), "passcode")]);
    dialog.set_extra_child(Some(&list));
    dialog.add_responses(&[("cancel", &tr("Cancel")), ("unlock", &tr("Unlock"))]);
    dialog.set_response_appearance("unlock", adw::ResponseAppearance::Suggested);
    dialog.set_default_response(Some("unlock"));
    dialog.set_close_response("cancel");
    let (handler, field, heading_again) = (chat.clone(), entries[0].clone(), heading.to_string());
    dialog.connect_response(Some("unlock"), move |_, _| {
        let (chat, passcode, then, heading) = (handler.clone(), field.text().to_string(), then.clone(), heading_again.clone());
        glib::spawn_future_local(async move {
            if on_runtime(async move { matches(&passcode) }).await {
                then();
            } else {
                chat.toasts.add_toast(plain_toast(&tr("That passcode is not right.")));
                ask_passcode(&chat, &heading, then);
            }
        });
    });
    dialog.present(Some(&chat.toasts));
    focus_later(entries[0].upcast_ref());
}

/// Asks for a new passcode twice and keeps its hash, then runs `then`.
pub fn create_passcode(chat: &Rc<Chat>, then: Rc<dyn Fn()>) {
    let body = tr_f(
        "Locked rooms open with this passcode on this computer. Use {count} characters or more.",
        &[("count", &PASSCODE_MIN.to_string())],
    );
    let dialog = adw::AlertDialog::new(Some(&tr("Choose a passcode")), Some(&body));
    let (list, entries) = password_list(&[(&tr("New passcode"), "new-passcode"), (&tr("Repeat it"), "repeat-passcode")]);
    dialog.set_extra_child(Some(&list));
    dialog.add_responses(&[("cancel", &tr("Cancel")), ("save", &tr("Save"))]);
    dialog.set_response_appearance("save", adw::ResponseAppearance::Suggested);
    dialog.set_default_response(Some("save"));
    dialog.set_close_response("cancel");
    let (handler, first, second) = (chat.clone(), entries[0].clone(), entries[1].clone());
    dialog.connect_response(Some("save"), move |_, _| {
        let (passcode, again) = (first.text().to_string(), second.text().to_string());
        let problem = if passcode.chars().count() < PASSCODE_MIN {
            Some(tr("That passcode is too short."))
        } else if passcode != again {
            Some(tr("The two passcodes differ."))
        } else {
            None
        };
        if let Some(problem) = problem {
            handler.toasts.add_toast(plain_toast(&problem));
            create_passcode(&handler, then.clone());
            return;
        }
        let (chat, then) = (handler.clone(), then.clone());
        glib::spawn_future_local(async move {
            match on_runtime(async move { store(&passcode) }).await {
                Ok(()) => then(),
                Err(error) => chat.toasts.add_toast(plain_toast(&error)),
            }
        });
    });
    dialog.present(Some(&chat.toasts));
    focus_later(entries[0].upcast_ref());
}

/// Locks a room, making a passcode first when there is none, or unlocks it after the passcode.
pub fn toggle_room(chat: &Rc<Chat>, room_id: &str, name: &str, locked: bool) {
    let (handler, room) = (chat.clone(), room_id.to_string());
    let change: Rc<dyn Fn()> = Rc::new(move || set_locked(&handler, room.clone(), !locked));
    if locked {
        ask_passcode(chat, &tr_f("Unlock {name}", &[("name", name)]), change);
    } else if has_passcode() {
        change();
    } else {
        create_passcode(chat, change);
    }
}

fn set_locked(chat: &Rc<Chat>, room_id: String, locked: bool) {
    let (chat, client) = (chat.clone(), chat.client.clone());
    glib::spawn_future_local(async move {
        let room = room_id.clone();
        if let Err(error) = on_runtime(async move { client.set_room_locked(&room, locked).await }).await {
            chat.toasts.add_toast(plain_toast(&super::failure_text(&error)));
        }
        if locked {
            chat.forget_unlocked(&room_id);
        }
        chat.refresh_rooms().await;
    });
}
