//! Acting on messages: what a gesture on a row asks, and each action of the message menu and
//! of the selection bar, done through the SDK. A change shows at once through the message the
//! SDK returns; a refused one comes back as a `ChangeRefused` event.

mod delete;
mod forward;
pub mod menu;
pub mod pins;
mod reactions_sheet;
pub mod selection_bar;
mod sheets;
pub mod starred;

use std::future::Future;
use std::rc::Rc;

use buccanet_sdk::{ChatMessage, Client, SdkError};
use gtk::glib;
use gtk::prelude::*;

use super::chat::Chat;
use super::conversation::context::RowEvent;
use super::{dialogs, plain_toast};
use crate::i18n::tr;
use crate::session::on_runtime;

pub use reactions_sheet::{ReactionsSheet, follow as follow_reactions};
pub use sheets::refresh_receipts;

/// An action of the message menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Act {
    Reply,
    /// Answer the author in a direct chat, quoting the message with its room.
    ReplyPrivately,
    Copy,
    Forward,
    /// Forward, for a message whose attachments this computer does not hold yet.
    ForwardNotHeld,
    Star,
    Pin,
    Edit,
    Info,
    Select,
    Delete,
}

impl Act {
    fn name(self) -> &'static str {
        match self {
            Act::Reply => "reply",
            Act::ReplyPrivately => "reply-privately",
            Act::Copy => "copy",
            Act::Forward => "forward",
            Act::ForwardNotHeld => "forward-not-held",
            Act::Star => "star",
            Act::Pin => "pin",
            Act::Edit => "edit",
            Act::Info => "info",
            Act::Select => "select",
            Act::Delete => "delete",
        }
    }
}

/// What the person did on a row of the conversation.
pub fn on_row_event(chat: &Rc<Chat>, event: RowEvent) {
    match event {
        RowEvent::Menu { anchor, message } => open_menu(chat, anchor, message),
        RowEvent::React { message, emoji } => react(chat, &message, &emoji),
        RowEvent::Reactions(message) => reactions_sheet::open(chat, &message),
        RowEvent::Reply(message) if message.seq > 0 && !message.deleted => chat.composer.start_reply(&message),
        RowEvent::Quote(id) => chat.conversation.jump_to(&id),
        RowEvent::QuoteElsewhere { room_id, id } => chat.open_room_at(&room_id, &id),
        RowEvent::Toggle(id) => {
            chat.conversation.toggle_selected(&id);
            selection_bar::changed(chat);
        }
        RowEvent::Reply(_) => {}
        RowEvent::Member(device_id) => super::room_info::member_sheet(chat, &device_id),
        RowEvent::Everyone => dialogs::people(chat),
        RowEvent::AddSharedContact { message, button } => super::share_contact::add(chat, &message, &button),
        RowEvent::MessagePerson(person) => super::contacts::open_direct(chat, person),
        RowEvent::Unfold(id) => chat.conversation.unfold(&id),
        RowEvent::Vote { .. }
        | RowEvent::ClosePoll(_)
        | RowEvent::PollVoters(_)
        | RowEvent::Rsvp { .. }
        | RowEvent::EditEvent(_)
        | RowEvent::CancelEvent(_) => super::gatherings::on_row_event(chat, event),
        media => super::media::on_row_event(chat, media),
    }
}

/// The menu shows what the SDK allows on the message now.
fn open_menu(chat: &Rc<Chat>, anchor: gtk::Widget, message: ChatMessage) {
    if chat.conversation.selecting() {
        return;
    }
    let (chat, client, started) = (chat.clone(), chat.client.clone(), std::time::Instant::now());
    glib::spawn_future_local(async move {
        let (room, id) = (message.room_id.clone(), message.id.clone());
        let allowed = on_runtime(async move { client.message_actions(&room, &id).await }).await;
        super::timings::report("message actions", started);
        match allowed {
            Ok(allowed) if anchor.is_mapped() => {
                menu::open(&chat, &anchor, &message, allowed);
                super::timings::report("message menu", started);
            }
            Ok(_) => {}
            Err(error) => chat.toasts.add_toast(plain_toast(&super::failure_text(&error))),
        }
    });
}

pub fn perform(chat: &Rc<Chat>, act: Act, message: &ChatMessage) {
    match act {
        Act::Reply => chat.composer.start_reply(message),
        Act::ReplyPrivately => reply_privately(chat, message),
        Act::Copy => copy(chat, std::slice::from_ref(message)),
        Act::Forward => forward::open(chat, vec![message.clone()]),
        Act::ForwardNotHeld => {
            chat.toasts.add_toast(plain_toast(&tr("Open the attachment once so this computer holds it, then forward it.")))
        }
        Act::Star => star(chat, vec![message.clone()], !message.starred),
        Act::Pin => pins::ask(chat, message),
        Act::Edit if message.poll.is_some() => super::gatherings::edit_question(chat, message),
        Act::Edit if message.event.is_some() => super::gatherings::edit_event(chat, message),
        Act::Edit => chat.composer.start_edit(&message.id, &message.text),
        Act::Info => sheets::receipts(chat, message),
        Act::Select => {
            chat.conversation.start_selection(&message.id);
            selection_bar::changed(chat);
        }
        Act::Delete => delete::ask(chat, vec![message.clone()]),
    }
}

/// Reacts with an emoji; the person's current one is taken back instead.
pub fn react(chat: &Rc<Chat>, message: &ChatMessage, emoji: &str) {
    let again = message.reactions.iter().any(|reaction| reaction.mine && reaction.emoji == emoji);
    if !again {
        crate::ui::composer::emoji_use::note(emoji);
    }
    let emoji = if again { String::new() } else { emoji.to_string() };
    let (room, id) = (message.room_id.clone(), message.id.clone());
    apply(chat, move |client| async move { client.react(&room, &id, &emoji).await });
}

/// The messages' text as plain text, oldest first; several carry their authors.
pub fn copy(chat: &Chat, messages: &[ChatMessage]) {
    let readable: Vec<&ChatMessage> = messages.iter().filter(|message| !message.deleted && !message.text.is_empty()).collect();
    let text = match readable.as_slice() {
        [one] => one.text.clone(),
        many => many.iter().map(|message| format!("{}: {}", message.author_name, message.text)).collect::<Vec<_>>().join("\n"),
    };
    chat.toasts.clipboard().set_text(&text);
    chat.toasts.add_toast(plain_toast(&tr("Copied")));
}

pub fn star(chat: &Rc<Chat>, messages: Vec<ChatMessage>, starred: bool) {
    for message in messages.into_iter().filter(|message| message.seq > 0 && !message.deleted) {
        let (room, id) = (message.room_id, message.id);
        apply(chat, move |client| async move { client.set_starred(&room, &id, starred).await });
    }
}

/// Runs an SDK change and shows the message it returns in place; a failure says why.
pub fn apply<F, Fut>(chat: &Rc<Chat>, call: F)
where
    F: FnOnce(Client) -> Fut,
    Fut: Future<Output = Result<ChatMessage, SdkError>> + Send + 'static,
{
    let future = call(chat.client.clone());
    let chat = chat.clone();
    glib::spawn_future_local(async move {
        match on_runtime(future).await {
            Ok(message) => {
                reactions_sheet::follow(&chat, &message.id);
                chat.conversation.replace(message);
            }
            Err(error) => chat.toasts.add_toast(plain_toast(&super::failure_text(&error))),
        }
    });
}

/// Opens the direct chat with the message's author, the quote of the message and its room
/// above the field; sending answers there only.
fn reply_privately(chat: &Rc<Chat>, message: &ChatMessage) {
    let (chat, client, room_id, id) = (chat.clone(), chat.client.clone(), message.room_id.clone(), message.id.clone());
    glib::spawn_future_local(async move {
        match on_runtime(async move { client.open_private_reply(&room_id, &id).await }).await {
            Ok(direct) => {
                chat.refresh_rooms().await;
                chat.open_room(&direct.room_id, true);
                if let Some(quote) = &direct.draft_reply {
                    chat.composer.show_stored_reply(&direct.room_id, quote);
                }
            }
            Err(error) => chat.toasts.add_toast(plain_toast(&super::failure_text(&error))),
        }
    });
}
