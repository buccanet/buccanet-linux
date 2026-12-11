//! Who reacted to a message, with a filter per emoji. While open the sheet follows the message:
//! a new reaction adds its row, one taken back loses its row, the filter counts follow, and the
//! chosen filter and the scroll stay where they were.

use std::cell::RefCell;
use std::rc::{Rc, Weak};

use adw::prelude::*;
use buccanet_sdk::{ChatMessage, ReactionDetail};
use gtk::glib;

use super::sheets::{column, sheet};
use crate::i18n::{tr, tr_f};
use crate::session::on_runtime;
use crate::ui::chat::Chat;
use crate::ui::{clear_box, failure_text, plain_toast};

pub struct ReactionsSheet {
    chat: Weak<Chat>,
    message: ChatMessage,
    list: gtk::ListBox,
    bar: gtk::Box,
    /// The reactions in the order of the list's rows.
    details: Rc<RefCell<Vec<ReactionDetail>>>,
    /// The emoji the list shows alone, or None for all.
    chosen: Rc<RefCell<Option<String>>>,
}

pub fn open(chat: &Rc<Chat>, message: &ChatMessage) {
    let list = gtk::ListBox::builder().css_classes(["boxed-list"]).build();
    list.set_widget_name("reactions");
    let bar = gtk::Box::builder().css_classes(["linked", "reaction-filters"]).build();
    let body = column();
    body.append(&bar);
    body.append(&list);
    let shown = Rc::new(ReactionsSheet {
        chat: Rc::downgrade(chat),
        message: message.clone(),
        list,
        bar,
        details: Rc::default(),
        chosen: Rc::default(),
    });
    let (details, chosen) = (shown.details.clone(), shown.chosen.clone());
    shown.list.set_filter_func(move |row| {
        let Some(emoji) = chosen.borrow().clone() else { return true };
        details.borrow().get(row.index() as usize).is_some_and(|detail| detail.emoji == emoji)
    });
    let dialog = sheet(&tr("Reactions"), &body);
    *chat.panels.reactions.borrow_mut() = Some(shown.clone());
    let closing = Rc::downgrade(chat);
    dialog.connect_closed(move |_| {
        if let Some(chat) = closing.upgrade() {
            chat.panels.reactions.borrow_mut().take();
        }
    });
    shown.refresh();
    dialog.present(Some(&chat.toasts));
}

/// Reads the reactions again when the open sheet is about this message.
pub fn follow(chat: &Chat, message_id: &str) {
    let open = chat.panels.reactions.borrow().clone();
    if let Some(sheet) = open.filter(|sheet| sheet.message.id == message_id) {
        sheet.refresh();
    }
}

impl ReactionsSheet {
    fn refresh(self: &Rc<Self>) {
        let Some(chat) = self.chat.upgrade() else { return };
        let (client, sheet) = (chat.client.clone(), self.clone());
        let (room, id) = (self.message.room_id.clone(), self.message.id.clone());
        glib::spawn_future_local(async move {
            match on_runtime(async move { client.reactions(&room, &id).await }).await {
                Ok(fresh) => sheet.apply(fresh),
                Err(error) => chat.toasts.add_toast(plain_toast(&failure_text(&error))),
            }
        });
    }

    /// Removes the rows of reactions taken back and appends the new ones. No borrow of the
    /// reactions outlives a change of the list, whose filter reads them.
    fn apply(self: &Rc<Self>, fresh: Vec<ReactionDetail>) {
        let gone: Vec<usize> =
            self.details.borrow().iter().enumerate().filter(|(_, kept)| !fresh.contains(kept)).map(|(index, _)| index).collect();
        for index in gone.into_iter().rev() {
            self.details.borrow_mut().remove(index);
            if let Some(row) = self.list.row_at_index(index as i32) {
                self.list.remove(&row);
            }
        }
        for detail in fresh {
            if self.details.borrow().contains(&detail) {
                continue;
            }
            let row = self.row(&detail);
            self.details.borrow_mut().push(detail);
            self.list.append(&row);
        }
        self.draw_filters();
        self.list.invalidate_filter();
    }

    /// One member's reaction; the person's own is taken back when activated.
    fn row(self: &Rc<Self>, detail: &ReactionDetail) -> adw::ActionRow {
        let name = if detail.own { tr("You") } else { detail.name.clone() };
        let row = adw::ActionRow::builder().title(name).use_markup(false).build();
        row.add_suffix(&gtk::Label::builder().label(&detail.emoji).css_classes(["title-3"]).build());
        if detail.own {
            row.set_subtitle(&tr("Click to take it back"));
            row.set_activatable(true);
            let weak = Rc::downgrade(self);
            row.connect_activated(move |_| {
                let Some(sheet) = weak.upgrade() else { return };
                let Some(chat) = sheet.chat.upgrade() else { return };
                let (room, id) = (sheet.message.room_id.clone(), sheet.message.id.clone());
                super::apply(&chat, move |client| async move { client.react(&room, &id, "").await });
            });
        }
        row
    }

    /// "All" and one toggle per emoji with its count. The chosen one stays chosen while it has
    /// reactions.
    fn draw_filters(self: &Rc<Self>) {
        clear_box(&self.bar);
        let details = self.details.borrow().clone();
        let emoji: std::collections::BTreeSet<String> = details.iter().map(|detail| detail.emoji.clone()).collect();
        if self.chosen.borrow().as_ref().is_some_and(|chosen| !emoji.contains(chosen)) {
            self.chosen.replace(None);
        }
        let all = gtk::ToggleButton::builder()
            .label(tr_f("All {count}", &[("count", &details.len().to_string())]))
            .active(self.chosen.borrow().is_none())
            .build();
        self.connect_filter(&all, None);
        self.bar.append(&all);
        for one in emoji {
            let count = details.iter().filter(|detail| detail.emoji == one).count();
            let active = self.chosen.borrow().as_deref() == Some(one.as_str());
            let toggle = gtk::ToggleButton::builder().label(format!("{one} {count}")).group(&all).active(active).build();
            self.connect_filter(&toggle, Some(one));
            self.bar.append(&toggle);
        }
    }

    fn connect_filter(&self, toggle: &gtk::ToggleButton, emoji: Option<String>) {
        let (list, chosen) = (self.list.clone(), self.chosen.clone());
        toggle.connect_toggled(move |button| {
            if button.is_active() {
                chosen.replace(emoji.clone());
                list.invalidate_filter();
            }
        });
    }
}
