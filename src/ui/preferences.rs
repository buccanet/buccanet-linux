//! Preferences: whether archived rooms stay archived when a message arrives, on every device
//! of the person, and the passcode that opens locked rooms on this computer.

use std::rc::Rc;

use adw::prelude::*;
use gtk::glib;

use super::chat::Chat;
use super::{lock, plain_toast};
use crate::i18n::tr;
use crate::session::on_runtime;

pub fn open(chat: &Rc<Chat>) {
    let (chat, client) = (chat.clone(), chat.client.clone());
    glib::spawn_future_local(async move {
        let keep = on_runtime(async move { client.keep_archived().await }).await;
        show(&chat, keep);
    });
}

fn show(chat: &Rc<Chat>, keep: bool) {
    let page = adw::PreferencesPage::new();
    let rooms = adw::PreferencesGroup::builder().title(tr("Rooms")).build();
    let keep_row = adw::SwitchRow::builder()
        .title(tr("Keep archived rooms archived"))
        .subtitle(tr("A new message leaves an archived room where it is."))
        .active(keep)
        .build();
    keep_row.set_widget_name("keep-archived");
    let handler = chat.clone();
    keep_row.connect_active_notify(move |row| {
        let (chat, client, keep) = (handler.clone(), handler.client.clone(), row.is_active());
        glib::spawn_future_local(async move {
            if let Err(error) = on_runtime(async move { client.set_keep_archived(keep).await }).await {
                chat.toasts.add_toast(plain_toast(&super::failure_text(&error)));
            }
        });
    });
    rooms.add(&keep_row);
    page.add(&rooms);
    page.add(&privacy_group(chat));
    let privacy = adw::PreferencesGroup::builder()
        .title(tr("Locked rooms"))
        .description(tr("Lock a room from its menu in the room list. It opens only after this passcode."))
        .build();
    let passcode =
        adw::ButtonRow::builder().title(if lock::has_passcode() { tr("Change passcode") } else { tr("Choose a passcode") }).build();
    let handler = chat.clone();
    passcode.connect_activated(move |_| change_passcode(&handler));
    privacy.add(&passcode);
    page.add(&privacy);
    let dialog = adw::PreferencesDialog::new();
    dialog.add(&page);
    dialog.present(Some(&chat.toasts));
}

/// Link previews, off until the person turns them on.
fn privacy_group(chat: &Rc<Chat>) -> adw::PreferencesGroup {
    let group = adw::PreferencesGroup::builder().title(tr("Privacy")).build();
    let previews = adw::SwitchRow::builder()
        .title(tr("Link previews"))
        .subtitle(tr(
            "Shows a preview of the first link of a message before you send it. Fetching it tells the site this computer's address.",
        ))
        .active(crate::ui::settings::load().link_previews)
        .build();
    previews.set_widget_name("link-previews");
    let handler = chat.clone();
    previews.connect_active_notify(move |row| {
        let mut settings = crate::ui::settings::load();
        settings.link_previews = row.is_active();
        if let Err(error) = crate::ui::settings::save(&settings) {
            handler.toasts.add_toast(plain_toast(&error));
        }
        handler.composer.set_link_previews(row.is_active());
    });
    group.add(&previews);
    group
}

/// A new passcode replaces the old one after the old one is entered.
fn change_passcode(chat: &Rc<Chat>) {
    let handler = chat.clone();
    let done: Rc<dyn Fn()> = Rc::new(move || handler.toasts.add_toast(plain_toast(&tr("Passcode saved."))));
    if !lock::has_passcode() {
        lock::create_passcode(chat, done);
        return;
    }
    let handler = chat.clone();
    lock::ask_passcode(chat, &tr("Change passcode"), Rc::new(move || lock::create_passcode(&handler, done.clone())));
}
