//! The room's details: its photo, title and description, its members with their role and
//! whether they are verified, the notification level and the lock, the look, and for admins who
//! may write, how long messages last, whether new members receive earlier messages and the invite
//! links they made, with Revoke. A second page gathers what the room shared.

use std::rc::Rc;

use adw::prelude::*;
use buccanet_sdk::RoomInfo;
use gtk::glib;

use super::{rows, shared};
use crate::i18n::tr;
use crate::session::on_runtime;
use crate::ui::chat::Chat;
use crate::ui::notification_levels as levels;
use crate::ui::rooms::room_name;
use crate::ui::{lock, plain_toast};

const PHOTO_SIZE: i32 = 96;
pub fn open(chat: &Rc<Chat>) {
    let Some(room) = chat.open_room_info() else { return };
    if room.peer.is_some() {
        return super::contact_info::open(chat, &room);
    }
    let dialog = adw::PreferencesDialog::builder().title(room_name(&room)).search_enabled(false).build();
    dialog.set_widget_name("room-details");
    dialog.add(&about_page(chat, &dialog, &room));
    dialog.add(&shared::page(chat, &dialog, &room));
    dialog.present(Some(&chat.toasts));
}

fn about_page(chat: &Rc<Chat>, dialog: &adw::PreferencesDialog, room: &RoomInfo) -> adw::PreferencesPage {
    let page = adw::PreferencesPage::builder().title(tr("Room")).icon_name("user-info-symbolic").build();
    page.add(&photo(chat, dialog, room));
    page.add(&identity(chat, dialog, room));
    page.add(&members(chat, dialog, room));
    page.add(&for_you(chat, dialog, room));
    if super::manages(room) {
        page.add(&super::settings::group(chat, dialog, room));
        page.add(&super::invite_links::group(chat, dialog, room));
    }
    page.add(&leave_group(chat, dialog, room));
    page
}

/// Leave room, behind a confirmation saying what goes. The core refuses the room's only admin,
/// and its reason shows.
pub(super) fn leave_group(chat: &Rc<Chat>, dialog: &adw::PreferencesDialog, room: &RoomInfo) -> adw::PreferencesGroup {
    let group = adw::PreferencesGroup::new();
    let leave = adw::ButtonRow::builder().title(if room.peer.is_some() { tr("Delete chat") } else { tr("Leave room") }).build();
    leave.add_css_class("destructive-action");
    leave.set_widget_name("leave-room");
    let (handler, sheet, room_id, name, direct) =
        (chat.clone(), dialog.clone(), room.room_id.clone(), room_name(room), room.peer.is_some());
    leave.connect_activated(move |_| confirm_leave(&handler, &sheet, room_id.clone(), &name, direct));
    group.add(&leave);
    group
}

fn confirm_leave(chat: &Rc<Chat>, sheet: &adw::PreferencesDialog, room_id: String, name: &str, direct: bool) {
    let ask = if direct {
        let ask = adw::AlertDialog::new(
            Some(&crate::i18n::tr_f("Delete the chat with {name}?", &[("name", name)])),
            Some(&crate::i18n::tr_f(
                "Its messages and keys go from this computer, and {name} sees that you left. Writing again starts a new chat.",
                &[("name", name)],
            )),
        );
        ask.add_responses(&[("stay", &tr("Cancel")), ("leave", &tr("Delete chat"))]);
        ask
    } else {
        let ask = adw::AlertDialog::new(
            Some(&crate::i18n::tr_f("Leave {name}?", &[("name", name)])),
            Some(&tr(
                "Its messages and keys go from this computer, and the members see that you left. Coming back takes a new invitation.",
            )),
        );
        ask.add_responses(&[("stay", &tr("Stay")), ("leave", &tr("Leave"))]);
        ask
    };
    ask.set_response_appearance("leave", adw::ResponseAppearance::Destructive);
    ask.set_close_response("stay");
    let (handler, sheet) = (chat.clone(), sheet.clone());
    ask.connect_response(Some("leave"), move |_, _| {
        let (chat, client, room, sheet) = (handler.clone(), handler.client.clone(), room_id.clone(), sheet.clone());
        glib::spawn_future_local(async move {
            match on_runtime(async move { client.leave_room(&room).await }).await {
                Ok(()) => {
                    sheet.close();
                    chat.refresh_rooms().await;
                }
                Err(error) => refused(&sheet, &crate::ui::failure_text(&error)),
            }
        });
    });
    ask.present(Some(&chat.toasts));
}

/// Why the core kept the person in the room, such as being its only admin.
fn refused(sheet: &adw::PreferencesDialog, reason: &str) {
    let alert = adw::AlertDialog::new(Some(&tr("You're still in this room")), Some(reason));
    alert.add_response("close", &tr("Close"));
    alert.present(Some(sheet));
}

/// The room's photo on a group of its own, so it stands above the rows; an admin changes it.
fn photo(chat: &Rc<Chat>, dialog: &adw::PreferencesDialog, room: &RoomInfo) -> adw::PreferencesGroup {
    let group = adw::PreferencesGroup::new();
    let avatar = adw::Avatar::builder().size(PHOTO_SIZE).text(room_name(room)).show_initials(true).halign(gtk::Align::Center).build();
    load_photo(chat, &room.room_id, &avatar);
    let column = gtk::Box::builder().orientation(gtk::Orientation::Vertical).css_classes(["member-identity"]).build();
    column.append(&avatar);
    if super::manages(room) {
        let change = gtk::Button::builder().label(tr("Change photo…")).halign(gtk::Align::Center).css_classes(["pill"]).build();
        change.set_widget_name("room-photo");
        let (handler, sheet, room_id, shown) = (chat.clone(), dialog.clone(), room.room_id.clone(), avatar.clone());
        change.connect_clicked(move |_| choose_photo(&handler, sheet.clone(), room_id.clone(), shown.clone()));
        column.append(&change);
    }
    group.add(&column);
    group
}

fn identity(chat: &Rc<Chat>, dialog: &adw::PreferencesDialog, room: &RoomInfo) -> adw::PreferencesGroup {
    let group = adw::PreferencesGroup::new();
    let title =
        adw::EntryRow::builder().title(tr("Name")).text(room_name(room)).show_apply_button(true).editable(super::manages(room)).build();
    let (client, sheet, room_id) = (chat.client.clone(), dialog.clone(), room.room_id.clone());
    title.connect_apply(move |entry| {
        let (client, sheet, room, name) = (client.clone(), sheet.clone(), room_id.clone(), entry.text().trim().to_string());
        glib::spawn_future_local(async move {
            report(&sheet, on_runtime(async move { client.rename_room(&room, &name).await.map(|_| ()) }).await);
        });
    });
    group.add(&title);
    let description = adw::EntryRow::builder()
        .title(tr("Description"))
        .text(room.description.clone().unwrap_or_default())
        .show_apply_button(true)
        .editable(super::manages(room))
        .build();
    let (client, sheet, room_id) = (chat.client.clone(), dialog.clone(), room.room_id.clone());
    description.connect_apply(move |entry| {
        let (client, sheet, room, text) = (client.clone(), sheet.clone(), room_id.clone(), entry.text().trim().to_string());
        glib::spawn_future_local(async move {
            report(&sheet, on_runtime(async move { client.set_room_description(&room, &text).await.map(|_| ()) }).await);
        });
    });
    group.add(&description);
    group
}

/// A refusal shows inside the details, over which the window's own toasts would hide.
fn report(sheet: &adw::PreferencesDialog, result: Result<(), buccanet_sdk::SdkError>) {
    if let Err(error) = result {
        sheet.add_toast(plain_toast(&crate::ui::failure_text(&error)));
    }
}

fn load_photo(chat: &Rc<Chat>, room_id: &str, avatar: &adw::Avatar) {
    let (client, room, avatar) = (chat.client.clone(), room_id.to_string(), avatar.clone());
    glib::spawn_future_local(async move {
        let Ok(Some(bytes)) = on_runtime(async move { client.room_photo(&room).await }).await else { return };
        if let Ok(texture) = gtk::gdk::Texture::from_bytes(&glib::Bytes::from_owned(bytes)) {
            avatar.set_custom_image(Some(&texture));
        }
    });
}

/// A picture of the admin's, cropped to its middle square and made small, as the room's photo.
fn choose_photo(chat: &Rc<Chat>, sheet: adw::PreferencesDialog, room_id: String, avatar: adw::Avatar) {
    let parent = chat.toasts.root().and_downcast::<gtk::Window>();
    let (chat, client) = (chat.clone(), chat.client.clone());
    glib::spawn_future_local(async move {
        let Some(photo) = rows::pick_photo(parent.as_ref()).await else { return };
        let set = match photo {
            Ok(photo) => on_runtime(async move { client.set_room_photo(&room_id, photo).await.map(|_| ()) }).await,
            Err(reason) => Err(buccanet_sdk::SdkError::Invalid(reason)),
        };
        report(&sheet, set);
        let Some(room) = chat.open_room_info() else { return };
        load_photo(&chat, &room.room_id, &avatar);
    });
}

fn members(chat: &Rc<Chat>, dialog: &adw::PreferencesDialog, room: &RoomInfo) -> adw::PreferencesGroup {
    let group = adw::PreferencesGroup::builder().title(tr("Members")).build();
    for member in &room.members {
        let role = match (member.admin, member.own) {
            (true, true) => tr("You, admin"),
            (true, false) => tr("Admin"),
            (false, true) => tr("You"),
            (false, false) => String::new(),
        };
        let row = adw::ActionRow::builder().title(&member.name).subtitle(role).use_markup(false).activatable(true).build();
        let avatar = adw::Avatar::builder().size(32).text(&member.name).show_initials(true).build();
        super::member::load_photo(chat, member, &avatar);
        row.add_prefix(&avatar);
        if member.verified {
            row.add_suffix(
                &gtk::Image::builder().icon_name("security-high-symbolic").tooltip_text(tr("Verified")).css_classes(["accent"]).build(),
            );
        }
        let (handler, sheet, device_id) = (chat.clone(), dialog.clone(), member.device_id.clone());
        row.connect_activated(move |_| {
            sheet.close();
            super::member_sheet(&handler, &device_id);
        });
        group.add(&row);
    }
    group
}

/// What only the person chooses: notifications, the lock and the look.
pub(super) fn for_you(chat: &Rc<Chat>, dialog: &adw::PreferencesDialog, room: &RoomInfo) -> adw::PreferencesGroup {
    let group = adw::PreferencesGroup::builder().title(tr("For you")).build();
    let (mut names, at) = levels::choices(room);
    let level_now = levels::label(room.notifications);
    // "Default" alone beside the title, the level it gives under it: "Default (Every message)"
    // does not fit beside the title.
    if !room.notifications_chosen {
        names[0] = tr("Default");
    }
    let level = rows::choice(&tr("Notifications"), &names, at);
    level.set_widget_name("room-notifications");
    if !room.notifications_chosen {
        level.set_subtitle(&crate::i18n::tr_f("By default here: {level}", &[("level", &level_now)]));
    }
    let (client, sheet, room_id) = (chat.client.clone(), dialog.clone(), room.room_id.clone());
    level.connect_selected_notify(move |row| {
        row.set_subtitle("");
        let (client, sheet, room, chosen) = (client.clone(), sheet.clone(), room_id.clone(), levels::chosen_at(row.selected() as usize));
        glib::spawn_future_local(async move {
            let set = on_runtime(async move {
                match chosen {
                    Some(level) => client.set_room_notifications(&room, level).await,
                    None => client.reset_room_notifications(&room).await,
                }
            })
            .await;
            report(&sheet, set);
        });
    });
    group.add(&level);
    let lock = if room.peer.is_some() { tr("Lock this chat") } else { tr("Lock") };
    let locked = adw::SwitchRow::builder().title(lock).subtitle(tr("Opens with your passcode")).active(room.locked).build();
    let (handler, room_id, name, was) = (chat.clone(), room.room_id.clone(), room_name(room), room.locked);
    locked.connect_active_notify(move |_| lock::toggle_room(&handler, &room_id, &name, was));
    group.add(&locked);
    let look = adw::ButtonRow::builder().title(tr("Wallpaper and colour…")).build();
    let (handler, room_id) = (chat.clone(), room.room_id.clone());
    look.connect_activated(move |_| crate::ui::wallpaper::open(&handler, &room_id));
    group.add(&look);
    group
}
