//! Deleting messages. "Delete for me" hides them on the person's devices at once, with Undo for
//! five seconds; "Delete for everyone", offered only for the messages that allow it, asks first
//! in an in app dialog and leaves "This message was deleted" in their place.

use std::rc::Rc;

use adw::prelude::*;
use buccanet_sdk::{ChatMessage, Client};
use gtk::glib;

use crate::i18n::{ntr_f, tr};
use crate::session::on_runtime;
use crate::ui::chat::Chat;
use crate::ui::plain_toast;

/// How long Undo stays offered, in seconds.
const UNDO_SECS: u32 = 5;

/// Asks how to delete the messages, offering for everyone only where it is allowed.
pub fn ask(chat: &Rc<Chat>, messages: Vec<ChatMessage>) {
    let chat = chat.clone();
    glib::spawn_future_local(async move {
        let client = chat.client.clone();
        let asked = messages.clone();
        let for_everyone: Vec<ChatMessage> = on_runtime(async move { deletable_for_everyone(&client, asked).await }).await;
        present(&chat, messages, for_everyone);
    });
}

async fn deletable_for_everyone(client: &Client, messages: Vec<ChatMessage>) -> Vec<ChatMessage> {
    let mut allowed = Vec::new();
    for message in messages {
        if client.message_actions(&message.room_id, &message.id).await.is_ok_and(|actions| actions.delete_for_everyone) {
            allowed.push(message);
        }
    }
    allowed
}

fn present(chat: &Rc<Chat>, messages: Vec<ChatMessage>, for_everyone: Vec<ChatMessage>) {
    let count = messages.len() as u32;
    let heading = ntr_f("Delete this message?", "Delete {count} messages?", count, &[]);
    let body = if for_everyone.is_empty() {
        ntr_f(
            "It disappears from your devices. Others still see it.",
            "They disappear from your devices. Others still see them.",
            count,
            &[],
        )
    } else {
        ntr_f(
            "Delete for everyone leaves a note in its place for every member. Delete for me hides it on your devices only.",
            "Delete for everyone leaves a note in their place for every member. Delete for me hides them on your devices only.",
            count,
            &[],
        )
    };
    let dialog = adw::AlertDialog::new(Some(&heading), Some(&body));
    dialog.add_response("cancel", &tr("Cancel"));
    dialog.add_response("me", &tr("Delete for me"));
    if !for_everyone.is_empty() {
        dialog.add_response("everyone", &tr("Delete for everyone"));
        dialog.set_response_appearance("everyone", adw::ResponseAppearance::Destructive);
    }
    dialog.set_close_response("cancel");
    let (handler, chosen) = (chat.clone(), messages);
    dialog.connect_response(None, move |_, response| match response {
        "me" => for_me(&handler, chosen.clone()),
        "everyone" => everywhere(&handler, for_everyone.clone()),
        _ => {}
    });
    dialog.present(Some(&chat.toasts));
    super::selection_bar::finish(chat);
}

/// Hides the messages on the person's devices, with Undo.
fn for_me(chat: &Rc<Chat>, messages: Vec<ChatMessage>) {
    let Some(room_id) = messages.first().map(|message| message.room_id.clone()) else { return };
    let ids: Vec<String> = messages.iter().map(|message| message.id.clone()).collect();
    chat.conversation.remove(&room_id, &ids);
    let (handler, client, room, hidden) = (chat.clone(), chat.client.clone(), room_id.clone(), ids.clone());
    glib::spawn_future_local(async move {
        let done = on_runtime(async move {
            for id in &hidden {
                client.delete_for_me(&room, id).await?;
            }
            Ok::<_, buccanet_sdk::SdkError>(())
        })
        .await;
        match done {
            Ok(()) => offer_undo(&handler, room_id, ids),
            Err(error) => handler.toasts.add_toast(plain_toast(&crate::ui::failure_text(&error))),
        }
    });
}

fn offer_undo(chat: &Rc<Chat>, room_id: String, ids: Vec<String>) {
    let said = ntr_f("{count} message deleted", "{count} messages deleted", ids.len() as u32, &[]);
    let toast = adw::Toast::builder().custom_title(&crate::ui::toast_text(&said)).button_label(tr("Undo")).timeout(UNDO_SECS).build();
    let chat_for_undo = chat.clone();
    toast.connect_button_clicked(move |_| undo(&chat_for_undo, room_id.clone(), ids.clone()));
    chat.toasts.add_toast(toast);
}

/// Shows the hidden messages again, each read back from the device's history.
fn undo(chat: &Rc<Chat>, room_id: String, ids: Vec<String>) {
    let (chat, client) = (chat.clone(), chat.client.clone());
    glib::spawn_future_local(async move {
        let back = on_runtime(async move {
            let mut back = Vec::new();
            for id in &ids {
                client.undo_delete_for_me(&room_id, id).await?;
                if let Some(page) = client.message_window(&room_id, id, 0).await? {
                    back.extend(page.messages.into_iter().filter(|message| &message.id == id));
                }
            }
            Ok::<_, buccanet_sdk::SdkError>(back)
        })
        .await;
        match back {
            Ok(messages) => messages.into_iter().for_each(|message| chat.conversation.replace(message)),
            Err(error) => chat.toasts.add_toast(plain_toast(&crate::ui::failure_text(&error))),
        }
    });
}

/// Deletes the messages for every member; each turns into a note through the SDK's update.
fn everywhere(chat: &Rc<Chat>, messages: Vec<ChatMessage>) {
    let (chat, client) = (chat.clone(), chat.client.clone());
    glib::spawn_future_local(async move {
        let done = on_runtime(async move {
            for message in &messages {
                client.delete_for_everyone(&message.room_id, &message.id).await?;
            }
            Ok::<_, buccanet_sdk::SdkError>(())
        })
        .await;
        if let Err(error) = done {
            chat.toasts.add_toast(plain_toast(&crate::ui::failure_text(&error)));
        }
    });
}
