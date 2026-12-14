//! Preferences: whether archived rooms stay archived when a message arrives, on every device
//! of the person; how direct chats and groups notify unless a room has its own level, and
//! whether reactions do, on every device too; the person's photo; what this device shares and
//! with whom, in `privacy`; link previews; and the passcode that opens locked rooms on this
//! computer.

use std::rc::Rc;

use adw::prelude::*;
use buccanet_sdk::NotificationDefaults;
use gtk::glib;

use super::chat::Chat;
use super::notification_levels as levels;
use super::{lock, plain_toast, room_info};
use crate::i18n::tr;
use crate::session::on_runtime;

pub fn open(chat: &Rc<Chat>) {
    let (chat, client) = (chat.clone(), chat.client.clone());
    glib::spawn_future_local(async move {
        let (keep, privacy, defaults) =
            on_runtime(async move { (client.keep_archived().await, client.privacy().await, client.notification_defaults().await) }).await;
        let page = adw::PreferencesPage::new();
        page.add(&rooms_group(&chat, keep));
        page.add(&notifications_group(&chat, defaults));
        page.add(&photo_group(&chat));
        let [sharing, presence, photo] = super::privacy::groups(&chat, privacy);
        sharing.add(&link_previews_row(&chat));
        for group in [sharing, presence, photo] {
            page.add(&group);
        }
        page.add(&lock_group(&chat));
        let dialog = adw::PreferencesDialog::builder().title(tr("Preferences")).build();
        dialog.add(&page);
        dialog.present(Some(&chat.toasts));
    });
}

fn rooms_group(chat: &Rc<Chat>, keep: bool) -> adw::PreferencesGroup {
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
    rooms
}

/// The level of direct chats and of groups without one of their own, and reactions.
fn notifications_group(chat: &Rc<Chat>, defaults: NotificationDefaults) -> adw::PreferencesGroup {
    let group = adw::PreferencesGroup::builder()
        .title(tr("Notifications"))
        .description(tr("A room you set in its menu or details keeps its own level."))
        .build();
    let names: Vec<String> = levels::LEVELS.iter().map(|(level, _)| levels::label(*level)).collect();
    let direct = room_info::rows::choice(&tr("Direct chats"), &names, levels::position(defaults.direct));
    direct.set_widget_name("notify-direct");
    let groups = room_info::rows::choice(&tr("Groups"), &names, levels::position(defaults.groups));
    groups.set_widget_name("notify-groups");
    let reactions = adw::SwitchRow::builder()
        .title(tr("Reactions"))
        .subtitle(tr("When someone reacts to your message."))
        .active(defaults.reactions)
        .build();
    reactions.set_widget_name("notify-reactions");
    let save = {
        let (chat, direct, groups, reactions) = (chat.clone(), direct.clone(), groups.clone(), reactions.clone());
        move || {
            let level = |row: &adw::ComboRow| levels::LEVELS[row.selected() as usize].0;
            let defaults = NotificationDefaults { direct: level(&direct), groups: level(&groups), reactions: reactions.is_active() };
            let (chat, client) = (chat.clone(), chat.client.clone());
            glib::spawn_future_local(async move {
                if let Err(error) = on_runtime(async move { client.set_notification_defaults(defaults).await }).await {
                    chat.toasts.add_toast(plain_toast(&super::failure_text(&error)));
                }
                chat.refresh_rooms().await;
            });
        }
    };
    let on_level = save.clone();
    direct.connect_selected_notify(move |_| on_level());
    let on_level = save.clone();
    groups.connect_selected_notify(move |_| on_level());
    reactions.connect_active_notify(move |_| save());
    group.add(&direct);
    group.add(&groups);
    group.add(&reactions);
    group
}

/// The person's photo, which the audience chosen under Privacy decides who gets.
fn photo_group(chat: &Rc<Chat>) -> adw::PreferencesGroup {
    let group = adw::PreferencesGroup::builder().title(tr("Your photo")).build();
    let avatar = adw::Avatar::builder().size(64).show_initials(true).halign(gtk::Align::Center).build();
    let change = gtk::Button::builder().label(tr("Change photo…")).css_classes(["pill"]).build();
    change.set_widget_name("own-photo-change");
    let remove = gtk::Button::builder().label(tr("Remove photo")).css_classes(["pill", "destructive-action"]).build();
    let buttons = gtk::Box::builder().spacing(12).halign(gtk::Align::Center).build();
    buttons.append(&change);
    buttons.append(&remove);
    let column = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(12).build();
    column.append(&avatar);
    column.append(&buttons);
    group.add(&column);
    show_own_photo(chat, &avatar, &remove);
    let (handler, shown, removing) = (chat.clone(), avatar.clone(), remove.clone());
    change.connect_clicked(move |_| change_photo(&handler, &shown, &removing));
    let (handler, shown) = (chat.clone(), avatar);
    remove.connect_clicked(move |button| remove_photo(&handler, &shown, button));
    group
}

/// Lets the person pick a picture, made a small square, as their photo.
fn change_photo(chat: &Rc<Chat>, avatar: &adw::Avatar, remove: &gtk::Button) {
    let parent = chat.toasts.root().and_downcast::<gtk::Window>();
    let (chat, avatar, remove) = (chat.clone(), avatar.clone(), remove.clone());
    glib::spawn_future_local(async move {
        let Some(photo) = room_info::rows::pick_photo(parent.as_ref()).await else { return };
        let client = chat.client.clone();
        let set = match photo {
            Ok(photo) => on_runtime(async move { client.set_photo(photo).await.map(|_| ()) }).await,
            Err(reason) => Err(buccanet_sdk::SdkError::Invalid(reason)),
        };
        if let Err(error) = set {
            chat.toasts.add_toast(plain_toast(&super::failure_text(&error)));
        }
        show_own_photo(&chat, &avatar, &remove);
    });
}

fn remove_photo(chat: &Rc<Chat>, avatar: &adw::Avatar, remove: &gtk::Button) {
    let (chat, avatar, remove, client) = (chat.clone(), avatar.clone(), remove.clone(), chat.client.clone());
    glib::spawn_future_local(async move {
        if let Err(error) = on_runtime(async move { client.remove_photo().await }).await {
            chat.toasts.add_toast(plain_toast(&super::failure_text(&error)));
        }
        show_own_photo(&chat, &avatar, &remove);
    });
}

/// Shows this device's photo, or the initials of its name, and offers Remove when there is one.
fn show_own_photo(chat: &Rc<Chat>, avatar: &adw::Avatar, remove: &gtk::Button) {
    let (client, avatar, remove) = (chat.client.clone(), avatar.clone(), remove.clone());
    glib::spawn_future_local(async move {
        let (name, bytes) = on_runtime(async move {
            let bytes = match client.own_photo().await {
                Some(id) => client.photo(&id).await,
                None => None,
            };
            (client.name(), bytes)
        })
        .await;
        avatar.set_text(Some(&name));
        let texture = bytes.and_then(|bytes| gtk::gdk::Texture::from_bytes(&glib::Bytes::from_owned(bytes)).ok());
        remove.set_visible(texture.is_some());
        avatar.set_custom_image(texture.as_ref());
    });
}

fn link_previews_row(chat: &Rc<Chat>) -> adw::SwitchRow {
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
    previews
}

fn lock_group(chat: &Rc<Chat>) -> adw::PreferencesGroup {
    let group = adw::PreferencesGroup::builder()
        .title(tr("Locked rooms"))
        .description(tr("Lock a room from its menu in the room list. It opens only after this passcode."))
        .build();
    let passcode =
        adw::ButtonRow::builder().title(if lock::has_passcode() { tr("Change passcode") } else { tr("Choose a passcode") }).build();
    let handler = chat.clone();
    passcode.connect_activated(move |_| change_passcode(&handler));
    group.add(&passcode);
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
