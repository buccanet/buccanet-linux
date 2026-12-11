//! Two sheets about one message: who reacted, with a filter per emoji, and for the person's own
//! message how far each member got with it, which follows `Delivery` events while open.

use std::rc::Rc;

use adw::prelude::*;
use buccanet_sdk::{ChatMessage, ReactionDetail, Receipt};
use gtk::glib;

use crate::i18n::{tr, tr_f};
use crate::session::on_runtime;
use crate::ui::chat::Chat;
use crate::ui::{clear, plain_toast};

const SHEET_WIDTH: i32 = 380;
const SHEET_HEIGHT: i32 = 460;

/// A sheet with a header and a scrolled column.
fn sheet(title: &str, column: &gtk::Box) -> adw::Dialog {
    let view = adw::ToolbarView::new();
    view.add_top_bar(&adw::HeaderBar::new());
    view.set_content(Some(&gtk::ScrolledWindow::builder().vexpand(true).child(column).build()));
    adw::Dialog::builder().title(title).content_width(SHEET_WIDTH).content_height(SHEET_HEIGHT).child(&view).build()
}

fn column() -> gtk::Box {
    gtk::Box::builder().orientation(gtk::Orientation::Vertical).css_classes(["dialog-column", "sheet-body"]).build()
}

pub fn reactions(chat: &Rc<Chat>, message: &ChatMessage) {
    let (chat, client, message) = (chat.clone(), chat.client.clone(), message.clone());
    glib::spawn_future_local(async move {
        let (room, id) = (message.room_id.clone(), message.id.clone());
        match on_runtime(async move { client.reactions(&room, &id).await }).await {
            Ok(details) => show_reactions(&chat, &message, details),
            Err(error) => chat.toasts.add_toast(plain_toast(&crate::ui::failure_text(&error))),
        }
    });
}

fn show_reactions(chat: &Rc<Chat>, message: &ChatMessage, details: Vec<ReactionDetail>) {
    let list = gtk::ListBox::builder().css_classes(["boxed-list"]).build();
    let body = column();
    body.append(&filters(&list, &details));
    body.append(&list);
    let dialog = sheet(&tr("Reactions"), &body);
    for detail in &details {
        list.append(&reaction_row(chat, &dialog, message, detail));
    }
    dialog.present(Some(&chat.toasts));
}

/// One member's reaction; the person's own takes it back when activated.
fn reaction_row(chat: &Rc<Chat>, dialog: &adw::Dialog, message: &ChatMessage, detail: &ReactionDetail) -> adw::ActionRow {
    let name = if detail.own { tr("You") } else { detail.name.clone() };
    let row = adw::ActionRow::builder().title(name).use_markup(false).build();
    row.add_suffix(&gtk::Label::builder().label(&detail.emoji).css_classes(["title-3"]).build());
    if detail.own {
        row.set_subtitle(&tr("Click to take it back"));
        row.set_activatable(true);
        let (chat, message, dialog, emoji) = (chat.clone(), message.clone(), dialog.clone(), detail.emoji.clone());
        row.connect_activated(move |_| {
            dialog.close();
            super::react(&chat, &message, &emoji);
        });
    }
    row
}

/// "All" and one toggle per emoji, each showing only its reactions.
fn filters(list: &gtk::ListBox, details: &[ReactionDetail]) -> gtk::Box {
    let bar = gtk::Box::builder().css_classes(["linked", "reaction-filters"]).build();
    let emoji: std::collections::BTreeSet<String> = details.iter().map(|detail| detail.emoji.clone()).collect();
    let all = gtk::ToggleButton::builder().label(tr_f("All {count}", &[("count", &details.len().to_string())])).active(true).build();
    bar.append(&all);
    let chosen: Rc<std::cell::RefCell<Option<String>>> = Rc::default();
    let shown: Vec<String> = details.iter().map(|detail| detail.emoji.clone()).collect();
    let wanted = chosen.clone();
    list.set_filter_func(move |row| wanted.borrow().as_ref().is_none_or(|emoji| shown.get(row.index() as usize) == Some(emoji)));
    let (list_all, chosen_all) = (list.clone(), chosen.clone());
    all.connect_toggled(move |button| {
        if button.is_active() {
            *chosen_all.borrow_mut() = None;
            list_all.invalidate_filter();
        }
    });
    for one in emoji {
        let count = details.iter().filter(|detail| detail.emoji == one).count();
        let toggle = gtk::ToggleButton::builder().label(format!("{one} {count}")).group(&all).build();
        let (list, chosen) = (list.clone(), chosen.clone());
        toggle.connect_toggled(move |button| {
            if button.is_active() {
                *chosen.borrow_mut() = Some(one.clone());
                list.invalidate_filter();
            }
        });
        bar.append(&toggle);
    }
    bar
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
