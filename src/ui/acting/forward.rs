//! Forwarding: a sheet lists the rooms with a search field and a check per room; Send forwards
//! each message, oldest first, to every room chosen. Forwarded messages carry a small label.

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::rc::Rc;

use adw::prelude::*;
use buccanet_sdk::{ChatMessage, RoomInfo};
use gtk::glib;

use crate::i18n::{ntr_f, tr};
use crate::session::on_runtime;
use crate::ui::chat::Chat;
use crate::ui::plain_toast;
use crate::ui::rooms::room_name;

/// The sheet's width, in pixels.
const SHEET_WIDTH: i32 = 420;
const SHEET_HEIGHT: i32 = 560;

pub fn open(chat: &Rc<Chat>, messages: Vec<ChatMessage>) {
    let messages: Vec<ChatMessage> = messages.into_iter().filter(|message| message.seq > 0 && !message.deleted).collect();
    if messages.is_empty() {
        return;
    }
    let rooms = chat.rooms.borrow().clone();
    let chosen = Rc::new(RefCell::new(BTreeSet::new()));
    let send = gtk::Button::builder().label(tr("Send")).sensitive(false).css_classes(["suggested-action"]).build();
    send.set_widget_name("forward-send");
    let search = gtk::SearchEntry::builder().placeholder_text(tr("Search rooms")).build();
    let list = gtk::ListBox::builder().css_classes(["boxed-list"]).selection_mode(gtk::SelectionMode::None).build();
    for room in &rooms {
        list.append(&room_row(room, &chosen, &send));
    }
    filter_on_search(&list, &search, &rooms);
    let header = adw::HeaderBar::new();
    header.pack_end(&send);
    let column = gtk::Box::builder().orientation(gtk::Orientation::Vertical).css_classes(["dialog-column", "sheet-body"]).build();
    column.append(&search);
    column.append(&list);
    let view = adw::ToolbarView::new();
    view.add_top_bar(&header);
    view.set_content(Some(&gtk::ScrolledWindow::builder().vexpand(true).child(&column).build()));
    let dialog = adw::Dialog::builder()
        .title(ntr_f("Forward {count} message", "Forward {count} messages", messages.len() as u32, &[]))
        .content_width(SHEET_WIDTH)
        .content_height(SHEET_HEIGHT)
        .child(&view)
        .build();
    let (handler, dialog_handle) = (chat.clone(), dialog.clone());
    send.connect_clicked(move |_| {
        dialog_handle.close();
        forward(&handler, messages.clone(), chosen.borrow().iter().cloned().collect());
    });
    dialog.present(Some(&chat.toasts));
    super::selection_bar::finish(chat);
    search.grab_focus();
}

fn room_row(room: &RoomInfo, chosen: &Rc<RefCell<BTreeSet<String>>>, send: &gtk::Button) -> adw::ActionRow {
    let name = room_name(room);
    let check = gtk::CheckButton::new();
    let row = adw::ActionRow::builder().title(&name).use_markup(false).activatable_widget(&check).build();
    row.add_prefix(&adw::Avatar::builder().size(32).text(&name).show_initials(true).build());
    row.add_suffix(&check);
    let (chosen, send, room_id) = (chosen.clone(), send.clone(), room.room_id.clone());
    check.connect_toggled(move |check| {
        let mut chosen = chosen.borrow_mut();
        if check.is_active() {
            chosen.insert(room_id.clone());
        } else {
            chosen.remove(&room_id);
        }
        send.set_sensitive(!chosen.is_empty());
    });
    row
}

/// Shows only the rooms whose name holds the search text, whatever its case.
fn filter_on_search(list: &gtk::ListBox, search: &gtk::SearchEntry, rooms: &[RoomInfo]) {
    let names: Vec<String> = rooms.iter().map(|room| room_name(room).to_lowercase()).collect();
    let query = Rc::new(RefCell::new(String::new()));
    let filter_query = query.clone();
    list.set_filter_func(move |row| {
        let wanted = filter_query.borrow();
        wanted.is_empty() || names.get(row.index() as usize).is_some_and(|name| name.contains(wanted.as_str()))
    });
    let list = list.clone();
    search.connect_search_changed(move |search| {
        *query.borrow_mut() = search.text().to_lowercase();
        list.invalidate_filter();
    });
}

fn forward(chat: &Rc<Chat>, messages: Vec<ChatMessage>, to_rooms: Vec<String>) {
    let (chat, client) = (chat.clone(), chat.client.clone());
    glib::spawn_future_local(async move {
        let count = messages.len() as u32;
        let done = on_runtime(async move {
            let mut queued = Vec::new();
            for message in &messages {
                queued.extend(client.forward_message(&message.room_id, &message.id, &to_rooms).await?);
            }
            Ok::<_, buccanet_sdk::SdkError>(queued)
        })
        .await;
        let said = match done {
            Ok(queued) => {
                // Those sent to the open room show there at once.
                queued.into_iter().for_each(|message| chat.conversation.add(message));
                ntr_f("{count} message forwarded", "{count} messages forwarded", count, &[])
            }
            Err(error) => crate::ui::failure_text(&error),
        };
        chat.toasts.add_toast(plain_toast(&said));
        chat.refresh_rooms().await;
    });
}
