//! The menu of a room in the list: Pin, Mark as read or unread, Archive, the notification level,
//! the lists it belongs to, and Lock. Each change goes to every device of the person through
//! the SDK, which answers with `RoomUpdated`.

use std::future::Future;
use std::rc::Rc;

use buccanet_sdk::{ChatList, Client, NotificationLevel, RoomInfo, SdkError};
use gtk::prelude::*;
use gtk::{gio, glib};

use crate::i18n::tr;
use crate::session::on_runtime;
use crate::ui::chat::Chat;
use crate::ui::{lock, plain_toast};

/// What a menu entry does, with the chat.
type RoomAct = Box<dyn Fn(&Rc<Chat>)>;

/// The levels a room's notifications take, in the order the menu offers them.
fn levels() -> [(NotificationLevel, &'static str, String); 5] {
    [
        (NotificationLevel::Every, "every", tr("Every message")),
        (NotificationLevel::Mentions, "mentions", tr("Mentions only")),
        (NotificationLevel::TenMinutes, "ten-minutes", tr("At most every 10 minutes")),
        (NotificationLevel::Hourly, "hourly", tr("At most every hour")),
        (NotificationLevel::Off, "off", tr("Off")),
    ]
}

pub fn open(chat: &Rc<Chat>, anchor: &gtk::Widget, room: &RoomInfo, lists: &[ChatList]) {
    let menu = gio::Menu::new();
    let first = gio::Menu::new();
    first.append(Some(&if room.pinned_at_ms.is_some() { tr("Unpin") } else { tr("Pin") }), Some("room.pin"));
    let unread = room.unread > 0 || room.marked_unread;
    first.append(Some(&if unread { tr("Mark as read") } else { tr("Mark as unread") }), Some("room.unread"));
    first.append(Some(&if room.archived { tr("Unarchive") } else { tr("Archive") }), Some("room.archive"));
    menu.append_section(None, &first);
    let notifications = gio::Menu::new();
    for (_, name, label) in levels() {
        notifications.append(Some(&label), Some(&format!("room.notify::{name}")));
    }
    menu.append_submenu(Some(&tr("Notifications")), &notifications);
    menu.append_submenu(Some(&tr("Lists")), &lists_menu(lists));
    let last = gio::Menu::new();
    last.append(Some(&tr("Wallpaper and colour…")), Some("room.look"));
    last.append(Some(&if room.locked { tr("Unlock") } else { tr("Lock") }), Some("room.lock"));
    menu.append_section(None, &last);
    let popover = gtk::PopoverMenu::from_model(Some(&menu));
    popover.set_widget_name("room-menu");
    popover.insert_action_group("room", Some(&actions(chat, room, lists)));
    popover.set_parent(anchor);
    popover.connect_closed(|popover| {
        let popover = popover.clone();
        glib::idle_add_local_once(move || popover.unparent());
    });
    popover.popup();
}

fn lists_menu(lists: &[ChatList]) -> gio::Menu {
    let menu = gio::Menu::new();
    let names = gio::Menu::new();
    for (index, list) in lists.iter().enumerate() {
        names.append(Some(&list.name), Some(&format!("room.list-{index}")));
    }
    menu.append_section(None, &names);
    menu.append(Some(&tr("New list…")), Some("room.new-list"));
    menu
}

fn actions(chat: &Rc<Chat>, room: &RoomInfo, lists: &[ChatList]) -> gio::SimpleActionGroup {
    let group = gio::SimpleActionGroup::new();
    let id = room.room_id.clone();
    let (pinned, archived, unread, last_seq) =
        (room.pinned_at_ms.is_some(), room.archived, room.unread > 0 || room.marked_unread, room.last_seq);
    let simple: [(&str, RoomAct); 4] = [
        ("pin", Box::new(with(&id, move |client, room| async move { client.set_room_pinned(&room, !pinned).await }))),
        ("archive", Box::new(with(&id, move |client, room| async move { client.set_archived(&room, !archived).await }))),
        ("unread", Box::new(with(&id, move |client, room| async move { mark(client, room, unread, last_seq).await }))),
        ("new-list", Box::new(|chat: &Rc<Chat>| crate::ui::lists::create(chat))),
    ];
    for (name, act) in simple {
        add(&group, chat, name, act);
    }
    let (locked, name) = (room.locked, crate::ui::rooms::room_name(room));
    let lock_id = id.clone();
    add(&group, chat, "lock", Box::new(move |chat| lock::toggle_room(chat, &lock_id, &name, locked)));
    let look_id = id.clone();
    add(&group, chat, "look", Box::new(move |chat| crate::ui::wallpaper::open(chat, &look_id)));
    group.add_action(&notify_action(chat, room));
    for (index, list) in lists.iter().enumerate() {
        group.add_action(&list_action(chat, room, index, list));
    }
    group
}

fn add(group: &gio::SimpleActionGroup, chat: &Rc<Chat>, name: &str, act: RoomAct) {
    let action = gio::SimpleAction::new(name, None);
    let chat = chat.clone();
    action.connect_activate(move |_, _| act(&chat));
    group.add_action(&action);
}

/// Marking read reads the room up to its newest message and drops the mark.
async fn mark(client: Client, room: String, unread: bool, last_seq: u64) -> Result<(), SdkError> {
    if unread {
        client.set_marked_unread(&room, false).await?;
        client.mark_read(&room, last_seq).await.map(|_| ())
    } else {
        client.set_marked_unread(&room, true).await
    }
}

/// A change to one room, run on the SDK; a failure says why.
fn with<F, Fut>(room_id: &str, call: F) -> impl Fn(&Rc<Chat>) + 'static
where
    F: Fn(Client, String) -> Fut + 'static,
    Fut: Future<Output = Result<(), SdkError>> + Send + 'static,
{
    let room_id = room_id.to_string();
    move |chat| {
        let (chat, future) = (chat.clone(), call(chat.client.clone(), room_id.clone()));
        glib::spawn_future_local(async move {
            if let Err(error) = on_runtime(future).await {
                chat.toasts.add_toast(plain_toast(&crate::ui::failure_text(&error)));
            }
            chat.refresh_rooms().await;
        });
    }
}

/// The notification level as a choice of five, the room's own marked.
fn notify_action(chat: &Rc<Chat>, room: &RoomInfo) -> gio::SimpleAction {
    let current = levels().into_iter().find(|(level, _, _)| *level == room.notifications).map_or("every", |(_, name, _)| name);
    let action = gio::SimpleAction::new_stateful("notify", Some(glib::VariantTy::STRING), &current.to_variant());
    let (chat, room_id) = (chat.clone(), room.room_id.clone());
    action.connect_activate(move |action, target| {
        let Some(name) = target.and_then(|target| target.get::<String>()) else { return };
        let Some((level, _, _)) = levels().into_iter().find(|(_, known, _)| *known == name) else { return };
        action.set_state(&name.to_variant());
        with(&room_id, move |client, room| async move { client.set_room_notifications(&room, level).await })(&chat);
    });
    action
}

/// A list the room belongs to or not, checked when it does.
fn list_action(chat: &Rc<Chat>, room: &RoomInfo, index: usize, list: &ChatList) -> gio::SimpleAction {
    let member = room.lists.contains(&list.id);
    let action = gio::SimpleAction::new_stateful(&format!("list-{index}"), None, &member.to_variant());
    let (chat, room_id, list_id, current) = (chat.clone(), room.room_id.clone(), list.id.clone(), room.lists.clone());
    action.connect_activate(move |_, _| {
        let mut lists = current.clone();
        if member {
            lists.retain(|id| *id != list_id);
        } else {
            lists.push(list_id.clone());
        }
        with(&room_id, move |client, room| {
            let lists = lists.clone();
            async move { client.set_room_lists(&room, lists).await }
        })(&chat);
    });
    action
}
