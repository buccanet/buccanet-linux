//! The room's rules in its group settings: who may send messages, how long messages last, and
//! whether new members see earlier messages. Admins change them; the other members read them,
//! told that only admins can change them. A direct chat's contact info offers only how long
//! messages last. A change the core refuses, such as one from a device whose admin role is
//! still being set up, says why inside the dialog and puts the rows back as the room has them.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use adw::prelude::*;
use buccanet_sdk::{RoomInfo, SettingsEdit};
use gtk::glib;

use super::rows;
use crate::i18n::tr;
use crate::session::on_runtime;
use crate::ui::chat::Chat;
use crate::ui::{failure_text, plain_toast};

struct Rules {
    chat: Rc<Chat>,
    dialog: adw::PreferencesDialog,
    room_id: String,
    writers: adw::ComboRow,
    disappearing: adw::ComboRow,
    history: adw::SwitchRow,
    /// Set while the rows are put back, so that putting them back changes nothing.
    restoring: Cell<bool>,
}

pub fn group(chat: &Rc<Chat>, dialog: &adw::PreferencesDialog, room: &RoomInfo) -> adw::PreferencesGroup {
    let direct = room.peer.is_some();
    let editable = direct || super::manages(room);
    let group = match (direct, editable) {
        (true, _) => adw::PreferencesGroup::builder().description(tr("You both see a change in the chat.")).build(),
        (false, true) => adw::PreferencesGroup::builder().description(tr("Every member sees a change in the conversation.")).build(),
        (false, false) => adw::PreferencesGroup::builder().description(tr("Only admins can change this.")).build(),
    };
    let rules = Rc::new(Rules {
        chat: chat.clone(),
        dialog: dialog.clone(),
        room_id: room.room_id.clone(),
        writers: rows::writers_row(room.admins_only),
        disappearing: rows::disappearing_row(room.disappearing_secs),
        history: rows::history_row(room.share_history),
        restoring: Cell::new(false),
    });
    let weak = Rc::downgrade(&rules);
    rules.writers.connect_selected_notify(move |row| {
        if let Some(rules) = weak.upgrade() {
            rules.edit(SettingsEdit { admins_only: Some(rows::admins_only_of(row)), ..SettingsEdit::default() });
        }
    });
    let weak = Rc::downgrade(&rules);
    rules.disappearing.connect_selected_notify(move |row| {
        if let Some(rules) = weak.upgrade() {
            rules.edit(SettingsEdit { disappearing_secs: Some(rows::disappearing_of(row)), ..SettingsEdit::default() });
        }
    });
    let weak = Rc::downgrade(&rules);
    rules.history.connect_active_notify(move |row| {
        if let Some(rules) = weak.upgrade() {
            rules.edit(SettingsEdit { share_history: Some(row.is_active()), ..SettingsEdit::default() });
        }
    });
    for row in [rules.writers.upcast_ref::<gtk::Widget>(), rules.disappearing.upcast_ref(), rules.history.upcast_ref()] {
        row.set_sensitive(editable);
    }
    // A direct chat has no one else to let write or to give earlier messages to.
    if !direct {
        group.add(&rules.writers);
    }
    group.add(&rules.disappearing);
    if !direct {
        group.add(&rules.history);
    }
    // The rows hold the rules weakly: the dialog keeps them while it is open.
    let keeper = RefCell::new(Some(rules));
    dialog.connect_closed(move |_| {
        keeper.take();
    });
    group
}

impl Rules {
    fn edit(self: &Rc<Self>, change: SettingsEdit) {
        if self.restoring.get() {
            return;
        }
        let (rules, client, room) = (self.clone(), self.chat.client.clone(), self.room_id.clone());
        glib::spawn_future_local(async move {
            let set = on_runtime(async move { client.set_room_settings(&room, change).await }).await;
            rules.chat.refresh_rooms().await;
            if let Err(error) = set {
                rules.dialog.add_toast(plain_toast(&failure_text(&error)));
                rules.restore();
            }
        });
    }

    /// The rows as the room has its rules now.
    fn restore(&self) {
        let Some(room) = self.chat.rooms.borrow().iter().find(|room| room.room_id == self.room_id).cloned() else { return };
        self.restoring.set(true);
        self.writers.set_selected(u32::from(room.admins_only));
        self.disappearing.set_selected(rows::disappearing_row(room.disappearing_secs).selected());
        self.history.set_active(room.share_history);
        self.restoring.set(false);
    }
}
