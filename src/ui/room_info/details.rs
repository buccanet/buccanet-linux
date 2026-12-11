//! The room's details: its photo, title and description, its members with their role and
//! whether they are verified, the notification level and the lock, the look, and for admins who
//! may write, how long messages last and whether new members receive earlier messages. A second
//! page gathers what the room shared.

use std::rc::Rc;

use adw::prelude::*;
use buccanet_sdk::{NotificationLevel, RoomInfo, SettingsEdit};
use gtk::glib;

use super::shared;
use crate::i18n::tr;
use crate::session::on_runtime;
use crate::ui::chat::Chat;
use crate::ui::rooms::room_name;
use crate::ui::{lock, notes, plain_toast};

const PHOTO_SIZE: i32 = 96;
/// The levels offered, in order, with the names the menu uses.
const LEVELS: [NotificationLevel; 5] = [
    NotificationLevel::Every,
    NotificationLevel::Mentions,
    NotificationLevel::TenMinutes,
    NotificationLevel::Hourly,
    NotificationLevel::Off,
];
/// How long messages last: off, a day, a week, ninety days.
const DISAPPEARING: [u32; 4] = [0, 86_400, 7 * 86_400, 90 * 86_400];

pub fn open(chat: &Rc<Chat>) {
    let Some(room) = chat.open_room_info() else { return };
    let dialog = adw::PreferencesDialog::builder().title(room_name(&room)).search_enabled(false).build();
    dialog.set_widget_name("room-details");
    dialog.add(&about_page(chat, &dialog, &room));
    dialog.add(&shared::page(chat, &dialog, &room));
    dialog.present(Some(&chat.toasts));
}

fn about_page(chat: &Rc<Chat>, dialog: &adw::PreferencesDialog, room: &RoomInfo) -> adw::PreferencesPage {
    let page = adw::PreferencesPage::builder().title(tr("Room")).icon_name("user-info-symbolic").build();
    page.add(&photo(chat, room));
    page.add(&identity(chat, room));
    page.add(&members(chat, dialog, room));
    page.add(&for_you(chat, room));
    if room.admin {
        page.add(&settings(chat, room));
    }
    page.add(&leave_group(chat, dialog, room));
    page
}

/// Leave room, behind a confirmation saying what goes. The core refuses the room's only admin,
/// and its reason shows.
fn leave_group(chat: &Rc<Chat>, dialog: &adw::PreferencesDialog, room: &RoomInfo) -> adw::PreferencesGroup {
    let group = adw::PreferencesGroup::new();
    let leave = adw::ButtonRow::builder().title(tr("Leave room")).build();
    leave.add_css_class("destructive-action");
    leave.set_widget_name("leave-room");
    let (handler, sheet, room_id, name) = (chat.clone(), dialog.clone(), room.room_id.clone(), room_name(room));
    leave.connect_activated(move |_| confirm_leave(&handler, &sheet, room_id.clone(), &name));
    group.add(&leave);
    group
}

fn confirm_leave(chat: &Rc<Chat>, sheet: &adw::PreferencesDialog, room_id: String, name: &str) {
    let ask = adw::AlertDialog::new(
        Some(&crate::i18n::tr_f("Leave {name}?", &[("name", name)])),
        Some(&tr("Its messages and keys go from this computer, and the members see that you left. Coming back takes a new invitation.")),
    );
    ask.add_responses(&[("stay", &tr("Stay")), ("leave", &tr("Leave"))]);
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
fn photo(chat: &Rc<Chat>, room: &RoomInfo) -> adw::PreferencesGroup {
    let group = adw::PreferencesGroup::new();
    let avatar = adw::Avatar::builder().size(PHOTO_SIZE).text(room_name(room)).show_initials(true).halign(gtk::Align::Center).build();
    load_photo(chat, &room.room_id, &avatar);
    let column = gtk::Box::builder().orientation(gtk::Orientation::Vertical).css_classes(["member-identity"]).build();
    column.append(&avatar);
    if room.admin {
        let change = gtk::Button::builder().label(tr("Change photo…")).halign(gtk::Align::Center).css_classes(["pill"]).build();
        change.set_widget_name("room-photo");
        let (handler, room_id, shown) = (chat.clone(), room.room_id.clone(), avatar.clone());
        change.connect_clicked(move |_| choose_photo(&handler, room_id.clone(), shown.clone()));
        column.append(&change);
    }
    group.add(&column);
    group
}

fn identity(chat: &Rc<Chat>, room: &RoomInfo) -> adw::PreferencesGroup {
    let group = adw::PreferencesGroup::new();
    let title = adw::EntryRow::builder().title(tr("Name")).text(room_name(room)).show_apply_button(true).editable(room.admin).build();
    let (handler, room_id) = (chat.clone(), room.room_id.clone());
    title.connect_apply(move |entry| {
        let (chat, client, room, name) = (handler.clone(), handler.client.clone(), room_id.clone(), entry.text().trim().to_string());
        glib::spawn_future_local(async move {
            report(&chat, on_runtime(async move { client.rename_room(&room, &name).await.map(|_| ()) }).await);
        });
    });
    group.add(&title);
    let description = adw::EntryRow::builder()
        .title(tr("Description"))
        .text(room.description.clone().unwrap_or_default())
        .show_apply_button(true)
        .editable(room.admin)
        .build();
    let (handler, room_id) = (chat.clone(), room.room_id.clone());
    description.connect_apply(move |entry| {
        let (chat, client, room, text) = (handler.clone(), handler.client.clone(), room_id.clone(), entry.text().trim().to_string());
        glib::spawn_future_local(async move {
            report(&chat, on_runtime(async move { client.set_room_description(&room, &text).await.map(|_| ()) }).await);
        });
    });
    group.add(&description);
    group
}

fn report(chat: &Chat, result: Result<(), buccanet_sdk::SdkError>) {
    if let Err(error) = result {
        chat.toasts.add_toast(plain_toast(&crate::ui::failure_text(&error)));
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
fn choose_photo(chat: &Rc<Chat>, room_id: String, avatar: adw::Avatar) {
    let filter = gtk::FileFilter::new();
    filter.add_mime_type("image/*");
    let filters = gtk::gio::ListStore::new::<gtk::FileFilter>();
    filters.append(&filter);
    let dialog = gtk::FileDialog::builder().title(tr("Change photo…")).filters(&filters).modal(true).build();
    let parent = chat.toasts.root().and_downcast::<gtk::Window>();
    let (chat, client) = (chat.clone(), chat.client.clone());
    glib::spawn_future_local(async move {
        let Ok(file) = dialog.open_future(parent.as_ref()).await else { return };
        let Ok((bytes, _)) = file.load_contents_future().await else { return };
        let bytes = bytes.to_vec();
        let set = on_runtime(async move {
            let photo = crate::ui::media::prepare::square_photo(&bytes).map_err(buccanet_sdk::SdkError::Invalid)?;
            client.set_room_photo(&room_id, photo).await.map(|_| ())
        })
        .await;
        report(&chat, set);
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
        row.add_prefix(&adw::Avatar::builder().size(32).text(&member.name).show_initials(true).build());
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
fn for_you(chat: &Rc<Chat>, room: &RoomInfo) -> adw::PreferencesGroup {
    let group = adw::PreferencesGroup::builder().title(tr("For you")).build();
    let names = [tr("Every message"), tr("Mentions only"), tr("At most every 10 minutes"), tr("At most every hour"), tr("Off")];
    let level = choice(&tr("Notifications"), &names, LEVELS.iter().position(|level| *level == room.notifications).unwrap_or(0));
    let (handler, room_id) = (chat.clone(), room.room_id.clone());
    level.connect_selected_notify(move |row| {
        let (chat, client, room, chosen) = (handler.clone(), handler.client.clone(), room_id.clone(), LEVELS[row.selected() as usize]);
        glib::spawn_future_local(async move {
            report(&chat, on_runtime(async move { client.set_room_notifications(&room, chosen).await }).await);
        });
    });
    group.add(&level);
    let locked = adw::SwitchRow::builder().title(tr("Lock")).subtitle(tr("Opens with your passcode")).active(room.locked).build();
    let (handler, room_id, name, was) = (chat.clone(), room.room_id.clone(), room_name(room), room.locked);
    locked.connect_active_notify(move |_| lock::toggle_room(&handler, &room_id, &name, was));
    group.add(&locked);
    let look = adw::ButtonRow::builder().title(tr("Wallpaper and colour…")).build();
    let (handler, room_id) = (chat.clone(), room.room_id.clone());
    look.connect_activated(move |_| crate::ui::wallpaper::open(&handler, &room_id));
    group.add(&look);
    group
}

fn choice(title: &str, names: &[String], selected: usize) -> adw::ComboRow {
    let model = gtk::StringList::new(&names.iter().map(String::as_str).collect::<Vec<_>>());
    adw::ComboRow::builder().title(title).model(&model).selected(selected as u32).build()
}

/// Who may write, how long messages last, and what new members receive.
fn settings(chat: &Rc<Chat>, room: &RoomInfo) -> adw::PreferencesGroup {
    let group =
        adw::PreferencesGroup::builder().title(tr("Settings")).description(tr("Every member sees a change in the conversation.")).build();
    let writers = choice(&tr("Who can send messages"), &[tr("Everyone"), tr("Only admins")], usize::from(room.admins_only));
    writers.set_widget_name("admins-only");
    let (handler, room_id) = (chat.clone(), room.room_id.clone());
    writers.connect_selected_notify(move |row| {
        edit(&handler, &room_id, SettingsEdit { admins_only: Some(row.selected() == 1), ..SettingsEdit::default() })
    });
    group.add(&writers);
    let lengths: Vec<String> = DISAPPEARING.iter().map(|secs| if *secs == 0 { tr("Off") } else { notes::duration(*secs) }).collect();
    let at = DISAPPEARING.iter().position(|secs| *secs == room.disappearing_secs).unwrap_or(0);
    let disappearing = choice(&tr("Disappearing messages"), &lengths, at);
    disappearing.set_widget_name("disappearing");
    let (handler, room_id) = (chat.clone(), room.room_id.clone());
    disappearing.connect_selected_notify(move |row| {
        let secs = DISAPPEARING[row.selected() as usize];
        edit(&handler, &room_id, SettingsEdit { disappearing_secs: Some(secs), ..SettingsEdit::default() });
    });
    group.add(&disappearing);
    let history = adw::SwitchRow::builder().title(tr("New members receive earlier messages")).active(room.share_history).build();
    let (handler, room_id) = (chat.clone(), room.room_id.clone());
    history.connect_active_notify(move |row| {
        edit(&handler, &room_id, SettingsEdit { share_history: Some(row.is_active()), ..SettingsEdit::default() })
    });
    group.add(&history);
    group
}

fn edit(chat: &Rc<Chat>, room_id: &str, change: SettingsEdit) {
    let (chat, client, room) = (chat.clone(), chat.client.clone(), room_id.to_string());
    glib::spawn_future_local(async move {
        report(&chat, on_runtime(async move { client.set_room_settings(&room, change).await.map(|_| ()) }).await);
        chat.refresh_rooms().await;
    });
}
