//! Step 1: who joins. The persons offered are the contacts and the people the person shares a room
//! with. The chosen show as removable chips above a search; the results list every person matching
//! the search, chosen or not, with a check mark on the chosen.

use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;

use adw::prelude::*;
use buccanet_sdk::{Contact, RoomInfo};

use crate::i18n::tr;

/// A person the group can invite.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Person {
    pub person_id: String,
    pub name: String,
    pub contact: bool,
    /// The core knows this person has no mailbox yet, so an invitation cannot reach them.
    pub unreachable: bool,
}

/// The contacts, then the people met in rooms, once each, by name; the blocked and the person's
/// own devices stay out.
pub fn candidates(contacts: &[Contact], rooms: &[RoomInfo], blocked: &HashSet<String>) -> Vec<Person> {
    let mut people: Vec<Person> = contacts
        .iter()
        .filter(|contact| !contact.blocked)
        .map(|contact| Person {
            person_id: contact.person_id.clone(),
            name: contact.name.clone(),
            contact: true,
            unreachable: !contact.invitable,
        })
        .collect();
    let met = rooms.iter().flat_map(|room| &room.members).filter(|member| !member.own);
    for member in met {
        let Some(person_id) = &member.person_id else { continue };
        if blocked.contains(person_id) || people.iter().any(|person| &person.person_id == person_id) {
            continue;
        }
        people.push(Person { person_id: person_id.clone(), name: member.name.clone(), contact: false, unreachable: !member.invitable });
    }
    people.sort_by_key(|person| person.name.to_lowercase());
    people
}

/// Whether a person's name holds the search, ignoring case.
pub fn matches(person: &Person, query: &str) -> bool {
    person.name.to_lowercase().contains(&query.trim().to_lowercase())
}

pub struct PeopleStep {
    pub widget: gtk::Box,
    chips: gtk::FlowBox,
    search: gtk::SearchEntry,
    list: gtk::ListBox,
    people: Vec<Person>,
    /// One check per person, in the order of `people`.
    checks: Vec<gtk::CheckButton>,
    /// The persons chosen, in the order picked.
    chosen: RefCell<Vec<String>>,
}

impl PeopleStep {
    pub fn new(people: Vec<Person>) -> Rc<Self> {
        let checks = people.iter().map(|_| gtk::CheckButton::builder().valign(gtk::Align::Center).build()).collect();
        let step = Rc::new(Self {
            widget: gtk::Box::builder().orientation(gtk::Orientation::Vertical).css_classes(["dialog-column", "sheet-body"]).build(),
            chips: gtk::FlowBox::builder()
                .selection_mode(gtk::SelectionMode::None)
                .max_children_per_line(8)
                .css_classes(["group-chips"])
                .build(),
            search: {
                let search = gtk::SearchEntry::builder().placeholder_text(tr("Search people")).build();
                search.update_property(&[gtk::accessible::Property::Label(&tr("Search people"))]);
                search
            },
            list: gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).css_classes(["boxed-list"]).build(),
            people,
            checks,
            chosen: RefCell::default(),
        });
        step.search.set_widget_name("group-search");
        step.list.set_widget_name("group-people");
        step.layout();
        step.wire();
        step
    }

    /// The person ids chosen, in the order picked.
    pub fn chosen(&self) -> Vec<String> {
        self.chosen.borrow().clone()
    }

    fn layout(&self) {
        self.chips.set_visible(false);
        self.widget.append(&self.chips);
        self.widget.append(&self.search);
        if self.people.is_empty() {
            let empty =
                tr("Add contacts or share a room with people to invite them here. You can also invite with a link once the group exists.");
            self.widget.append(&gtk::Label::builder().label(empty).wrap(true).xalign(0.0).css_classes(["dim-label"]).build());
        }
        for (person, check) in self.people.iter().zip(&self.checks) {
            let subtitle = match (person.unreachable, person.contact) {
                (true, _) => tr("Not reachable yet"),
                (false, true) => tr("Contact"),
                (false, false) => tr("In a room with you"),
            };
            let row = adw::ActionRow::builder().title(&person.name).subtitle(subtitle).use_markup(false).activatable_widget(check).build();
            row.set_sensitive(!person.unreachable);
            row.add_prefix(&adw::Avatar::builder().size(32).text(&person.name).show_initials(true).build());
            row.add_suffix(check);
            self.list.append(&row);
        }
        self.widget.append(&self.list);
    }

    fn wire(self: &Rc<Self>) {
        for (index, check) in self.checks.iter().enumerate() {
            let weak = Rc::downgrade(self);
            check.connect_toggled(move |check| {
                if let Some(step) = weak.upgrade() {
                    step.toggled(index, check.is_active());
                }
            });
        }
        let weak = Rc::downgrade(self);
        self.list.set_filter_func(move |row| {
            let Some(step) = weak.upgrade() else { return true };
            step.people.get(row.index() as usize).is_none_or(|person| matches(person, &step.search.text()))
        });
        let list = self.list.clone();
        self.search.connect_search_changed(move |_| list.invalidate_filter());
    }

    fn toggled(self: &Rc<Self>, index: usize, active: bool) {
        let id = self.people[index].person_id.clone();
        {
            let mut chosen = self.chosen.borrow_mut();
            chosen.retain(|kept| kept != &id);
            if active {
                chosen.push(id);
            }
        }
        self.draw_chips();
    }

    /// A chip per chosen person; its button takes the person out and clears the check.
    fn draw_chips(self: &Rc<Self>) {
        while let Some(child) = self.chips.first_child() {
            self.chips.remove(&child);
        }
        let chosen = self.chosen.borrow().clone();
        for id in &chosen {
            let Some(index) = self.people.iter().position(|person| &person.person_id == id) else { continue };
            self.chips.append(&self.chip(index));
        }
        self.chips.set_visible(!chosen.is_empty());
    }

    fn chip(&self, index: usize) -> gtk::Box {
        let chip = gtk::Box::builder().halign(gtk::Align::Start).css_classes(["group-chip"]).build();
        chip.append(&gtk::Label::builder().label(&self.people[index].name).css_classes(["caption-heading"]).build());
        let remove = gtk::Button::builder()
            .icon_name("window-close-symbolic")
            .tooltip_text(tr("Remove"))
            .css_classes(["flat", "circular", "hit-area"])
            .build();
        let check = self.checks[index].clone();
        remove.connect_clicked(move |_| check.set_active(false));
        chip.append(&remove);
        chip
    }
}

#[cfg(test)]
mod tests {
    use buccanet_sdk::{DeviceKind, MemberInfo};

    use super::*;

    fn contact(id: &str, name: &str) -> Contact {
        Contact {
            person_id: id.into(),
            name: name.into(),
            kind: DeviceKind::Human,
            devices: Vec::new(),
            blocked: false,
            photo: None,
            invitable: id != "zoe",
        }
    }

    fn member(id: Option<&str>, name: &str, own: bool) -> MemberInfo {
        MemberInfo {
            device_id: format!("device-{name}"),
            name: name.into(),
            kind: DeviceKind::Human,
            admin: false,
            person_id: id.map(str::to_string),
            photo: None,
            silenced: false,
            own,
            verified: false,
            invitable: name != "Bob",
        }
    }

    #[test]
    fn contacts_and_room_members_come_once_each_without_self_or_blocked() {
        let mut room: RoomInfo = serde_json::from_value(serde_json::json!({
            "roomId": "r", "title": "Room", "policy": buccanet_sdk::RoomPolicy::default(), "members": [], "admin": false, "lastSeq": 1, "rules": null
        }))
        .expect("a room");
        room.members = vec![
            member(Some("me"), "Me", true),
            member(Some("ada"), "Ada", false),
            member(Some("bob"), "Bob", false),
            member(None, "New", false),
            member(Some("eve"), "Eve", false),
        ];
        let blocked = HashSet::from(["eve".to_string()]);
        let people = candidates(&[contact("ada", "Ada"), contact("zoe", "Zoe")], &[room], &blocked);
        let shown: Vec<(&str, bool, bool)> =
            people.iter().map(|person| (person.person_id.as_str(), person.contact, person.unreachable)).collect();
        assert_eq!(shown, [("ada", true, false), ("bob", false, true), ("zoe", true, true)]);
    }

    #[test]
    fn the_search_ignores_case_and_spaces_around() {
        let person = Person { person_id: "g".into(), name: "Grace Hopper".into(), contact: true, unreachable: false };
        assert!(matches(&person, " hop "));
        assert!(matches(&person, ""));
        assert!(!matches(&person, "ada"));
    }
}
