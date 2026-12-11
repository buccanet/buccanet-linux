//! The member picker of a group: typing `@` lists the members whose name starts what follows,
//! above the cursor; Up, Down and Enter or a click pick one, Escape closes it. Admins are also
//! offered `@all` and `@everyone`.

use std::cell::RefCell;
use std::rc::Rc;

use gtk::gdk;
use gtk::prelude::*;

use super::Composer;

/// The longest `@query` the picker follows, in characters.
const QUERY_MAX: usize = 32;
/// The most names the picker lists at once.
const SHOWN_MAX: usize = 8;

/// The `@` the cursor follows: its character offset and the query typed after it.
pub fn query_at(text: &str, cursor: usize) -> Option<(usize, String)> {
    let before: Vec<char> = text.chars().take(cursor).collect();
    let at = before.iter().rposition(|c| *c == '@')?;
    let opens = at == 0 || before[at - 1].is_whitespace();
    let query: String = before[at + 1..].iter().collect();
    (opens && !query.contains('\n') && query.chars().count() <= QUERY_MAX).then_some((at, query))
}

/// The names that start with the query, or one of whose words does, in the given order.
pub fn matching(names: &[String], query: &str) -> Vec<String> {
    let query = query.to_lowercase();
    let fits = |name: &String| {
        let name = name.to_lowercase();
        name.starts_with(&query) || name.split_whitespace().any(|word| word.starts_with(&query))
    };
    names.iter().filter(|name| fits(name)).take(SHOWN_MAX).cloned().collect()
}

pub struct Picker {
    popover: gtk::Popover,
    list: gtk::ListBox,
    /// The names offered in the open room.
    pub names: RefCell<Vec<String>>,
    shown: Rc<RefCell<Vec<String>>>,
}

impl Picker {
    pub fn new(field: &gtk::TextView) -> Self {
        let list = gtk::ListBox::builder().css_classes(["navigation-sidebar"]).build();
        list.set_widget_name("mention-picker");
        let popover = gtk::Popover::builder()
            .child(&list)
            .autohide(false)
            .has_arrow(false)
            .position(gtk::PositionType::Top)
            .can_focus(false)
            .css_classes(["mention-picker"])
            .build();
        popover.set_parent(field);
        Self { popover, list, names: RefCell::new(Vec::new()), shown: Rc::new(RefCell::new(Vec::new())) }
    }

    pub fn is_open(&self) -> bool {
        self.popover.is_visible()
    }

    pub fn close(&self) {
        self.popover.popdown();
    }

    /// Lists the names for `query` above `spot`, or closes when none fits.
    pub fn follow(&self, query: &str, spot: &gtk::gdk::Rectangle) {
        let names = matching(&self.names.borrow(), query);
        if names.is_empty() {
            self.close();
            return;
        }
        crate::ui::clear(&self.list);
        for name in &names {
            self.list.append(&gtk::Label::builder().label(name).xalign(0.0).build());
        }
        self.list.select_row(self.list.row_at_index(0).as_ref());
        *self.shown.borrow_mut() = names;
        self.popover.set_pointing_to(Some(spot));
        self.popover.popup();
    }

    /// Moves the highlighted name up or down.
    pub fn step(&self, down: bool) {
        let count = self.shown.borrow().len() as i32;
        let current = self.list.selected_row().map_or(0, |row| row.index());
        let next = (current + if down { 1 } else { -1 }).rem_euclid(count.max(1));
        self.list.select_row(self.list.row_at_index(next).as_ref());
    }

    /// The highlighted name.
    pub fn chosen(&self) -> Option<String> {
        let index = self.list.selected_row()?.index();
        self.shown.borrow().get(usize::try_from(index).ok()?).cloned()
    }

    /// Calls `pick` with the name the person clicks.
    pub fn connect_pick(&self, pick: impl Fn(String) + 'static) {
        let shown = self.shown.clone();
        self.list.connect_row_activated(move |_, row| {
            if let Some(name) = usize::try_from(row.index()).ok().and_then(|index| shown.borrow().get(index).cloned()) {
                pick(name);
            }
        });
    }
}

impl Composer {
    pub(super) fn picker_key(&self, key: gdk::Key) -> bool {
        match key {
            gdk::Key::Up | gdk::Key::Down => self.picker.step(key == gdk::Key::Down),
            gdk::Key::Return | gdk::Key::KP_Enter | gdk::Key::Tab => match self.picker.chosen() {
                Some(name) => self.insert_mention(&name),
                None => return false,
            },
            gdk::Key::Escape => self.picker.close(),
            _ => return false,
        }
        true
    }

    /// Opens, moves or closes the member picker after each change of the text.
    pub(super) fn follow_mention(&self) {
        let buffer = self.field.buffer();
        let cursor = buffer.iter_at_mark(&buffer.get_insert());
        let Some((at, query)) = query_at_cursor(&self.text(), cursor.offset()) else {
            self.picker.close();
            return;
        };
        let start = buffer.iter_at_offset(at as i32);
        let place = self.field.iter_location(&start);
        let (x, y) = self.field.buffer_to_window_coords(gtk::TextWindowType::Widget, place.x(), place.y());
        self.picker.follow(&query, &gdk::Rectangle::new(x, y, place.width().max(1), place.height()));
    }

    /// Replaces the `@query` before the cursor with the name and a space.
    pub(super) fn insert_mention(&self, name: &str) {
        let buffer = self.field.buffer();
        let mut cursor = buffer.iter_at_mark(&buffer.get_insert());
        let Some((at, _)) = query_at_cursor(&self.text(), cursor.offset()) else { return };
        let mut start = buffer.iter_at_offset(at as i32);
        buffer.delete(&mut start, &mut cursor);
        buffer.insert(&mut start, &format!("@{name} "));
        self.picker.close();
    }

    /// Who the picker offers in the open room; none outside groups.
    pub fn set_mention_names(&self, names: Vec<String>) {
        *self.picker.names.borrow_mut() = names;
    }
}

fn query_at_cursor(text: &str, cursor: i32) -> Option<(usize, String)> {
    query_at(text, usize::try_from(cursor).ok()?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_at_sign_after_a_space_opens_the_query() {
        assert_eq!(query_at("hi @ad", 6), Some((3, "ad".into())));
        assert_eq!(query_at("@", 1), Some((0, String::new())));
        assert_eq!(query_at("mail@ex", 7), None);
        assert_eq!(query_at("@ada\nnext", 9), None);
    }

    #[test]
    fn names_match_on_their_start_or_a_word() {
        let names = vec!["Ada Lovelace".to_string(), "Grace Hopper".to_string(), "all".to_string()];
        assert_eq!(matching(&names, "lo"), ["Ada Lovelace"]);
        assert_eq!(matching(&names, "a"), ["Ada Lovelace", "all"]);
    }
}
