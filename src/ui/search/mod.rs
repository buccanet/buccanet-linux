//! One field above the room list searches rooms, contacts and messages as the person types,
//! with the matching words in bold, and chips keep only photos and videos, links, files, voice
//! messages or polls without clearing the query; with no query a chip lists everything of its
//! kind. A click in the field shows the chips. A message hit opens its room at the message.
//! `in_room` steps through the hits of the open room.

mod highlight;
pub mod in_room;

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use adw::prelude::*;
use buccanet_sdk::{SearchHit, SearchResults, SharedKind};
use gtk::glib;

use super::chat::Chat;
use super::rooms::room_name;
use super::{clear, contacts, format};
use crate::i18n::tr;
use crate::session::on_runtime;

/// What a result row opens.
#[derive(Clone)]
enum Target {
    Room(String),
    Person(String),
    Message { room_id: String, message_id: String },
}

pub struct Search {
    pub entry: gtk::SearchEntry,
    /// The kind chips over the results.
    pub results: gtk::Box,
    list: gtk::ListBox,
    kind: Cell<Option<SharedKind>>,
    /// The All chip, which Escape chooses again.
    all: RefCell<Option<gtk::ToggleButton>>,
    targets: RefCell<Vec<Option<Target>>>,
    /// Each query is numbered, so a slow answer never replaces a newer one.
    asked: Cell<u32>,
}

impl Search {
    pub fn new() -> Rc<Self> {
        let entry = gtk::SearchEntry::builder().placeholder_text(tr("Search")).css_classes(["sidebar-search"]).build();
        entry.set_widget_name("search");
        entry.update_property(&[gtk::accessible::Property::Label(&tr("Search rooms and messages"))]);
        entry.set_tooltip_text(Some(&crate::ui::keys::with_keys(&tr("Search rooms and messages"), "<Control>k")));
        let list = gtk::ListBox::builder().css_classes(["navigation-sidebar", "search-results"]).build();
        list.set_widget_name("search-results");
        let scroller = gtk::ScrolledWindow::builder().vexpand(true).hscrollbar_policy(gtk::PolicyType::Never).child(&list).build();
        let results = gtk::Box::builder().orientation(gtk::Orientation::Vertical).build();
        results.append(&scroller);
        Rc::new(Self {
            entry,
            results,
            list,
            kind: Cell::new(None),
            all: RefCell::default(),
            targets: RefCell::new(Vec::new()),
            asked: Cell::new(0),
        })
    }

    /// All, then one chip per kind of content; choosing one runs the same query again.
    fn kind_chips(self: &Rc<Self>, chat: &Rc<Chat>) -> gtk::ScrolledWindow {
        let row = gtk::Box::builder().css_classes(["filter-chips", "search-kinds"]).build();
        let kinds = [
            (None, tr("All")),
            (Some(SharedKind::Media), tr("Photos and videos")),
            (Some(SharedKind::Links), tr("Links")),
            (Some(SharedKind::Files), tr("Files")),
            (Some(SharedKind::Voice), tr("Voice")),
            (Some(SharedKind::Polls), tr("Polls")),
        ];
        let mut group: Option<gtk::ToggleButton> = None;
        for (kind, label) in kinds {
            let chip = gtk::ToggleButton::builder().label(label).active(kind.is_none()).css_classes(["chip"]).build();
            chip.set_group(group.as_ref());
            let (search, weak_chat) = (Rc::downgrade(self), Rc::downgrade(chat));
            chip.connect_toggled(move |chip| {
                let (true, Some(search), Some(chat)) = (chip.is_active(), search.upgrade(), weak_chat.upgrade()) else { return };
                search.kind.set(kind);
                search.run(&chat, search.entry.text().trim().to_string());
            });
            row.append(&chip);
            if kind.is_none() {
                *self.all.borrow_mut() = Some(chip.clone());
            }
            group.get_or_insert(chip);
        }
        gtk::ScrolledWindow::builder()
            .vscrollbar_policy(gtk::PolicyType::Never)
            .hscrollbar_policy(gtk::PolicyType::External)
            .child(&row)
            .build()
    }

    pub fn connect(self: &Rc<Self>, chat: &Rc<Chat>) {
        self.results.prepend(&self.kind_chips(chat));
        let (search, weak_chat) = (Rc::downgrade(self), Rc::downgrade(chat));
        self.entry.connect_search_changed(move |entry| {
            if let (Some(search), Some(chat)) = (search.upgrade(), weak_chat.upgrade()) {
                search.run(&chat, entry.text().trim().to_string());
            }
        });
        let (search, weak_chat) = (Rc::downgrade(self), Rc::downgrade(chat));
        self.entry.connect_stop_search(move |entry| {
            if let Some(all) = search.upgrade().and_then(|search| search.all.borrow().clone()) {
                all.set_active(true);
            }
            entry.set_text("");
            if let Some(chat) = weak_chat.upgrade() {
                chat.show_search(false);
            }
        });
        self.show_chips_on_click(chat);
        let (search, weak_chat) = (Rc::downgrade(self), Rc::downgrade(chat));
        self.list.connect_row_activated(move |_, row| {
            let (Some(search), Some(chat)) = (search.upgrade(), weak_chat.upgrade()) else { return };
            let target = search.targets.borrow().get(row.index() as usize).cloned().flatten();
            if let Some(target) = target {
                open(&chat, target);
            }
        });
    }

    /// A click in the field shows the chips, so a kind can be chosen before any query.
    fn show_chips_on_click(self: &Rc<Self>, chat: &Rc<Chat>) {
        let click = gtk::GestureClick::new();
        // The entry's text takes presses for itself: the field hears them first.
        click.set_propagation_phase(gtk::PropagationPhase::Capture);
        let (search, weak_chat) = (Rc::downgrade(self), Rc::downgrade(chat));
        click.connect_pressed(move |_, _, _, _| {
            let (Some(search), Some(chat)) = (search.upgrade(), weak_chat.upgrade()) else { return };
            chat.show_search(true);
            search.run(&chat, search.entry.text().trim().to_string());
        });
        self.entry.add_controller(click);
    }

    fn run(self: &Rc<Self>, chat: &Rc<Chat>, query: String) {
        let kind = self.kind.get();
        if !query.is_empty() || kind.is_some() {
            chat.show_search(true);
        } else if chat.searching() {
            clear(&self.list);
            let mut targets = Vec::new();
            self.section(&tr("Type to search, or choose a kind"), &mut targets);
            *self.targets.borrow_mut() = targets;
            return;
        } else {
            return;
        }
        let asked = self.asked.get() + 1;
        self.asked.set(asked);
        let (search, chat, client) = (self.clone(), chat.clone(), chat.client.clone());
        glib::spawn_future_local(async move {
            let results = on_runtime(async move {
                match kind {
                    Some(kind) => SearchResults { messages: client.search_kind(&query, kind).await, ..SearchResults::default() },
                    None => client.search(&query).await,
                }
            })
            .await;
            if search.asked.get() == asked {
                search.show(&chat, results);
            }
        });
    }

    fn show(&self, chat: &Chat, results: SearchResults) {
        clear(&self.list);
        let mut targets = Vec::new();
        let rooms: Vec<_> = results.rooms.iter().filter(|room| !room.devices).collect();
        if !rooms.is_empty() {
            self.section(&tr("Rooms"), &mut targets);
            for room in rooms {
                self.add(&line(&room_name(room), None), Target::Room(room.room_id.clone()), &mut targets);
            }
        }
        if !results.contacts.is_empty() {
            self.section(&tr("Contacts"), &mut targets);
            for contact in &results.contacts {
                self.add(&line(&contact.name, None), Target::Person(contact.person_id.clone()), &mut targets);
            }
        }
        if !results.messages.is_empty() {
            self.section(&tr("Messages"), &mut targets);
            for hit in &results.messages {
                self.add(&message_line(chat, hit), message_target(hit), &mut targets);
            }
        }
        if targets.is_empty() {
            self.section(&tr("Nothing found"), &mut targets);
        }
        *self.targets.borrow_mut() = targets;
    }

    fn section(&self, title: &str, targets: &mut Vec<Option<Target>>) {
        let label = gtk::Label::builder().label(title).xalign(0.0).css_classes(["caption-heading", "dim-label", "search-section"]).build();
        self.list.append(&gtk::ListBoxRow::builder().child(&label).activatable(false).selectable(false).build());
        targets.push(None);
    }

    fn add(&self, child: &gtk::Widget, target: Target, targets: &mut Vec<Option<Target>>) {
        self.list.append(child);
        targets.push(Some(target));
    }
}

fn message_target(hit: &SearchHit) -> Target {
    Target::Message { room_id: hit.message.room_id.clone(), message_id: hit.message.id.clone() }
}

/// A title and, under it, a line that may carry bold matches.
fn line(title: &str, markup: Option<&str>) -> gtk::Widget {
    let column = gtk::Box::builder().orientation(gtk::Orientation::Vertical).css_classes(["search-hit"]).build();
    column
        .append(&gtk::Label::builder().label(title).xalign(0.0).ellipsize(gtk::pango::EllipsizeMode::End).css_classes(["heading"]).build());
    if let Some(markup) = markup {
        let text = gtk::Label::builder()
            .xalign(0.0)
            .ellipsize(gtk::pango::EllipsizeMode::End)
            .single_line_mode(true)
            .css_classes(["dim-label"])
            .build();
        text.set_markup(markup);
        column.append(&text);
    }
    column.upcast()
}

/// A message hit: its room and author, and its text with the matches, or "Locked" for a room
/// that opens with the passcode.
fn message_line(chat: &Chat, hit: &SearchHit) -> gtk::Widget {
    let room = chat.rooms.borrow().iter().find(|room| room.room_id == hit.message.room_id).cloned();
    let room_title = room.as_ref().map(room_name).unwrap_or_default();
    let locked = room.as_ref().is_some_and(|room| room.locked);
    let when = format::local_of_iso(&hit.message.at).map(|moment| format::contextual(&moment, &format::now())).unwrap_or_default();
    let title = format!("{} · {} · {when}", room_title, hit.message.author_name);
    let text = if locked { glib::markup_escape_text(&tr("Locked")).to_string() } else { highlight::markup(&hit.message.text, &hit.ranges) };
    line(&title, Some(&text))
}

fn open(chat: &Rc<Chat>, target: Target) {
    match target {
        Target::Room(room_id) => chat.open_room(&room_id, true),
        Target::Person(person) => contacts::open_direct(chat, person),
        Target::Message { room_id, message_id } => chat.open_room_at(&room_id, &message_id),
    }
}
