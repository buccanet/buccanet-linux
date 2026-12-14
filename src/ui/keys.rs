//! The keyboard, the same on every desktop: each shortcut is an action of the "chat" group with
//! its accelerators set on the application, so the menus show them, and a window lists them
//! all (Ctrl+? or the main menu). None fires while the person types in the composer or an input
//! method composes; moving between rooms with Alt and the arrows waits for an empty field.

use std::rc::Rc;

use adw::prelude::*;
use gtk::gio;

use super::chat::Chat;
use super::{contacts, devices, invitations, joining, new_group, preferences};
use crate::i18n::tr;

/// What a shortcut does with the chat.
type KeyAction = fn(&Rc<Chat>);

/// A shortcut: its action's name, its keys, what it does, and whether it acts while the
/// focused field holds text.
struct Key {
    name: &'static str,
    accels: &'static [&'static str],
    act: KeyAction,
    while_typing: bool,
}

const KEYS: [Key; 10] = [
    Key { name: "new-group", accels: &["<Control>n"], act: new_group::open, while_typing: false },
    Key { name: "join", accels: &["<Control>j"], act: joining::open, while_typing: false },
    Key { name: "search-rooms", accels: &["<Control>k"], act: search_rooms, while_typing: false },
    Key { name: "search-room", accels: &["<Control>f"], act: search_room, while_typing: false },
    Key { name: "previous-room", accels: &["<Alt>Up"], act: previous_room, while_typing: false },
    Key { name: "next-room", accels: &["<Alt>Down"], act: next_room, while_typing: false },
    Key { name: "devices", accels: &["<Control>d"], act: devices::open, while_typing: false },
    Key { name: "invitation", accels: &["<Control>i"], act: invitations::focus_first, while_typing: false },
    Key { name: "preferences", accels: &["<Control>comma"], act: preferences::open, while_typing: true },
    Key { name: "shortcuts", accels: &["<Control>question", "<Control>slash"], act: open_window, while_typing: true },
];

/// Adds the shortcuts to `group`, the chat's actions, and their keys to the application.
pub fn install(chat: &Rc<Chat>, group: &gio::SimpleActionGroup) {
    let app = chat.toasts.root().and_downcast::<gtk::Window>().and_then(|window| window.application());
    for key in KEYS {
        let action = gio::SimpleAction::new(key.name, None);
        let weak = Rc::downgrade(chat);
        action.connect_activate(move |_, _| {
            let Some(chat) = weak.upgrade() else { return };
            if key.while_typing || !chat.composer.is_typing() {
                (key.act)(&chat);
            }
        });
        group.add_action(&action);
        if let Some(app) = &app {
            app.set_accels_for_action(&format!("chat.{}", key.name), key.accels);
        }
    }
    let contacts = gio::SimpleAction::new("contacts", None);
    let weak = Rc::downgrade(chat);
    contacts.connect_activate(move |_, _| {
        if let Some(chat) = weak.upgrade() {
            contacts::open(&chat);
        }
    });
    group.add_action(&contacts);
}

/// `said` with its keys after it, for a tooltip: "New group (Ctrl+N)".
pub fn with_keys(said: &str, accel: &str) -> String {
    match gtk::accelerator_parse(accel) {
        Some((key, modifiers)) => format!("{said} ({})", gtk::accelerator_get_label(key, modifiers)),
        None => said.to_string(),
    }
}

/// Puts the keyboard in the room list's search.
fn search_rooms(chat: &Rc<Chat>) {
    chat.split.set_show_content(false);
    chat.search.entry.grab_focus();
}

/// Opens the search in the open room.
fn search_room(chat: &Rc<Chat>) {
    if chat.selected.borrow().is_some() {
        chat.room_search.bar.set_search_mode(true);
    }
}

fn previous_room(chat: &Rc<Chat>) {
    step_room(chat, -1);
}

fn next_room(chat: &Rc<Chat>) {
    step_room(chat, 1);
}

/// Opens the room above or below the open one in the list, when the focused field is empty.
fn step_room(chat: &Rc<Chat>, step: i32) {
    if focused_field_holds_text(chat) {
        return;
    }
    let current = chat.selected.borrow().clone();
    if let Some(room_id) = chat.room_list.neighbour(current.as_deref(), step) {
        chat.open_room(&room_id, false);
    }
}

/// Whether the widget with the keyboard is a field with text in it.
fn focused_field_holds_text(chat: &Rc<Chat>) -> bool {
    let Some(focus) = chat.toasts.root().and_then(|root| root.focus()) else { return false };
    if let Some(field) = focus.ancestor(gtk::TextView::static_type()).and_downcast::<gtk::TextView>() {
        return field.buffer().char_count() > 0;
    }
    focus.ancestor(gtk::Text::static_type()).and_downcast::<gtk::Text>().is_some_and(|field| !field.text().is_empty())
}

/// The window listing every shortcut, from Ctrl+? or the main menu.
#[allow(deprecated)] // GtkShortcutsWindow until libadwaita 1.8's shortcuts dialog reaches the distributions.
fn open_window(chat: &Rc<Chat>) {
    let section = gtk::ShortcutsSection::builder().section_name("main").build();
    let groups: [(String, Vec<(String, &str)>); 3] = [
        (
            tr("Rooms"),
            vec![
                (tr("Search rooms and messages"), "<Control>k"),
                (tr("Previous room"), "<Alt>Up"),
                (tr("Next room"), "<Alt>Down"),
                (tr("New group"), "<Control>n"),
                (tr("Join from a link"), "<Control>j"),
                (tr("First waiting invitation"), "<Control>i"),
            ],
        ),
        (tr("Conversation"), vec![(tr("Search this room"), "<Control>f"), (tr("Close the topmost layer"), "Escape")]),
        (
            tr("App"),
            vec![(tr("Devices"), "<Control>d"), (tr("Preferences"), "<Control>comma"), (tr("Keyboard shortcuts"), "<Control>question")],
        ),
    ];
    for (title, shortcuts) in groups {
        let group = gtk::ShortcutsGroup::builder().title(title).build();
        for (said, accel) in shortcuts {
            group.add_shortcut(&gtk::ShortcutsShortcut::builder().title(said).accelerator(accel).build());
        }
        section.add_group(&group);
    }
    let window = gtk::ShortcutsWindow::builder().title(tr("Keyboard shortcuts")).modal(true).build();
    window.add_section(&section);
    window.set_transient_for(chat.toasts.root().and_downcast::<gtk::Window>().as_ref());
    // Escape closes it, as every layer of the app.
    window.present();
}
