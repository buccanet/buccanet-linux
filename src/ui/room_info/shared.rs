//! What a room shared, from its whole history on this device, newest first: photos and videos
//! as a grid, then links, files, voice messages and polls. A tap goes to the message in the
//! conversation; a link opens.

use std::rc::Rc;

use adw::prelude::*;
use buccanet_sdk::{AttachmentKind, ChatMessage, RoomInfo, SharedKind};
use gtk::glib;

use crate::i18n::tr;
use crate::session::on_runtime;
use crate::ui::chat::Chat;
use crate::ui::{format, links, rooms};

/// The most tiles and rows a section shows.
const SHOWN_MAX: usize = 30;
const TILE: i32 = 76;

pub fn page(chat: &Rc<Chat>, dialog: &adw::PreferencesDialog, room: &RoomInfo) -> adw::PreferencesPage {
    let page = adw::PreferencesPage::builder().title(tr("Shared")).icon_name("folder-pictures-symbolic").build();
    let sections = [
        (SharedKind::Media, tr("Photos and videos")),
        (SharedKind::Links, tr("Links")),
        (SharedKind::Files, tr("Files")),
        (SharedKind::Voice, tr("Voice messages")),
        (SharedKind::Polls, tr("Polls")),
    ];
    for (kind, title) in sections {
        let group = adw::PreferencesGroup::builder().title(title).build();
        page.add(&group);
        fill(chat, dialog, &room.room_id, kind, group);
    }
    page
}

fn fill(chat: &Rc<Chat>, dialog: &adw::PreferencesDialog, room_id: &str, kind: SharedKind, group: adw::PreferencesGroup) {
    let (chat, dialog, client, room) = (chat.clone(), dialog.clone(), chat.client.clone(), room_id.to_string());
    glib::spawn_future_local(async move {
        let found = on_runtime(async move { client.shared_in_room(&room, kind).await }).await.unwrap_or_default();
        if found.is_empty() {
            let empty = adw::ActionRow::builder().title(tr("Nothing shared yet")).build();
            empty.add_css_class("dim-label");
            group.add(&empty);
            return;
        }
        match kind {
            SharedKind::Media => group.add(&grid(&chat, &dialog, &found)),
            _ => found.iter().take(SHOWN_MAX).for_each(|message| group.add(&row(&chat, &dialog, kind, message))),
        }
    });
}

/// Goes to a message in the conversation, the details closed.
fn go_to(chat: &Rc<Chat>, dialog: &adw::PreferencesDialog, message: &ChatMessage) {
    dialog.close();
    chat.open_room_at(&message.room_id, &message.id);
}

fn grid(chat: &Rc<Chat>, dialog: &adw::PreferencesDialog, found: &[ChatMessage]) -> gtk::FlowBox {
    let tiles =
        gtk::FlowBox::builder().selection_mode(gtk::SelectionMode::None).max_children_per_line(6).css_classes(["shared-grid"]).build();
    let visual = |kind: AttachmentKind| matches!(kind, AttachmentKind::Image | AttachmentKind::Video);
    let pictures = found.iter().flat_map(|message| {
        message.attachments.iter().filter(|attachment| visual(attachment.kind)).map(move |attachment| (message, attachment))
    });
    for (message, attachment) in pictures.take(SHOWN_MAX) {
        let picture =
            gtk::Picture::builder().content_fit(gtk::ContentFit::Cover).can_shrink(true).width_request(TILE).height_request(TILE).build();
        chat.conversation.context.media.show(&chat.client, &picture, &attachment.id, false);
        let clamp = adw::Clamp::builder().maximum_size(TILE).tightening_threshold(TILE).child(&picture).build();
        let tile = gtk::Button::builder().child(&clamp).overflow(gtk::Overflow::Hidden).css_classes(["flat", "shared-tile"]).build();
        let (chat, dialog, message) = (chat.clone(), dialog.clone(), message.clone());
        tile.connect_clicked(move |_| go_to(&chat, &dialog, &message));
        tiles.append(&tile);
    }
    tiles
}

fn row(chat: &Rc<Chat>, dialog: &adw::PreferencesDialog, kind: SharedKind, message: &ChatMessage) -> adw::ActionRow {
    let when = format::local_of_iso(&message.at).map(|moment| format::contextual(&moment, &format::now())).unwrap_or_default();
    let title = match kind {
        SharedKind::Links => links::find(&message.text).into_iter().next().map_or_else(|| message.text.clone(), |link| link.href),
        SharedKind::Polls => message.poll.as_ref().map_or_else(String::new, |poll| poll.question.clone()),
        _ => rooms::described(message),
    };
    let row = adw::ActionRow::builder()
        .title(title)
        .subtitle(format!("{} · {when}", message.author_name))
        .use_markup(false)
        .activatable(true)
        .build();
    if kind == SharedKind::Links {
        let open = gtk::Button::builder()
            .icon_name("adw-external-link-symbolic")
            .tooltip_text(tr("Open"))
            .valign(gtk::Align::Center)
            .css_classes(["flat"])
            .build();
        let href = links::find(&message.text).into_iter().next().map(|link| link.href);
        let parent = chat.toasts.root().and_downcast::<gtk::Window>();
        open.connect_clicked(move |_| {
            if let Some(href) = &href {
                gtk::UriLauncher::new(href).launch(parent.as_ref(), None::<&gtk::gio::Cancellable>, |_| {});
            }
        });
        row.add_suffix(&open);
    }
    let (chat, dialog, message) = (chat.clone(), dialog.clone(), message.clone());
    row.connect_activated(move |_| go_to(&chat, &dialog, &message));
    row
}
