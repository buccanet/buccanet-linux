//! Photos, videos, files and voice messages: picking and preparing them, showing them in
//! bubbles and full screen, saving them, and recording and playing voice.

pub mod cache;
mod editor;
pub mod gallery;
pub mod items;
pub mod link_preview;
pub mod picker;
pub mod prepare;
pub mod preview;
mod thumbnails;
mod trim;
mod video;
mod viewer;
pub mod voice;

use std::rc::Rc;

use buccanet_sdk::ChatMessage;
use gtk::glib;
use gtk::prelude::*;

use super::chat::Chat;
use super::conversation::context::RowEvent;
use super::plain_toast;
use crate::i18n::tr;
use crate::session::on_runtime;

/// What a gesture on an attachment asks.
pub fn on_row_event(chat: &Rc<Chat>, event: RowEvent) {
    match event {
        RowEvent::Media { message, index } => viewer::open(chat, &message, index),
        RowEvent::File { message, index } => save_attachment(chat, &message, index, None),
        RowEvent::CancelUpload { message, attachment_id } => upload(chat, message, attachment_id, false),
        RowEvent::ResumeUpload { message, attachment_id } => upload(chat, message, attachment_id, true),
        RowEvent::Voice { message, index } => chat.player.toggle(chat, &message, index),
        RowEvent::Seek { message, index, fraction } => chat.player.seek(&message.id, index, fraction),
        RowEvent::Speed => chat.player.next_speed(),
        _ => {}
    }
}

/// Saves an attachment where the person chooses, under its own name.
pub fn save_attachment(chat: &Rc<Chat>, message: &ChatMessage, index: usize, parent: Option<&gtk::Window>) {
    let Some(attachment) = message.attachments.get(index).cloned() else { return };
    let extension = attachment.mime.rsplit('/').next().unwrap_or("bin").replace("jpeg", "jpg");
    let name = attachment.name.clone().unwrap_or_else(|| format!("buccanet-{}.{extension}", &attachment.id[..8.min(attachment.id.len())]));
    let dialog = gtk::FileDialog::builder().title(tr("Save")).initial_name(name).modal(true).build();
    let parent = parent.cloned().or_else(|| chat.toasts.root().and_downcast::<gtk::Window>());
    let (chat, client) = (chat.clone(), chat.client.clone());
    glib::spawn_future_local(async move {
        let Ok(file) = dialog.save_future(parent.as_ref()).await else { return };
        let Some(path) = file.path() else { return };
        let id = attachment.id.clone();
        let saved = match on_runtime(async move { client.media(&id).await }).await {
            Some(bytes) => std::fs::write(&path, bytes).map_err(|error| error.to_string()),
            None => Err(tr("This attachment is not on this device yet")),
        };
        let said = match saved {
            Ok(()) => tr("Saved"),
            Err(error) => error,
        };
        chat.toasts.add_toast(plain_toast(&said));
    });
}

/// Stops an upload, or carries it on from the first chunk not sent; the bubble follows through
/// the SDK's update.
fn upload(chat: &Rc<Chat>, message: ChatMessage, attachment_id: String, resume: bool) {
    let (chat, client) = (chat.clone(), chat.client.clone());
    glib::spawn_future_local(async move {
        let room = message.room_id.clone();
        let done = on_runtime(async move {
            if resume { client.resume_upload(&room, &attachment_id).await } else { client.cancel_upload(&room, &attachment_id).await }
        })
        .await;
        if let Err(error) = done {
            chat.toasts.add_toast(plain_toast(&super::failure_text(&error)));
        }
    });
}
