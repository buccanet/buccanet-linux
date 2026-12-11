//! The SDK's events, applied to the chat view: each one changes what it names, in place.

use std::rc::Rc;
use std::sync::Arc;

use buccanet_sdk::{Activity, ChatMessage, ClientEvent, RoomInfo};
use gtk::glib;

use super::chat::Chat;
use super::notifications::Notifier;
use super::{acting, contacts, devices, invitations, plain_toast};
use crate::i18n::{tr, tr_f};
use crate::session::{Host, on_runtime};

/// Applies the SDK's events until the relay forgets this device.
pub fn follow(chat: Rc<Chat>, events: async_channel::Receiver<ClientEvent>, host: Arc<Host>) {
    glib::spawn_future_local(async move {
        while let Ok(event) = events.recv().await {
            // The relay forgot this device: the SDK stopped, and the window goes back to onboarding.
            if matches!(event, ClientEvent::DeviceUnknown) {
                crate::session::forget(&host).await;
                super::window::forgotten(&chat.toasts, host, events);
                return;
            }
            on_event(&chat, event).await;
        }
    });
}

async fn on_event(chat: &Rc<Chat>, event: ClientEvent) {
    match event {
        ClientEvent::JoinedRoom { room } => {
            chat.refresh_rooms().await;
            if !room.devices {
                chat.open_room(&room.room_id, true);
            }
        }
        ClientEvent::ListsUpdated { lists } => {
            chat.set_lists(lists);
            chat.refresh_rooms().await;
        }
        ClientEvent::RoomUpdated { .. } | ClientEvent::LeftRoom { .. } => chat.refresh_rooms().await,
        ClientEvent::HistoryImported { room_id, count, shared_by } => {
            let count = count.to_string();
            chat.toasts.add_toast(plain_toast(&tr_f("{name} shared {count} earlier messages", &[("name", &shared_by), ("count", &count)])));
            chat.refresh_rooms().await;
            reopen(chat, &room_id);
        }
        ClientEvent::Activity { room_id, .. } if chat.selected.borrow().as_deref() == Some(room_id.as_str()) => chat.update_header(),
        ClientEvent::Activity { .. } => {}
        ClientEvent::Connection { live } => connection(chat, live).await,
        ClientEvent::Error { message } => eprintln!("buccanet: {message}"),
        // `follow` handles it before any other.
        ClientEvent::DeviceUnknown => {}
        other => on_message_event(chat, other).await,
    }
}

/// Messages arriving, going out, changing, moving and leaving.
async fn on_message_event(chat: &Rc<Chat>, event: ClientEvent) {
    match event {
        ClientEvent::Message { message } => {
            chat.reminders.plan(chat, &message);
            chat.conversation.add(with_delivery(chat, message.clone()).await);
            chat.refresh_rooms().await;
            Notifier::message(chat, message);
        }
        ClientEvent::ReactionReceived { room_id, emoji, name, excerpt, .. } => Notifier::reaction(chat, &room_id, &emoji, &name, &excerpt),
        ClientEvent::Outgoing { message } => {
            chat.conversation.replace(message);
            chat.refresh_rooms().await;
        }
        ClientEvent::Delivery { room_id, delivered_seq, read_seq } => {
            chat.conversation.delivered(&room_id, delivered_seq, read_seq);
            acting::refresh_receipts(chat);
        }
        ClientEvent::MessageUpdated { message } => {
            chat.reminders.plan(chat, &message);
            acting::follow_reactions(chat, &message.id);
            chat.conversation.replace(message);
            chat.refresh_rooms().await;
        }
        ClientEvent::Transfer { room_id, message_id, attachment_id, done, total } => {
            chat.conversation.transfer(&room_id, &message_id, &attachment_id, done, total);
        }
        ClientEvent::MessagesRemoved { room_id, ids } => {
            chat.conversation.remove(&room_id, &ids);
            chat.refresh_rooms().await;
        }
        ClientEvent::ChangeRefused { room_id, message_id, change, text, reason } => {
            refused(chat, &room_id, &message_id, &change, text, &reason)
        }
        other => on_membership_event(chat, other).await,
    }
}

/// Join requests, invitations, contacts and devices.
async fn on_membership_event(chat: &Rc<Chat>, event: ClientEvent) {
    match event {
        ClientEvent::JoinRequested { request } => {
            let place = if request.code.is_some() { tr("Open Devices to compare its code.") } else { tr("Open People to let them in.") };
            chat.toasts.add_toast(plain_toast(&tr_f("{name} asks to join. {place}", &[("name", &request.name), ("place", &place)])));
            chat.pending.borrow_mut().push(request);
            devices::redraw(chat);
        }
        ClientEvent::JoinRejected { .. } => chat.toasts.add_toast(plain_toast(&tr("Your request to join was declined."))),
        // Any admin decided, here or on another device: the request no longer waits.
        ClientEvent::JoinClosed { request_id, .. } => {
            chat.pending.borrow_mut().retain(|pending| pending.request_id != request_id);
            devices::redraw(chat);
        }
        ClientEvent::ContactsUpdated { contacts } => contacts::updated(chat, contacts),
        ClientEvent::DevicesUpdated { devices } => devices::updated(chat, devices),
        ClientEvent::Invited { invitation } => {
            let said = tr_f("{name} sent you an invitation. It waits above your rooms.", &[("name", &invitation.name)]);
            chat.toasts.add_toast(plain_toast(&said));
            invitations::load(chat).await;
        }
        _ => {}
    }
}

/// A message of the person from another of its devices comes without ticks: the SDK's stored
/// copy carries how far it got.
async fn with_delivery(chat: &Chat, message: ChatMessage) -> ChatMessage {
    if !message.own {
        return message;
    }
    let (client, room_id, id) = (chat.client.clone(), message.room_id.clone(), message.id.clone());
    let window = on_runtime(async move { client.message_window(&room_id, &id, 0).await }).await;
    window.ok().flatten().and_then(|page| page.messages.into_iter().next()).unwrap_or(message)
}

/// A change the relay refused: the SDK puts the message back as it was, and a refused edit's
/// text goes back to the composer to try again.
fn refused(chat: &Rc<Chat>, room_id: &str, message_id: &str, change: &str, text: Option<String>, reason: &str) {
    let said = match change {
        "edit" => tr_f("Your edit was not saved: {reason}", &[("reason", reason)]),
        _ => tr_f("That change was not made: {reason}", &[("reason", reason)]),
    };
    chat.toasts.add_toast(plain_toast(&said));
    if let (Some(text), Some(true)) = (text, chat.selected.borrow().as_deref().map(|open| open == room_id)) {
        chat.composer.start_edit(message_id, &text);
    }
}

/// Reads the open conversation again after a history share filled it in.
fn reopen(chat: &Rc<Chat>, room_id: &str) {
    if chat.conversation.room().as_deref() != Some(room_id) {
        return;
    }
    let room = chat.rooms.borrow().iter().find(|room| room.room_id == room_id).cloned();
    if let Some(room) = room {
        chat.conversation.open(&room);
    }
}

/// A quiet line under the app's name while the relay is out of reach; once connected, what
/// waited on the relay is read again.
async fn connection(chat: &Rc<Chat>, live: bool) {
    chat.status.set_subtitle(&if live { String::new() } else { tr("Offline") });
    if live {
        chat.load_pending().await;
        devices::redraw(chat);
        invitations::load(chat).await;
    }
}

/// Who types in the room now, the person's own devices aside.
pub fn typing_line(room: &RoomInfo, activity: &[Activity]) -> Option<String> {
    let names: Vec<&str> = activity
        .iter()
        .filter(|activity| activity.typing)
        .filter_map(|activity| room.members.iter().find(|member| member.device_id == activity.device_id && !member.own))
        .map(|member| member.name.split_whitespace().next().unwrap_or(&member.name))
        .collect();
    match names.as_slice() {
        [] => None,
        [one] => Some(tr_f("{name} is typing…", &[("name", one)])),
        [first, second] => Some(tr_f("{first} and {second} are typing…", &[("first", first), ("second", second)])),
        _ => Some(tr("Several people are typing…")),
    }
}
