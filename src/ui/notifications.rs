//! Desktop notifications: one per room, updated as messages arrive with the sender and the
//! text, when the SDK's `notifies` says so and the person is not looking at the room. Reading
//! the room on any device withdraws it. A locked room's notification says only "New message".
//! A click opens the room; Reply opens it with the keyboard in the composer.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use buccanet_sdk::{ChatMessage, RoomInfo};
use gtk::prelude::*;
use gtk::{gio, glib};

use super::chat::Chat;
use super::rich_text;
use super::rooms::room_name;
use crate::i18n::{tr, tr_f};
use crate::session::on_runtime;

/// The newest lines a room's notification keeps.
const LINES_KEPT: usize = 4;

#[derive(Default)]
pub struct Notifier {
    /// The lines each room's notification shows, oldest first.
    lines: RefCell<HashMap<String, Vec<String>>>,
}

fn id_of(room_id: &str) -> String {
    format!("room-{room_id}")
}

fn application(chat: &Chat) -> Option<gio::Application> {
    chat.toasts.root().and_downcast::<gtk::Window>().and_then(|window| window.application()).map(|app| app.upcast())
}

/// The person sees the room now: the window is in front and the room open.
fn looking_at(chat: &Chat, room_id: &str) -> bool {
    let active = chat.toasts.root().and_downcast::<gtk::Window>().is_some_and(|window| window.is_active());
    active && chat.selected.borrow().as_deref() == Some(room_id)
}

impl Notifier {
    /// A message arrived: the room's notification shows it, if the SDK says it notifies.
    pub fn message(chat: &Rc<Chat>, message: ChatMessage) {
        if message.own || message.system.is_some() || looking_at(chat, &message.room_id) {
            return;
        }
        let (chat, client) = (chat.clone(), chat.client.clone());
        glib::spawn_future_local(async move {
            let asked = message.clone();
            if on_runtime(async move { client.notifies(&asked).await }).await {
                chat.notifier.show(&chat, &message);
            }
        });
    }

    fn show(&self, chat: &Chat, message: &ChatMessage) {
        let Some(app) = application(chat) else { return };
        let room = chat.rooms.borrow().iter().find(|room| room.room_id == message.room_id).cloned();
        let Some(room) = room else { return };
        let notification = if room.locked {
            let notification = gio::Notification::new("Buccanet");
            notification.set_body(Some(&tr("New message")));
            notification
        } else {
            let notification = gio::Notification::new(&room_name(&room));
            notification.set_body(Some(&self.add_line(&room, message)));
            notification
        };
        add_actions(&notification, &room.room_id);
        app.send_notification(Some(&id_of(&room.room_id)), &notification);
    }

    fn add_line(&self, room: &RoomInfo, message: &ChatMessage) -> String {
        let text = rich_text::plain(&message.text).split_whitespace().collect::<Vec<_>>().join(" ");
        let line = if room.peer.is_some() { text } else { format!("{}: {text}", message.author_name) };
        let mut lines = self.lines.borrow_mut();
        let kept = lines.entry(room.room_id.clone()).or_default();
        kept.push(line);
        let extra = kept.len().saturating_sub(LINES_KEPT);
        kept.drain(..extra);
        kept.join("\n")
    }

    /// Someone reacted to a message of the person.
    pub fn reaction(chat: &Chat, room_id: &str, emoji: &str, name: &str, excerpt: &str) {
        let Some(app) = application(chat) else { return };
        if looking_at(chat, room_id) {
            return;
        }
        let room = chat.rooms.borrow().iter().find(|room| room.room_id == room_id).cloned();
        let Some(room) = room else { return };
        let (title, body) = if room.locked {
            ("Buccanet".to_string(), tr("New reaction"))
        } else {
            let excerpt = rich_text::plain(excerpt);
            (room_name(&room), tr_f("{name} reacted {emoji} to “{excerpt}”", &[("name", name), ("emoji", emoji), ("excerpt", &excerpt)]))
        };
        let notification = gio::Notification::new(&title);
        notification.set_body(Some(&body));
        add_actions(&notification, room_id);
        app.send_notification(Some(&format!("reaction-{room_id}")), &notification);
    }

    /// Rooms read here or on another device lose their notifications.
    pub fn withdraw_read(&self, chat: &Chat, rooms: &[RoomInfo]) {
        let Some(app) = application(chat) else { return };
        let mut lines = self.lines.borrow_mut();
        let read: Vec<&RoomInfo> = rooms.iter().filter(|room| room.unread == 0 && lines.contains_key(&room.room_id)).collect();
        for room in read {
            lines.remove(&room.room_id);
            app.withdraw_notification(&id_of(&room.room_id));
            app.withdraw_notification(&format!("reaction-{}", room.room_id));
        }
    }
}

fn add_actions(notification: &gio::Notification, room_id: &str) {
    let target = room_id.to_variant();
    notification.set_default_action_and_target_value("app.open-room", Some(&target));
    notification.add_button_with_target_value(&tr("Reply"), "app.reply-room", Some(&target));
}

/// The application actions a notification names: open the room, or open it to reply.
pub fn install_actions(chat: &Rc<Chat>) {
    let Some(app) = chat.toasts.root().and_downcast::<gtk::Window>().and_then(|window| window.application()) else { return };
    for (name, focus) in [("open-room", false), ("reply-room", true)] {
        let action = gio::SimpleAction::new(name, Some(glib::VariantTy::STRING));
        let weak = Rc::downgrade(chat);
        action.connect_activate(move |_, target| {
            let (Some(chat), Some(room_id)) = (weak.upgrade(), target.and_then(|target| target.get::<String>())) else { return };
            if let Some(window) = chat.toasts.root().and_downcast::<gtk::Window>() {
                window.present();
            }
            chat.open_room(&room_id, true);
            if focus {
                chat.composer.focus();
            }
        });
        app.add_action(&action);
    }
}
