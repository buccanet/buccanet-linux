//! A list model that follows a plain Rust list. Each update splices only the span that changed,
//! so a `gtk::ListView` keeps its other rows, its scroll anchor and its selection.

use std::cell::{Ref, RefCell};

use gtk::gio;
use gtk::glib;
use gtk::prelude::*;

pub struct ListMirror<T> {
    store: gio::ListStore,
    items: RefCell<Vec<T>>,
}

impl<T: Clone + PartialEq + 'static> ListMirror<T> {
    pub fn new() -> Self {
        Self { store: gio::ListStore::new::<glib::BoxedAnyObject>(), items: RefCell::new(Vec::new()) }
    }

    pub fn model(&self) -> &gio::ListStore {
        &self.store
    }

    pub fn items(&self) -> Ref<'_, Vec<T>> {
        self.items.borrow()
    }

    /// Makes the model hold `next`, replacing only the rows that differ.
    pub fn apply(&self, next: Vec<T>) {
        let (start, removed, added) = changed_span(&self.items.borrow(), &next);
        if removed == 0 && added == 0 {
            return;
        }
        let objects: Vec<glib::BoxedAnyObject> = next[start..start + added].iter().cloned().map(glib::BoxedAnyObject::new).collect();
        *self.items.borrow_mut() = next;
        self.store.splice(start as u32, removed as u32, &objects);
    }

    /// Binds the row at `position` again, for a row whose widgets change with no change in its
    /// value.
    pub fn rebind(&self, position: usize) {
        let Some(item) = self.items.borrow().get(position).cloned() else { return };
        self.store.splice(position as u32, 1, &[glib::BoxedAnyObject::new(item)]);
    }

    /// Binds every row again, for labels that change with the clock, such as "Today".
    pub fn refresh_all(&self) {
        let items = self.items.borrow().clone();
        let objects: Vec<glib::BoxedAnyObject> = items.into_iter().map(glib::BoxedAnyObject::new).collect();
        self.store.splice(0, self.store.n_items(), &objects);
    }
}

/// The value a row of a mirror's model holds.
pub fn value_of<T: Clone + 'static>(item: &glib::Object) -> Option<T> {
    item.downcast_ref::<glib::BoxedAnyObject>().map(|boxed| boxed.borrow::<T>().clone())
}

/// Where `old` and `new` differ: the first index that changed, how many old items go and how
/// many new items come in their place.
pub fn changed_span<T: PartialEq>(old: &[T], new: &[T]) -> (usize, usize, usize) {
    let prefix = old.iter().zip(new).take_while(|(a, b)| a == b).count();
    let room = old.len().min(new.len()) - prefix;
    let suffix = old.iter().rev().zip(new.iter().rev()).take(room).take_while(|(a, b)| a == b).count();
    (prefix, old.len() - prefix - suffix, new.len() - prefix - suffix)
}

#[cfg(test)]
mod tests {
    use super::changed_span;

    #[test]
    fn an_item_changed_in_the_middle_is_the_only_one_replaced() {
        assert_eq!(changed_span(&[1, 2, 3, 4], &[1, 2, 9, 4]), (2, 1, 1));
    }

    #[test]
    fn a_page_added_on_top_inserts_before_everything() {
        assert_eq!(changed_span(&[3, 4], &[1, 2, 3, 4]), (0, 0, 2));
    }

    #[test]
    fn appending_and_removing_touch_only_the_end() {
        assert_eq!(changed_span(&[1, 2], &[1, 2, 3]), (2, 0, 1));
        assert_eq!(changed_span(&[1, 2, 3], &[1, 3]), (1, 1, 0));
    }

    #[test]
    fn repeated_items_never_overlap_the_prefix_and_suffix() {
        assert_eq!(changed_span(&[1, 1], &[1, 1, 1]), (2, 0, 1));
        assert_eq!(changed_span(&[5, 5, 5], &[5]), (1, 2, 0));
    }

    #[test]
    fn equal_lists_change_nothing() {
        assert_eq!(changed_span(&[1, 2], &[1, 2]), (2, 0, 0));
    }
}
