//! The sheets about one message share a header and a scrolled column. Here, for the person's own
//! message, how far each member got with it, which follows `Delivery` events while open.

use std::rc::Rc;

use adw::prelude::*;
use buccanet_sdk::{ChatMessage, Receipt};
use gtk::glib;

use crate::i18n::tr;
use crate::session::on_runtime;
use crate::ui::chat::Chat;
use crate::ui::clear;

const SHEET_WIDTH: i32 = 380;
const SHEET_HEIGHT: i32 = 460;

/// A sheet with a header and a scrolled column.
pub(super) fn sheet(title: &str, column: &gtk::Box) -> adw::Dialog {
    let view = adw::ToolbarView::new();
    view.add_top_bar(&adw::HeaderBar::new());
    view.set_content(Some(&gtk::ScrolledWindow::builder().vexpand(true).child(column).build()));
    adw::Dialog::builder().title(title).content_width(SHEET_WIDTH).content_height(SHEET_HEIGHT).child(&view).build()
}

pub(super) fn column() -> gtk::Box {
    gtk::Box::builder().orientation(gtk::Orientation::Vertical).css_classes(["dialog-column", "sheet-body"]).build()
}

/// Who received and read a message of the person; the sheet follows deliveries while open.
pub fn receipts(chat: &Rc<Chat>, message: &ChatMessage) {
    let list = gtk::ListBox::builder().css_classes(["boxed-list"]).selection_mode(gtk::SelectionMode::None).build();
    list.set_widget_name("receipts");
    let body = column();
    body.append(
        &gtk::Label::builder()
            .label(tr("How far each member got with your message."))
            .wrap(true)
            .xalign(0.0)
            .css_classes(["dim-label"])
            .build(),
    );
    body.append(&list);
    let dialog = sheet(&tr("Message info"), &body);
    *chat.panels.receipts.borrow_mut() = Some((message.clone(), list));
    let closing = chat.clone();
    dialog.connect_closed(move |_| *closing.panels.receipts.borrow_mut() = None);
    dialog.present(Some(&chat.toasts));
    refresh_receipts(chat);
}

/// Reads the receipts of the open info sheet again.
pub fn refresh_receipts(chat: &Rc<Chat>) {
    let Some((message, list)) = chat.panels.receipts.borrow().clone() else { return };
    let client = chat.client.clone();
    glib::spawn_future_local(async move {
        let (room, id) = (message.room_id.clone(), message.id.clone());
        let Ok(receipts) = on_runtime(async move { client.receipts(&room, &id).await }).await else { return };
        clear(&list);
        for receipt in &receipts {
            list.append(&receipt_row(receipt));
        }
        if receipts.is_empty() {
            list.append(&adw::ActionRow::builder().title(tr("Nobody else is in this room yet")).build());
        }
    });
}

fn receipt_row(receipt: &Receipt) -> adw::ActionRow {
    let (state, icon) = match (receipt.read, receipt.received) {
        (true, _) => (tr("Read"), Some("read")),
        (false, true) => (tr("Delivered"), Some("delivered")),
        (false, false) => (tr("Not received yet"), None),
    };
    let row = adw::ActionRow::builder().title(&receipt.name).subtitle(state).use_markup(false).build();
    if let Some(class) = icon {
        let tick = gtk::Image::builder().icon_name("buccanet-delivered-symbolic").css_classes(["tick", class]).build();
        row.add_suffix(&tick);
    }
    row
}
