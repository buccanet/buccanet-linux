//! The person's starred messages from every room, newest first; a click opens the room at the
//! message.

use std::rc::Rc;

use adw::prelude::*;
use buccanet_sdk::ChatMessage;
use gtk::glib;

use crate::i18n::tr;
use crate::session::on_runtime;
use crate::ui::chat::Chat;
use crate::ui::format;
use crate::ui::rooms::room_name;

const SHEET_WIDTH: i32 = 440;
const SHEET_HEIGHT: i32 = 560;

pub fn open(chat: &Rc<Chat>) {
    let (chat, client) = (chat.clone(), chat.client.clone());
    glib::spawn_future_local(async move {
        let mut messages = on_runtime(async move { client.starred_messages().await }).await;
        messages.reverse();
        show(&chat, messages);
    });
}

fn show(chat: &Rc<Chat>, messages: Vec<ChatMessage>) {
    let list = gtk::ListBox::builder().css_classes(["boxed-list"]).build();
    list.set_widget_name("starred");
    let view = adw::ToolbarView::new();
    view.add_top_bar(&adw::HeaderBar::new());
    let dialog =
        adw::Dialog::builder().title(tr("Starred messages")).content_width(SHEET_WIDTH).content_height(SHEET_HEIGHT).child(&view).build();
    if messages.is_empty() {
        let empty = adw::StatusPage::builder()
            .icon_name("starred-symbolic")
            .title(tr("No starred messages"))
            .description(tr("Star a message from its menu to find it here."))
            .build();
        view.set_content(Some(&empty));
    } else {
        for message in &messages {
            list.append(&row(chat, &dialog, message));
        }
        let column = gtk::Box::builder().orientation(gtk::Orientation::Vertical).css_classes(["sheet-body"]).build();
        column.append(&list);
        view.set_content(Some(&gtk::ScrolledWindow::builder().vexpand(true).child(&column).build()));
    }
    dialog.present(Some(&chat.toasts));
}

fn row(chat: &Rc<Chat>, dialog: &adw::Dialog, message: &ChatMessage) -> adw::ActionRow {
    let room = chat.rooms.borrow().iter().find(|room| room.room_id == message.room_id).map(room_name).unwrap_or_default();
    let when = format::local_of_iso(&message.at).map(|moment| format::contextual(&moment, &format::now())).unwrap_or_default();
    let excerpt: String = crate::ui::rich_text::plain(&message.text).split_whitespace().collect::<Vec<_>>().join(" ");
    let row = adw::ActionRow::builder()
        .title(format!("{} · {room}", message.author_name))
        .subtitle(excerpt)
        .subtitle_lines(2)
        .use_markup(false)
        .activatable(true)
        .build();
    row.add_suffix(&gtk::Label::builder().label(when).css_classes(["caption", "dim-label"]).build());
    let (chat, dialog, room_id, id) = (chat.clone(), dialog.clone(), message.room_id.clone(), message.id.clone());
    row.connect_activated(move |_| {
        dialog.close();
        chat.open_room_at(&room_id, &id);
    });
    row
}
