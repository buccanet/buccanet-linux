//! The room's rules in its group settings: whether admins approve who joins, who may send
//! messages, how long messages last, and whether new members see earlier messages. Admins change them; the other members read them,
//! told that only admins can change them. A direct chat's contact info offers only how long
//! messages last. A change the core refuses, such as one from a device whose admin role is
//! still being set up, says why inside the dialog and puts the rows back as the room has them.

use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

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
    approval: adw::SwitchRow,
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
        approval: approval_row(room.policy.approval),
        writers: rows::writers_row(room.admins_only),
        disappearing: rows::disappearing_row(room.disappearing_secs),
        history: rows::history_row(room.share_history),
        restoring: Cell::new(false),
    });
    rules.wire();
    for row in [rules.approval.upcast_ref::<gtk::Widget>(), rules.writers.upcast_ref(), rules.disappearing.upcast_ref()] {
        row.set_sensitive(editable);
    }
    rules.history.set_sensitive(editable);
    // A direct chat has no one else to approve, let write or give earlier messages to.
    if !direct {
        group.add(&rules.approval);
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

fn edit(rules: &Weak<Rules>, change: SettingsEdit) {
    if let Some(rules) = rules.upgrade() {
        rules.edit(change);
    }
}

/// Whether joins wait for an admin; turning it off lets in whoever waits, which the row says.
fn approval_row(active: bool) -> adw::SwitchRow {
    let row = adw::SwitchRow::builder()
        .title(tr("Approve who joins"))
        .subtitle(tr("Someone joining with a link waits for an admin. Turning this off lets in whoever waits."))
        .active(active)
        .build();
    row.set_widget_name("room-approval");
    row
}

impl Rules {
    /// Each row's change goes to the core as an edit of that rule alone.
    fn wire(self: &Rc<Self>) {
        let weak = Rc::downgrade(self);
        self.approval.connect_active_notify(move |row| {
            edit(&weak, SettingsEdit { approval: Some(row.is_active()), ..SettingsEdit::default() });
        });
        let weak = Rc::downgrade(self);
        self.writers.connect_selected_notify(move |row| {
            edit(&weak, SettingsEdit { admins_only: Some(rows::admins_only_of(row)), ..SettingsEdit::default() });
        });
        let weak = Rc::downgrade(self);
        self.disappearing.connect_selected_notify(move |row| {
            edit(&weak, SettingsEdit { disappearing_secs: Some(rows::disappearing_of(row)), ..SettingsEdit::default() });
        });
        let weak = Rc::downgrade(self);
        self.history.connect_active_notify(move |row| {
            edit(&weak, SettingsEdit { share_history: Some(row.is_active()), ..SettingsEdit::default() });
        });
    }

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
        self.approval.set_active(room.policy.approval);
        self.writers.set_selected(u32::from(room.admins_only));
        self.disappearing.set_selected(rows::disappearing_row(room.disappearing_secs).selected());
        self.history.set_active(room.share_history);
        self.restoring.set(false);
    }
}
