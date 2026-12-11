//! The room list, most recent first as `rooms()` orders it. Rows change in place by room id,
//! so the selection and the scroll position stay while messages come in.

mod row;

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use buccanet_sdk::{Client, RoomInfo};
use gtk::prelude::*;
use gtk::{gdk, glib};

use super::list_model::{ListMirror, value_of};
use crate::session::on_runtime;
use row::RoomRow;
pub use row::room_name;

pub struct RoomList {
    pub widget: gtk::ListView,
    client: Client,
    rows: ListMirror<RoomRow>,
    selection: gtk::SingleSelection,
    /// Set while the app moves the selection itself, so it opens nothing.
    quiet: Cell<bool>,
    /// Photos by id: none while loading or when the device holds none.
    photos: RefCell<HashMap<String, Option<gdk::Texture>>>,
    rooms: RefCell<Vec<RoomInfo>>,
}

impl RoomList {
    pub fn new(client: Client) -> Rc<Self> {
        let rows = ListMirror::new();
        let selection = gtk::SingleSelection::builder().model(rows.model()).autoselect(false).can_unselect(true).build();
        let widget = gtk::ListView::builder().model(&selection).factory(&factory()).css_classes(["navigation-sidebar"]).build();
        let photos = RefCell::new(HashMap::new());
        Rc::new(Self { widget, client, rows, selection, quiet: Cell::new(false), photos, rooms: RefCell::new(Vec::new()) })
    }

    /// Calls `open` with the room the person picks.
    pub fn connect_open(self: &Rc<Self>, open: impl Fn(String) + 'static) {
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
        for photo in rooms.iter().filter_map(direct_photo) {
            self.want_photo(photo);
        }
        *self.rooms.borrow_mut() = rooms;
        self.redraw(selected);
    }

    fn redraw(&self, selected: Option<&str>) {
        let photos = self.photos.borrow();
        let rows = self
            .rooms
            .borrow()
            .iter()
            .map(|room| RoomRow { room: room.clone(), photo: direct_photo(room).and_then(|id| photos.get(&id).cloned().flatten()) })
            .collect();
        drop(photos);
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

    /// Binds every row again, as times read "Yesterday" after midnight.
    pub fn refresh_times(&self, selected: Option<&str>) {
        self.quiet.set(true);
        self.rows.refresh_all();
        self.select(selected);
        self.quiet.set(false);
    }

    /// Loads a photo once; the rows that show it are drawn again when it arrives.
    fn want_photo(self: &Rc<Self>, id: String) {
        if self.photos.borrow().contains_key(&id) {
            return;
        }
        self.photos.borrow_mut().insert(id.clone(), None);
        let (list, client) = (self.clone(), self.client.clone());
        glib::spawn_future_local(async move {
            let photo_id = id.clone();
            let Some(bytes) = on_runtime(async move { client.photo(&photo_id).await }).await else { return };
            let Ok(texture) = gdk::Texture::from_bytes(&glib::Bytes::from_owned(bytes)) else { return };
            list.photos.borrow_mut().insert(id, Some(texture));
            let selected = list.selection.selected_item().and_then(|item| value_of::<RoomRow>(&item)).map(|row| row.room.room_id);
            list.redraw(selected.as_deref());
        });
    }
}

/// The photo of the other person in a direct chat.
fn direct_photo(room: &RoomInfo) -> Option<String> {
    let peer = room.peer.as_ref()?;
    room.members.iter().find(|member| member.person_id.as_ref() == Some(peer)).and_then(|member| member.photo.clone())
}

fn factory() -> gtk::SignalListItemFactory {
    let factory = gtk::SignalListItemFactory::new();
    factory.connect_setup(|_, item| {
        let Some(item) = item.downcast_ref::<gtk::ListItem>() else { return };
        item.set_child(Some(&gtk::Box::builder().css_classes(["room-row"]).build()));
    });
    factory.connect_bind(|_, item| {
        let Some(item) = item.downcast_ref::<gtk::ListItem>() else { return };
        let (Some(slot), Some(row)) =
            (item.child().and_downcast::<gtk::Box>(), item.item().and_then(|object| value_of::<RoomRow>(&object)))
        else {
            return;
        };
        row::fill(&slot, &row);
    });
    factory
}
