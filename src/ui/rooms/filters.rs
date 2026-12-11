//! The chips under the search field: All, Unread, Groups and each list the person made, with
//! "+" to make a list and a right click on a list to rename or delete it. Choosing a chip filters
//! the rooms already held; nothing is read from the network.

use std::cell::RefCell;
use std::rc::Rc;

use adw::prelude::*;
use buccanet_sdk::{ChatList, RoomInfo};
use gtk::{gdk, glib};

use crate::i18n::tr;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Filter {
    All,
    Unread,
    Groups,
    List(String),
    /// The archived rooms, which the other filters leave out.
    Archived,
}

/// Whether a room shows under a filter.
pub fn shows(filter: &Filter, room: &RoomInfo) -> bool {
    match filter {
        Filter::Archived => room.archived,
        _ if room.archived => false,
        Filter::All => true,
        Filter::Unread => room.unread > 0 || room.marked_unread,
        Filter::Groups => room.peer.is_none(),
        Filter::List(id) => room.lists.contains(id),
    }
}

/// Called with the filter chosen.
type OnChange = Rc<dyn Fn(Filter)>;
/// Called with a list chip and its list, to open the list's menu.
type OnListMenu = Rc<dyn Fn(&gtk::Widget, ChatList)>;

/// What the chips ask of the room list and of the app.
pub struct Chips {
    /// The scrolling chips, then "+" at the end, always in reach.
    pub widget: gtk::Box,
    row: gtk::Box,
    chosen: RefCell<Filter>,
    lists: RefCell<Vec<ChatList>>,
    on_change: RefCell<Option<OnChange>>,
    on_new_list: RefCell<Option<Rc<dyn Fn()>>>,
    on_list_menu: RefCell<Option<OnListMenu>>,
}

impl Chips {
    pub fn new() -> Rc<Self> {
        let row = gtk::Box::builder().css_classes(["filter-chips"]).build();
        let scroller = gtk::ScrolledWindow::builder()
            .vscrollbar_policy(gtk::PolicyType::Never)
            .hscrollbar_policy(gtk::PolicyType::External)
            .hexpand(true)
            .child(&row)
            .build();
        let widget = gtk::Box::builder().css_classes(["filter-bar"]).build();
        widget.append(&scroller);
        let chips = Rc::new(Self {
            widget,
            row,
            chosen: RefCell::new(Filter::All),
            lists: RefCell::new(Vec::new()),
            on_change: RefCell::new(None),
            on_new_list: RefCell::new(None),
            on_list_menu: RefCell::new(None),
        });
        chips.widget.append(&chips.add_button());
        chips.draw();
        chips
    }

    fn add_button(self: &Rc<Self>) -> gtk::Button {
        let add = gtk::Button::builder()
            .icon_name("list-add-symbolic")
            .tooltip_text(tr("New list"))
            .css_classes(["flat", "circular", "chip-add"])
            .build();
        add.set_widget_name("new-list");
        let weak = Rc::downgrade(self);
        add.connect_clicked(move |_| {
            let create = weak.upgrade().and_then(|chips| chips.on_new_list.borrow().clone());
            if let Some(create) = create {
                create();
            }
        });
        add
    }

    pub fn connect_change(&self, change: impl Fn(Filter) + 'static) {
        *self.on_change.borrow_mut() = Some(Rc::new(change));
    }

    pub fn connect_new_list(&self, create: impl Fn() + 'static) {
        *self.on_new_list.borrow_mut() = Some(Rc::new(create));
    }

    pub fn connect_list_menu(&self, menu: impl Fn(&gtk::Widget, ChatList) + 'static) {
        *self.on_list_menu.borrow_mut() = Some(Rc::new(menu));
    }

    /// The person's lists changed: a chosen list that went back to All.
    pub fn set_lists(self: &Rc<Self>, lists: Vec<ChatList>) {
        let gone = matches!(&*self.chosen.borrow(), Filter::List(id) if !lists.iter().any(|list| &list.id == id));
        if gone {
            self.choose(Filter::All);
        }
        *self.lists.borrow_mut() = lists;
        self.draw();
    }

    /// Chooses a filter from the app, as the archived entry does.
    pub fn choose(&self, filter: Filter) {
        *self.chosen.borrow_mut() = filter.clone();
        let change = self.on_change.borrow().clone();
        if let Some(change) = change {
            change(filter);
        }
    }

    fn draw(self: &Rc<Self>) {
        while let Some(child) = self.row.first_child() {
            self.row.remove(&child);
        }
        let mut chips = vec![(Filter::All, tr("All")), (Filter::Unread, tr("Unread")), (Filter::Groups, tr("Groups"))];
        chips.extend(self.lists.borrow().iter().map(|list| (Filter::List(list.id.clone()), list.name.clone())));
        let mut group: Option<gtk::ToggleButton> = None;
        for (filter, label) in chips {
            let chip = self.chip(&filter, &label, group.as_ref());
            self.row.append(&chip);
            group.get_or_insert(chip);
        }
    }

    fn chip(self: &Rc<Self>, filter: &Filter, label: &str, group: Option<&gtk::ToggleButton>) -> gtk::ToggleButton {
        let chip = gtk::ToggleButton::builder().label(label).active(*self.chosen.borrow() == *filter).css_classes(["chip"]).build();
        chip.set_group(group);
        let (weak, chosen) = (Rc::downgrade(self), filter.clone());
        chip.connect_toggled(move |chip| {
            if let (true, Some(chips)) = (chip.is_active(), weak.upgrade()) {
                chips.choose(chosen.clone());
            }
        });
        if let Filter::List(id) = filter {
            self.list_menu_on_right_click(&chip, id);
        }
        chip
    }

    fn list_menu_on_right_click(self: &Rc<Self>, chip: &gtk::ToggleButton, id: &str) {
        let click = gtk::GestureClick::builder().button(gdk::BUTTON_SECONDARY).build();
        let (weak, id) = (Rc::downgrade(self), id.to_string());
        click.connect_pressed(move |gesture, _, _, _| {
            let Some(chips) = weak.upgrade() else { return };
            let list = chips.lists.borrow().iter().find(|list| list.id == id).cloned();
            let menu = chips.on_list_menu.borrow().clone();
            if let (Some(list), Some(menu), Some(widget)) = (list, menu, gesture.widget()) {
                let widget = widget.clone();
                glib::idle_add_local_once(move || menu(&widget, list));
            }
        });
        chip.add_controller(click);
    }
}

#[cfg(test)]
mod tests {
    use buccanet_sdk::RoomPolicy;

    use super::*;

    fn room(unread: u32, peer: bool, archived: bool, lists: &[&str]) -> RoomInfo {
        let mut room: RoomInfo = serde_json::from_value(serde_json::json!({
            "roomId": "r", "title": "Room", "policy": RoomPolicy::default(), "members": [], "admin": false, "lastSeq": 1, "rules": null
        }))
        .expect("a room");
        room.unread = unread;
        room.peer = peer.then(|| "p".to_string());
        room.archived = archived;
        room.lists = lists.iter().map(|id| id.to_string()).collect();
        room
    }

    #[test]
    fn archived_rooms_show_only_under_archived() {
        let archived = room(3, false, true, &["l"]);
        assert!(shows(&Filter::Archived, &archived));
        for filter in [Filter::All, Filter::Unread, Filter::Groups, Filter::List("l".into())] {
            assert!(!shows(&filter, &archived), "{filter:?}");
        }
    }

    #[test]
    fn unread_counts_marked_rooms_and_groups_leave_direct_chats_out() {
        let mut marked = room(0, true, false, &[]);
        marked.marked_unread = true;
        assert!(shows(&Filter::Unread, &marked));
        assert!(!shows(&Filter::Unread, &room(0, false, false, &[])));
        assert!(!shows(&Filter::Groups, &room(0, true, false, &[])));
        assert!(shows(&Filter::List("work".into()), &room(0, false, false, &["work"])));
    }
}
