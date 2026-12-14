//! Searching the open room: a bar under the header steps through the hits with previous and
//! next and says "3 of 12"; a calendar goes to the first message of a day.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use adw::prelude::*;
use gtk::glib;

use crate::i18n::{tr, tr_f};
use crate::session::on_runtime;
use crate::ui::chat::Chat;

pub struct RoomSearch {
    pub bar: gtk::SearchBar,
    pub toggle: gtk::ToggleButton,
    entry: gtk::SearchEntry,
    count: gtk::Label,
    older: gtk::Button,
    newer: gtk::Button,
    calendar: gtk::Calendar,
    date: gtk::MenuButton,
    /// The hits' message ids, oldest first, and the one shown.
    hits: RefCell<Vec<String>>,
    at: Cell<usize>,
    asked: Cell<u32>,
}

fn icon_button(icon: &str, said: &str, name: &str) -> gtk::Button {
    let button = gtk::Button::builder().icon_name(icon).tooltip_text(said).sensitive(false).build();
    button.update_property(&[gtk::accessible::Property::Label(said)]);
    button.set_widget_name(name);
    button
}

impl RoomSearch {
    /// Names what the search looks through, this room or this chat; `tip` adds its keys.
    pub fn set_scope(&self, said: &str, tip: &str) {
        self.toggle.set_tooltip_text(Some(tip));
        self.entry.set_placeholder_text(Some(said));
        self.entry.update_property(&[gtk::accessible::Property::Label(said)]);
    }

    pub fn new() -> Rc<Self> {
        let entry = gtk::SearchEntry::builder().placeholder_text(tr("Search this room")).hexpand(true).build();
        entry.set_widget_name("room-search");
        entry.update_property(&[gtk::accessible::Property::Label(&tr("Search this room"))]);
        let count = gtk::Label::builder().css_classes(["caption", "numeric", "dim-label"]).build();
        let older = icon_button("go-up-symbolic", &tr("Older match"), "search-older");
        let newer = icon_button("go-down-symbolic", &tr("Newer match"), "search-newer");
        let calendar = gtk::Calendar::new();
        let date = gtk::MenuButton::builder()
            .icon_name("x-office-calendar-symbolic")
            .tooltip_text(tr("Go to a date"))
            .popover(&gtk::Popover::builder().child(&calendar).build())
            .build();
        date.set_widget_name("search-date");
        let line = gtk::Box::builder().css_classes(["room-search"]).build();
        line.append(&entry);
        line.append(&count);
        let steps = gtk::Box::builder().css_classes(["linked"]).build();
        steps.append(&older);
        steps.append(&newer);
        line.append(&steps);
        line.append(&date);
        let bar = gtk::SearchBar::builder().child(&line).show_close_button(true).build();
        bar.connect_entry(&entry);
        let toggle = gtk::ToggleButton::builder().icon_name("system-search-symbolic").tooltip_text(tr("Search this room")).build();
        toggle.set_widget_name("room-search-toggle");
        toggle.bind_property("active", &bar, "search-mode-enabled").bidirectional().build();
        Rc::new(Self {
            bar,
            toggle,
            entry,
            count,
            older,
            newer,
            calendar,
            date,
            hits: RefCell::default(),
            at: Cell::new(0),
            asked: Cell::new(0),
        })
    }

    pub fn connect(self: &Rc<Self>, chat: &Rc<Chat>) {
        let (search, weak) = (Rc::downgrade(self), Rc::downgrade(chat));
        self.entry.connect_search_changed(move |entry| {
            if let (Some(search), Some(chat)) = (search.upgrade(), weak.upgrade()) {
                search.run(&chat, entry.text().trim().to_string());
            }
        });
        for (button, step) in [(&self.older, -1), (&self.newer, 1)] {
            let (search, weak) = (Rc::downgrade(self), Rc::downgrade(chat));
            button.connect_clicked(move |_| {
                if let (Some(search), Some(chat)) = (search.upgrade(), weak.upgrade()) {
                    search.step(&chat, step);
                }
            });
        }
        // Enter goes back in time, to the next older match.
        let (search, weak) = (Rc::downgrade(self), Rc::downgrade(chat));
        self.entry.connect_activate(move |_| {
            if let (Some(search), Some(chat)) = (search.upgrade(), weak.upgrade()) {
                search.step(&chat, -1);
            }
        });
        let (search, weak) = (Rc::downgrade(self), Rc::downgrade(chat));
        self.calendar.connect_day_selected(move |calendar| {
            if let (Some(search), Some(chat)) = (search.upgrade(), weak.upgrade()) {
                search.date.popdown();
                go_to_day(&chat, &calendar.date());
            }
        });
    }

    /// Another room opened: the bar closes and forgets its hits.
    pub fn reset(&self) {
        self.bar.set_search_mode(false);
        self.entry.set_text("");
        self.hits.borrow_mut().clear();
        self.show_count();
    }

    fn run(self: &Rc<Self>, chat: &Rc<Chat>, query: String) {
        let asked = self.asked.get() + 1;
        self.asked.set(asked);
        let Some(room_id) = chat.conversation.room().filter(|_| !query.is_empty()) else {
            self.hits.borrow_mut().clear();
            self.show_count();
            return;
        };
        let (search, chat, client) = (self.clone(), chat.clone(), chat.client.clone());
        glib::spawn_future_local(async move {
            let hits = on_runtime(async move { client.search_room(&room_id, &query).await }).await.unwrap_or_default();
            if search.asked.get() != asked {
                return;
            }
            *search.hits.borrow_mut() = hits.into_iter().map(|hit| hit.message.id).collect();
            // The newest match first, then back in time.
            search.at.set(search.hits.borrow().len().saturating_sub(1));
            search.show_count();
            search.show(&chat);
        });
    }

    fn step(&self, chat: &Rc<Chat>, step: isize) {
        let count = self.hits.borrow().len();
        let next = self.at.get() as isize + step;
        if count == 0 || next < 0 || next >= count as isize {
            return;
        }
        self.at.set(next as usize);
        self.show_count();
        self.show(chat);
    }

    fn show(&self, chat: &Rc<Chat>) {
        let id = self.hits.borrow().get(self.at.get()).cloned();
        if let Some(id) = id {
            chat.conversation.jump_to(&id);
        }
    }

    fn show_count(&self) {
        let count = self.hits.borrow().len();
        let at = self.at.get();
        let text = match (count, self.entry.text().is_empty()) {
            (_, true) => String::new(),
            (0, false) => tr("No match"),
            _ => tr_f("{at} of {count}", &[("at", &(count - at).to_string()), ("count", &count.to_string())]),
        };
        self.count.set_label(&text);
        self.older.set_sensitive(count > 0 && at > 0);
        self.newer.set_sensitive(count > 0 && at + 1 < count);
    }
}

/// Goes to the first message on or after the start of a day, in local time.
fn go_to_day(chat: &Rc<Chat>, day: &glib::DateTime) {
    let Some(room_id) = chat.conversation.room() else { return };
    let Ok(start) = glib::DateTime::from_local(day.year(), day.month(), day.day_of_month(), 0, 0, 0.0) else { return };
    let at_ms = u64::try_from(start.to_unix()).unwrap_or(0) * 1000;
    let (chat, client) = (chat.clone(), chat.client.clone());
    glib::spawn_future_local(async move {
        let near = on_runtime(async move { client.message_near(&room_id, at_ms).await }).await;
        match near {
            Ok(Some(id)) => chat.conversation.jump_to(&id),
            _ => chat.toasts.add_toast(crate::ui::plain_toast(&tr("No message on or after that day"))),
        }
    });
}
