//! The open room in the chat view: which room shows, its conversation, composer and header with
//! the pinned bar, read again from `rooms()` whenever the SDK says something changed.

use std::rc::Rc;

use buccanet_sdk::RoomInfo;
use gtk::glib;
use gtk::prelude::*;

use super::acting::selection_bar;
use super::chat::Chat;
use super::rooms::room_name;
use crate::i18n::{tr, tr_f};
use crate::session::on_runtime;

/// Where the composer's text goes: the person in a direct chat, the room otherwise.
fn placeholder(room: &RoomInfo) -> String {
    let name = room_name(room);
    if room.peer.is_some() { tr_f("Message {name}", &[("name", &name)]) } else { tr_f("Message {room}", &[("room", &name)]) }
}

/// The names the member picker offers: the others in a group, and everyone for an admin.
fn mention_names(room: &RoomInfo) -> Vec<String> {
    if room.peer.is_some() {
        return Vec::new();
    }
    let mut names: Vec<String> = room.members.iter().filter(|member| !member.own).map(|member| member.name.clone()).collect();
    names.sort_by_key(|name| name.to_lowercase());
    names.dedup();
    if room.admin {
        names.extend(["all".to_string(), "everyone".to_string()]);
    }
    names
}

impl Chat {
    /// Opens a room: its conversation, its draft and its header. `focus` puts the keyboard in
    /// the composer, when the person asked for the room.
    pub fn open_room(self: &Rc<Self>, room_id: &str, focus: bool) {
        if self.stays_locked(room_id, focus, None) {
            return;
        }
        let Some(room) = self.show_room(room_id) else { return };
        if self.conversation.room().as_deref() != Some(room_id) {
            self.conversation.open(&room);
        }
        if focus {
            self.split.set_show_content(true);
            self.composer.focus();
        }
    }

    /// Opens a room at one of its messages: a starred message, a search hit.
    pub fn open_room_at(self: &Rc<Self>, room_id: &str, message_id: &str) {
        if self.stays_locked(room_id, true, Some(message_id)) {
            return;
        }
        let Some(room) = self.show_room(room_id) else { return };
        if self.conversation.room().as_deref() == Some(room_id) {
            self.conversation.jump_to(message_id);
        } else {
            self.conversation.open_at(&room, message_id);
        }
        self.split.set_show_content(true);
    }

    /// A locked room shows its locked page until the passcode opens it. The person asked for
    /// the room: the passcode is asked at once, and the room opens after, at `message_id`.
    fn stays_locked(self: &Rc<Self>, room_id: &str, asked: bool, message_id: Option<&str>) -> bool {
        let locked = self.rooms.borrow().iter().any(|room| room.room_id == room_id && room.locked);
        if !locked || self.unlocked.borrow().as_deref() == Some(room_id) {
            return false;
        }
        self.leave_room_view(room_id);
        self.content.set_visible_child_name("locked");
        if asked {
            self.unlock_then_open(room_id, message_id.map(str::to_string));
        }
        true
    }

    /// The Unlock button of the locked page.
    pub fn ask_to_unlock(self: &Rc<Self>) {
        if let Some(room_id) = self.selected.borrow().clone() {
            self.unlock_then_open(&room_id, None);
        }
    }

    fn unlock_then_open(self: &Rc<Self>, room_id: &str, message_id: Option<String>) {
        let name = self.rooms.borrow().iter().find(|room| room.room_id == room_id).map(room_name).unwrap_or_default();
        let (weak, room_id) = (Rc::downgrade(self), room_id.to_string());
        let opened: Rc<dyn Fn()> = Rc::new(move || {
            let Some(chat) = weak.upgrade() else { return };
            *chat.unlocked.borrow_mut() = Some(room_id.clone());
            match &message_id {
                Some(id) => chat.open_room_at(&room_id, id),
                None => chat.open_room(&room_id, true),
            }
        });
        super::lock::ask_passcode(self, &tr_f("Unlock {name}", &[("name", &name)]), opened);
    }

    /// Selects a room in the list without showing anything of it.
    fn leave_room_view(self: &Rc<Self>, room_id: &str) {
        selection_bar::finish(self);
        self.room_search.reset();
        *self.selected.borrow_mut() = Some(room_id.to_string());
        self.room_list.select(Some(room_id));
        self.conversation.close();
        self.composer.switch_to(None, None, None);
        self.pinned.hide();
        self.stranger.show(None);
        self.show_room_buttons(false);
        let name = self.rooms.borrow().iter().find(|room| room.room_id == room_id).map(room_name).unwrap_or_default();
        self.title.set_title(&name);
        self.title.set_subtitle("");
    }

    /// The room's own buttons show only while its conversation does.
    fn show_room_buttons(&self, shown: bool) {
        for button in [&self.buttons.details, &self.buttons.people, &self.buttons.invite] {
            button.set_visible(shown);
        }
        self.room_search.toggle.set_visible(shown);
        self.buttons.title.set_sensitive(shown);
        if !shown {
            self.buttons.timer.set_visible(false);
        }
    }

    /// A direct chat says "chat" and has no people to list or invite; a group says "room".
    fn chat_or_room(&self, direct: bool) {
        self.buttons.people.set_visible(!direct);
        self.buttons.invite.set_visible(!direct);
        let (details, opens, search) = if direct {
            (tr("Contact info"), tr("Opens the contact's info"), tr("Search in this chat"))
        } else {
            (tr("Room details"), tr("Opens the room's details"), tr("Search this room"))
        };
        self.buttons.details.set_tooltip_text(Some(&details));
        self.buttons.details.update_property(&[gtk::accessible::Property::Label(&details)]);
        self.buttons.title.set_tooltip_text(Some(&details));
        self.buttons.title.update_property(&[gtk::accessible::Property::Description(&opens)]);
        self.room_search.set_scope(&search, &super::keys::with_keys(&search, "<Control>f"));
    }

    /// The room locks again when the person locks it or leaves it.
    pub fn forget_unlocked(&self, room_id: &str) {
        let mut unlocked = self.unlocked.borrow_mut();
        if unlocked.as_deref() == Some(room_id) {
            *unlocked = None;
        }
    }

    /// Everything but the conversation's messages: selection, draft, header.
    fn show_room(self: &Rc<Self>, room_id: &str) -> Option<RoomInfo> {
        let room = self.rooms.borrow().iter().find(|room| room.room_id == room_id).cloned()?;
        if self.selected.borrow().as_deref() != Some(room_id) {
            selection_bar::finish(self);
            self.room_search.reset();
            let previous = self.unlocked.borrow().clone();
            if let Some(previous) = previous.filter(|previous| previous != room_id) {
                self.forget_unlocked(&previous);
            }
        }
        *self.selected.borrow_mut() = Some(room_id.to_string());
        self.room_list.select(Some(room_id));
        self.composer.switch_to(Some(room_id), room.draft.as_deref(), room.draft_reply.as_ref());
        self.content.set_visible_child_name("conversation");
        self.show_room_buttons(true);
        self.update_header();
        self.player.show_bar(self);
        self.apply_look();
        Some(room)
    }

    /// The open room as last read.
    pub fn open_room_info(&self) -> Option<RoomInfo> {
        let selected = self.selected.borrow().clone()?;
        self.rooms.borrow().iter().find(|room| room.room_id == selected).cloned()
    }

    /// Reads the rooms again, in the SDK's order, and redraws what changed.
    pub async fn refresh_rooms(self: &Rc<Self>) {
        let client = self.client.clone();
        let mut rooms = on_runtime(async move { client.rooms().await }).await;
        // The person's devices room carries no conversation: it stays out of the list.
        rooms.retain(|room| !room.devices);
        *self.rooms.borrow_mut() = rooms.clone();
        self.notifier.withdraw_read(self, &rooms);
        let selected = self.selected.borrow().clone().filter(|id| rooms.iter().any(|room| &room.room_id == id));
        self.room_list.set(rooms.clone(), selected.as_deref());
        match (selected, rooms.first()) {
            // A room locked from another device closes here too.
            (Some(id), _)
                if self.content.visible_child_name().as_deref() == Some("conversation") && self.stays_locked(&id, false, None) => {}
            (Some(id), _) => {
                let stored = rooms.iter().find(|room| room.room_id == id).and_then(|room| room.draft_reply.as_ref());
                self.composer.follow_reply(&id, stored);
                self.update_header();
            }
            (None, Some(first)) => self.open_room(&first.room_id, false),
            (None, None) => self.close_room(),
        }
    }

    fn close_room(self: &Rc<Self>) {
        *self.selected.borrow_mut() = None;
        selection_bar::finish(self);
        self.conversation.close();
        self.composer.switch_to(None, None, None);
        self.content.set_visible_child_name("empty");
        self.title.set_title("");
        self.title.set_subtitle("");
        self.pinned.hide();
        // With no room open, nothing in the header speaks of one.
        self.show_room_buttons(false);
        self.stranger.show(None);
    }

    /// The room's name over who is in it, or over who types now; its pins; whether the person
    /// may write.
    pub fn update_header(&self) {
        let Some(room_id) = self.selected.borrow().clone() else { return };
        let Some(room) = self.rooms.borrow().iter().find(|room| room.room_id == room_id).cloned() else { return };
        self.title.set_title(&room_name(&room));
        self.composer.set_placeholder(&placeholder(&room));
        self.composer.set_mention_names(mention_names(&room));
        let left = room.peer.as_deref().filter(|_| room.peer_left).map(|person| (room_name(&room), person.to_string()));
        self.composer.set_may_write(room.may_write, left.as_ref().map(|(name, person)| (name.as_str(), person.as_str())));
        self.conversation.set_members(&room);
        self.pinned.show(&room);
        self.stranger.show(Some(&room));
        self.chat_or_room(room.peer.is_some());
        self.buttons.timer.set_visible(room.disappearing_secs > 0);
        let lasting = super::notes::duration(room.disappearing_secs.max(1));
        self.buttons.timer.set_tooltip_text(Some(&tr_f("Messages disappear after {duration}", &[("duration", &lasting)])));
        self.title.set_subtitle(&super::room_status::status_line(&room, &self.client.activity(&room_id)));
    }

    /// At each local midnight, "Today" becomes "Yesterday" in every list.
    pub fn follow_midnight(self: &Rc<Self>) {
        let weak = Rc::downgrade(self);
        let wait = super::format::seconds_to_midnight(&super::format::now());
        glib::timeout_add_seconds_local_once(wait, move || {
            let Some(chat) = weak.upgrade() else { return };
            chat.room_list.refresh_times(chat.selected.borrow().as_deref());
            chat.conversation.refresh_days();
            chat.follow_midnight();
        });
    }
}
