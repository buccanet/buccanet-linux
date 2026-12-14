//! What the composer asks, done in the order asked: drafts and texts go to the SDK one after
//! the other, so rapid sends keep their order and a draft never comes back after its text left.
//! Photos, files and voice messages are queued the same way. Retry and Discard on a failed
//! bubble are the `conversation` actions.

use std::rc::Rc;

use adw::prelude::*;
use buccanet_sdk::{Client, LinkPreview};
use gtk::{gio, glib};

use super::chat::Chat;
use super::composer::Request;
use super::plain_toast;
use crate::session::{RUNTIME, on_runtime};

/// Serves the composer's requests until the chat goes.
pub fn follow(chat: &Rc<Chat>, requests: async_channel::Receiver<Request>) {
    let weak = Rc::downgrade(chat);
    glib::spawn_future_local(async move {
        while let Ok(request) = requests.recv().await {
            let Some(chat) = weak.upgrade() else { return };
            match request {
                Request::Typing { room_id, active } => composing(&chat.client, room_id, active, false),
                Request::Recording { room_id, active } => composing(&chat.client, room_id, active, true),
                Request::Draft { room_id, text, reply_to } => keep_draft(&chat.client, room_id, text, reply_to).await,
                Request::Send { room_id, text, reply_to, preview } => send(&chat, room_id, text, reply_to, preview).await,
                Request::Edit { room_id, message_id, text } => edit(&chat, room_id, message_id, text).await,
                Request::Media { room_id, caption, drafts } => send_media(&chat, room_id, caption, drafts).await,
                Request::Paste => super::media::picker::paste(&chat),
                Request::RoomsChanged => chat.refresh_rooms().await,
                Request::Problem(text) => chat.toasts.add_toast(plain_toast(&text)),
                Request::NewChat { person_id } => super::contacts::open_direct(&chat, person_id),
            }
        }
    });
}

/// Typing goes out on its own: the SDK paces it, and it never holds a text back.
/// Tells the room the person types, or records a voice message, or stopped. Members see it
/// for a while; nothing waits on it.
fn composing(client: &Client, room_id: String, active: bool, voice: bool) {
    let client = client.clone();
    RUNTIME.get().expect("runtime set in main").spawn(async move {
        let _ = if voice { client.set_recording(&room_id, active).await } else { client.set_typing(&room_id, active).await };
    });
}

async fn keep_draft(client: &Client, room_id: String, text: String, reply_to: Option<String>) {
    let client = client.clone();
    if let Err(error) = on_runtime(async move { client.set_draft(&room_id, &text, reply_to.as_deref()).await }).await {
        eprintln!("buccanet: draft not kept: {error}");
    }
}

/// Queues the text, as a reply when it answers a message: its bubble shows at once with a
/// clock, and the outbox sends it. A text the SDK cannot queue goes back to the composer.
async fn send(chat: &Rc<Chat>, room_id: String, text: String, reply_to: Option<String>, preview: Option<LinkPreview>) {
    let started = std::time::Instant::now();
    let client = chat.client.clone();
    let (room, queued_text) = (room_id.clone(), text.clone());
    let queued = on_runtime(async move {
        match (preview, reply_to) {
            (Some(preview), reply_to) => client.queue_with_preview(&room, &queued_text, reply_to, preview).await,
            (None, Some(target)) => client.queue_reply(&room, &queued_text, &target).await,
            (None, None) => client.queue_text(&room, &queued_text).await,
        }
    });
    match queued.await {
        Ok(message) => {
            chat.conversation.add(message);
            super::timings::report("optimistic message", started);
            chat.refresh_rooms().await;
        }
        Err(error) => {
            chat.composer.give_back(&room_id, &text);
            chat.toasts.add_toast(plain_toast(&super::failure_text(&error)));
        }
    }
}

/// Queues photos, videos, files or a voice message as one message: its bubble shows at once
/// and the uploads follow.
pub async fn send_media(chat: &Rc<Chat>, room_id: String, caption: String, drafts: Vec<buccanet_sdk::AttachmentDraft>) {
    let client = chat.client.clone();
    match on_runtime(async move { client.queue_media(&room_id, &caption, drafts, None).await }).await {
        Ok(message) => {
            chat.conversation.add(message);
            chat.refresh_rooms().await;
        }
        Err(error) => chat.toasts.add_toast(plain_toast(&super::failure_text(&error))),
    }
}

/// Saves an edit: the bubble changes in place and shows Edited. A refused edit comes back to the
/// composer.
async fn edit(chat: &Rc<Chat>, room_id: String, message_id: String, text: String) {
    let client = chat.client.clone();
    let (room, id, new_text) = (room_id.clone(), message_id.clone(), text.clone());
    match on_runtime(async move { client.edit_message(&room, &id, &new_text).await }).await {
        Ok(message) => {
            chat.conversation.replace(message);
            chat.refresh_rooms().await;
        }
        Err(error) => {
            chat.composer.start_edit(&message_id, &text);
            chat.toasts.add_toast(plain_toast(&super::failure_text(&error)));
        }
    }
}

/// The actions a failed bubble's buttons name, with the message id as their target.
pub fn install_actions(chat: &Rc<Chat>) {
    let group = gio::SimpleActionGroup::new();
    let retry = gio::SimpleAction::new("retry", Some(glib::VariantTy::STRING));
    let weak = Rc::downgrade(chat);
    retry.connect_activate(move |_, target| {
        if let (Some(chat), Some(id)) = (weak.upgrade(), target.and_then(|target| target.get::<String>())) {
            glib::spawn_future_local(async move { retry_message(&chat, id).await });
        }
    });
    let discard = gio::SimpleAction::new("discard", Some(glib::VariantTy::STRING));
    let weak = Rc::downgrade(chat);
    discard.connect_activate(move |_, target| {
        if let (Some(chat), Some(id)) = (weak.upgrade(), target.and_then(|target| target.get::<String>())) {
            glib::spawn_future_local(async move { discard_message(&chat, id).await });
        }
    });
    group.add_action(&retry);
    group.add_action(&discard);
    chat.toasts.insert_action_group("conversation", Some(&group));
}

async fn retry_message(chat: &Rc<Chat>, message_id: String) {
    let Some(room_id) = chat.conversation.room() else { return };
    let client = chat.client.clone();
    match on_runtime(async move { client.retry_message(&room_id, &message_id).await }).await {
        Ok(message) => chat.conversation.replace(message),
        Err(error) => chat.toasts.add_toast(plain_toast(&super::failure_text(&error))),
    }
}

async fn discard_message(chat: &Rc<Chat>, message_id: String) {
    let Some(room_id) = chat.conversation.room() else { return };
    let (client, id) = (chat.client.clone(), message_id.clone());
    match on_runtime(async move { client.discard_message(&room_id, &id).await }).await {
        Ok(()) => {
            if let Some(room_id) = chat.conversation.room() {
                chat.conversation.remove(&room_id, &[message_id]);
            }
            chat.refresh_rooms().await;
        }
        Err(error) => chat.toasts.add_toast(plain_toast(&super::failure_text(&error))),
    }
}
