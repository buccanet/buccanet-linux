//! The room list, pinned rooms first and then the most recent, as `rooms()` orders it, through
//! the chosen filter. Rows change in place by room id, so the selection and the scroll position
//! stay while messages come in. Archived rooms sit behind an entry at the top of the list.

pub mod filters;
pub mod menu;
mod row;

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use buccanet_sdk::{Client, RoomInfo};
use gtk::prelude::*;
use gtk::{gdk, glib};

use super::list_model::{ListMirror, value_of};
use crate::i18n::{ntr_f, tr};
use crate::session::on_runtime;
use filters::Filter;
use row::RoomRow;
pub use row::{described, glimpse_of, room_name};

/// What a right click on a room opens: its menu, on the row.
type RoomMenu = Rc<dyn Fn(&gtk::Widget, RoomInfo)>;
/// Opens a room by id; held by the rows so a click on the selected one opens it again.
type Reopen = Rc<RefCell<Option<Rc<dyn Fn(String)>>>>;

pub struct RoomList {
    pub widget: gtk::ListView,
    /// "Archived" with its count, above the rooms; the way back while archived rooms show.
    pub archived_entry: gtk::Button,
    pub archived_header: gtk::Box,
    archived_back: gtk::Button,
    filter: RefCell<Filter>,
    menu: Rc<RefCell<Option<RoomMenu>>>,
    client: Client,
    rows: ListMirror<RoomRow>,
    selection: gtk::SingleSelection,
    /// Set while the app moves the selection itself, so it opens nothing.
    quiet: Cell<bool>,
    /// Photos by key: none while loading or when the device holds none.
    photos: RefCell<HashMap<String, Option<gdk::Texture>>>,
    rooms: RefCell<Vec<RoomInfo>>,
    /// Opens the room of a row clicked while already selected, which changes no selection.
    reopen: Reopen,
}

impl RoomList {
    pub fn new(client: Client) -> Rc<Self> {
        let rows = ListMirror::new();
        let selection = gtk::SingleSelection::builder().model(rows.model()).autoselect(false).can_unselect(true).build();
        let menu: Rc<RefCell<Option<RoomMenu>>> = Rc::default();
        let reopen: Reopen = Rc::default();
        let widget =
            gtk::ListView::builder().model(&selection).factory(&factory(&menu, &reopen)).css_classes(["navigation-sidebar"]).build();
        widget.set_widget_name("rooms");
        let photos = RefCell::new(HashMap::new());
        let (archived_entry, archived_header, archived_back) = archived_widgets();
        let list = Rc::new(Self {
            widget,
            archived_entry,
            archived_header,
            archived_back,
            filter: RefCell::new(Filter::All),
            menu,
            client,
            rows,
            selection,
            quiet: Cell::new(false),
            photos,
            rooms: RefCell::new(Vec::new()),
            reopen,
        });
        list.menu_on_keys();
        list
    }

    /// Calls `menu` with a room the person right clicks, or opens the menu of with the keyboard.
    pub fn connect_menu(&self, menu: impl Fn(&gtk::Widget, RoomInfo) + 'static) {
        *self.menu.borrow_mut() = Some(Rc::new(menu));
    }

    /// Shift+F10 and the Menu key open the menu of the highlighted room.
    fn menu_on_keys(self: &Rc<Self>) {
        let keys = gtk::EventControllerKey::new();
        let weak = Rc::downgrade(self);
        keys.connect_key_pressed(move |_, key, _, modifiers| {
            let wanted = key == gdk::Key::Menu || (key == gdk::Key::F10 && modifiers.contains(gdk::ModifierType::SHIFT_MASK));
            let Some(list) = weak.upgrade().filter(|_| wanted) else { return glib::Propagation::Proceed };
            let room = list.selection.selected_item().and_then(|item| value_of::<RoomRow>(&item)).map(|row| row.room);
            let menu = list.menu.borrow().clone();
            if let (Some(room), Some(menu)) = (room, menu) {
                menu(list.widget.upcast_ref(), room);
            }
            glib::Propagation::Stop
        });
        self.widget.add_controller(keys);
    }

    /// The archived entry opens the archived rooms, and its header goes back.
    pub fn connect_archived(&self, show: impl Fn(bool) + 'static) {
        let show = Rc::new(show);
        let open = show.clone();
        self.archived_entry.connect_clicked(move |_| open(true));
        self.archived_back.connect_clicked(move |_| show(false));
    }

    /// Shows the rooms that pass `filter`.
    pub fn set_filter(&self, filter: Filter) {
        let selected = self.selection.selected_item().and_then(|item| value_of::<RoomRow>(&item)).map(|row| row.room.room_id);
        *self.filter.borrow_mut() = filter;
        self.redraw(selected.as_deref());
    }

    /// Calls `open` with the room the person picks.
    pub fn connect_open(self: &Rc<Self>, open: impl Fn(String) + 'static) {
        let open: Rc<dyn Fn(String)> = Rc::new(open);
        *self.reopen.borrow_mut() = Some(open.clone());
        let weak = Rc::downgrade(self);
        self.selection.connect_selection_changed(move |selection, _, _| {
            let Some(list) = weak.upgrade() else { return };
            if list.quiet.get() {
                return;
            }
            let picked = selection.selected_item().and_then(|item| value_of::<RoomRow>(&item));
            if let Some(row) = picked {
                open(row.room.room_id);
            }
        });
    }

    /// Shows `rooms` in their order, with `selected` highlighted.
    pub fn set(self: &Rc<Self>, rooms: Vec<RoomInfo>, selected: Option<&str>) {
        for (key, source) in rooms.iter().filter_map(photo_of) {
            self.want_photo(key, source);
        }
        *self.rooms.borrow_mut() = rooms;
        self.redraw(selected);
    }

    fn redraw(&self, selected: Option<&str>) {
        let photos = self.photos.borrow();
        let filter = self.filter.borrow().clone();
        let own_device = self.client.device_id();
        let rows = self
            .rooms
            .borrow()
            .iter()
            .filter(|room| filters::shows(&filter, room))
            .map(|room| RoomRow {
                room: room.clone(),
                photo: photo_of(room).and_then(|(key, _)| photos.get(&key).cloned().flatten()),
                voice_draft: crate::ui::media::voice::drafts::length_ms(&room.room_id),
                own_device: own_device.clone(),
            })
            .collect();
        drop(photos);
        self.show_archived(&filter);
        self.quiet.set(true);
        self.rows.apply(rows);
        self.select(selected);
        self.quiet.set(false);
    }

    /// Highlights a room without opening it again.
    pub fn select(&self, room_id: Option<&str>) {
        let position = room_id.and_then(|id| self.rows.items().iter().position(|row| row.room.room_id == id));
        let quiet = self.quiet.replace(true);
        self.selection.set_selected(position.map_or(gtk::INVALID_LIST_POSITION, |position| position as u32));
        self.quiet.set(quiet);
    }

    /// The room `step` rows from `of` in the list as shown, or the first one when none is open.
    pub fn neighbour(&self, of: Option<&str>, step: i32) -> Option<String> {
        let rows = self.rows.items();
        let at = match of.and_then(|id| rows.iter().position(|row| row.room.room_id == id)) {
            Some(at) => at.checked_add_signed(step as isize)?,
            None => 0,
        };
        rows.get(at).map(|row| row.room.room_id.clone())
    }

    /// Binds every row again, as times read "Yesterday" after midnight.
    pub fn refresh_times(&self, selected: Option<&str>) {
        self.quiet.set(true);
        self.rows.refresh_all();
        self.select(selected);
        self.quiet.set(false);
    }

    /// Loads a photo once; the rows that show it are drawn again when it arrives.
    fn want_photo(self: &Rc<Self>, key: String, source: PhotoSource) {
        if self.photos.borrow().contains_key(&key) {
            return;
        }
        self.photos.borrow_mut().insert(key.clone(), None);
        let (list, client) = (self.clone(), self.client.clone());
        glib::spawn_future_local(async move {
            let bytes = on_runtime(async move {
                match source {
                    PhotoSource::Member(id) => client.photo(&id).await,
                    PhotoSource::Room(room_id) => client.room_photo(&room_id).await.ok().flatten(),
                }
            })
            .await;
            let Some(bytes) = bytes else { return };
            let Ok(texture) = gdk::Texture::from_bytes(&glib::Bytes::from_owned(bytes)) else { return };
            list.photos.borrow_mut().insert(key, Some(texture));
            let selected = list.selection.selected_item().and_then(|item| value_of::<RoomRow>(&item)).map(|row| row.room.room_id);
            list.redraw(selected.as_deref());
        });
    }
}

/// The entry above the rooms with the archived count, and the header of the archived view.
fn archived_widgets() -> (gtk::Button, gtk::Box, gtk::Button) {
    let count = gtk::Label::builder().hexpand(true).xalign(0.0).build();
    let content = gtk::Box::builder().css_classes(["archived-entry-content"]).build();
    content.append(&gtk::Image::from_icon_name("folder-symbolic"));
    content.append(&count);
    let entry = gtk::Button::builder().child(&content).css_classes(["flat", "archived-entry"]).visible(false).build();
    entry.set_widget_name("archived-entry");
    let back = gtk::Button::builder().icon_name("go-previous-symbolic").tooltip_text(tr("Back to the rooms")).css_classes(["flat"]).build();
    back.set_widget_name("archived-back");
    let header = gtk::Box::builder().css_classes(["archived-header"]).visible(false).build();
    header.append(&back);
    header.append(&gtk::Label::builder().label(tr("Archived")).css_classes(["heading"]).build());
    (entry, header, back)
}

impl RoomList {
    /// The entry counts the archived rooms outside the archived view; the header shows inside it.
    fn show_archived(&self, filter: &Filter) {
        let archived = self.rooms.borrow().iter().filter(|room| room.archived).count() as u32;
        let inside = *filter == Filter::Archived;
        self.archived_header.set_visible(inside);
        self.archived_entry.set_visible(!inside && archived > 0);
        let label = self.archived_entry.child().and_then(|content| content.last_child()).and_downcast::<gtk::Label>();
        if let Some(label) = label {
            label.set_label(&ntr_f("Archived · {count} room", "Archived · {count} rooms", archived, &[]));
        }
    }
}

/// Where a room's picture comes from.
enum PhotoSource {
    /// A member's photo, by id.
    Member(String),
    /// The room's own photo, by room id.
    Room(String),
}

/// The other person's photo in a direct chat, the room's photo in a group, keyed by its id so
/// a new photo loads again.
fn photo_of(room: &RoomInfo) -> Option<(String, PhotoSource)> {
    if let Some(peer) = &room.peer {
        let id = room.members.iter().find(|member| member.person_id.as_ref() == Some(peer)).and_then(|member| member.photo.clone())?;
        return Some((id.clone(), PhotoSource::Member(id)));
    }
    let id = room.photo.clone()?;
    Some((format!("room/{id}"), PhotoSource::Room(room.room_id.clone())))
}

fn factory(menu: &Rc<RefCell<Option<RoomMenu>>>, reopen: &Reopen) -> gtk::SignalListItemFactory {
    let factory = gtk::SignalListItemFactory::new();
    let (menu, reopen) = (menu.clone(), reopen.clone());
    factory.connect_setup(move |_, item| {
        let Some(item) = item.downcast_ref::<gtk::ListItem>() else { return };
        let slot = gtk::Box::builder().css_classes(["room-row"]).build();
        slot.add_controller(menu_on_right_click(item, &menu));
        slot.add_controller(open_again_on_click(item, &reopen));
        item.set_child(Some(&slot));
    });
    factory.connect_bind(|_, item| {
        let Some(item) = item.downcast_ref::<gtk::ListItem>() else { return };
        let (Some(slot), Some(row)) =
            (item.child().and_downcast::<gtk::Box>(), item.item().and_then(|object| value_of::<RoomRow>(&object)))
        else {
            return;
        };
        row::fill(&slot, &row);
        item.set_accessible_label(&row::spoken(&row));
    });
    factory
}

/// A click on the row already selected opens its room again, as on a narrow window where the
/// list shows alone: the selection does not change, so it says nothing.
fn open_again_on_click(item: &gtk::ListItem, reopen: &Reopen) -> gtk::GestureClick {
    let click = gtk::GestureClick::builder().button(gdk::BUTTON_PRIMARY).build();
    let was_selected = Rc::new(Cell::new(false));
    let (item_pressed, selected) = (item.downgrade(), was_selected.clone());
    click.connect_pressed(move |_, _, _, _| selected.set(item_pressed.upgrade().is_some_and(|item| item.is_selected())));
    let (item, reopen) = (item.downgrade(), reopen.clone());
    click.connect_released(move |_, _, _, _| {
        let Some(item) = item.upgrade().filter(|_| was_selected.get()) else { return };
        let room = item.item().and_then(|object| value_of::<RoomRow>(&object)).map(|row| row.room.room_id);
        let open = reopen.borrow().clone();
        if let (Some(room), Some(open)) = (room, open) {
            open(room);
        }
    });
    click
}

/// A right click on a row opens the menu of the room it shows now.
fn menu_on_right_click(item: &gtk::ListItem, menu: &Rc<RefCell<Option<RoomMenu>>>) -> gtk::GestureClick {
    let click = gtk::GestureClick::builder().button(gdk::BUTTON_SECONDARY).build();
    let (item, menu) = (item.downgrade(), menu.clone());
    click.connect_pressed(move |gesture, _, _, _| {
        let Some(item) = item.upgrade() else { return };
        let room = item.item().and_then(|object| value_of::<RoomRow>(&object)).map(|row| row.room);
        let open = menu.borrow().clone();
        if let (Some(room), Some(open), Some(anchor)) = (room, open, gesture.widget()) {
            gesture.set_state(gtk::EventSequenceState::Claimed);
            open(&anchor, room);
        }
    });
    click
}
