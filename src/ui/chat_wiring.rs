//! What the chat view's buttons, menus, shortcuts and lists do once the chat is shared, so each
//! handler can reach it.

use std::rc::Rc;

use adw::prelude::*;
use gtk::{gio, glib};

use super::acting::selection_bar;
use super::chat::Chat;
use super::rooms::filters::Filter;
use super::{
    acting, contacts, devices, dialogs, gatherings, joining, keys, lists, media, new_group, notifications, room_info, rooms, share_contact,
};

/// Below this width, in scale independent pixels, the list and the conversation take turns.
const SIDE_BY_SIDE_MIN: f64 = 640.0;
/// The smallest window, in pixels, as a phone held upright.
const NARROWEST: (i32, i32) = (360, 480);

/// What a menu entry opens.
type ChatAction = fn(&Rc<Chat>);

/// Escape ends a selection; otherwise it goes on to whatever else it closes.
fn escape_ends_selection(chat: &Rc<Chat>) -> gtk::Shortcut {
    let weak = Rc::downgrade(chat);
    let callback = gtk::CallbackAction::new(move |_, _| match weak.upgrade() {
        Some(chat) if chat.conversation.selecting() => {
            selection_bar::finish(&chat);
            glib::Propagation::Stop
        }
        _ => glib::Propagation::Proceed,
    });
    gtk::Shortcut::new(gtk::ShortcutTrigger::parse_string("Escape"), Some(callback))
}

impl Chat {
    /// Wires buttons once the chat is shared, so handlers can reach it.
    pub(super) fn wire(self: &Rc<Self>) {
        self.wire_buttons();
        self.add_shortcuts();
        self.add_actions();
        self.follow_window_focus();
        self.follow_width();
        self.selection_bar.connect(self);
        self.pinned.connect(self);
        self.stranger.connect(self);
        let weak = Rc::downgrade(self);
        self.conversation.context.set_sink(Rc::new(move |event| {
            if let Some(chat) = weak.upgrade() {
                acting::on_row_event(&chat, event);
            }
        }));
        self.wire_room_opening();
        self.wire_rooms();
        self.search.connect(self);
        self.room_search.connect(self);
        notifications::install_actions(self);
        media::picker::accept_drops(self);
        self.player.connect(self);
        let weak = Rc::downgrade(self);
        self.locked_unlock.connect_clicked(move |_| {
            if let Some(chat) = weak.upgrade() {
                chat.ask_to_unlock();
            }
        });
    }

    /// The header's and the sidebar's buttons, each opening its dialog.
    fn wire_buttons(self: &Rc<Self>) {
        let actions: [(&gtk::Button, ChatAction); 8] = [
            (&self.buttons.details, room_info::open_details),
            (&self.buttons.title, room_info::open_details),
            (&self.buttons.new_room, new_group::open),
            (&self.buttons.join, joining::open),
            (&self.buttons.invite, dialogs::invite),
            (&self.buttons.people, dialogs::people),
            (&self.buttons.contacts, contacts::open),
            (&self.buttons.devices, devices::open),
        ];
        for (button, action) in actions {
            let chat = self.clone();
            button.connect_clicked(move |_| action(&chat));
        }
    }

    /// A room where the person was mentioned opens at the first mention not yet read.
    fn wire_room_opening(self: &Rc<Self>) {
        let weak = Rc::downgrade(self);
        self.room_list.connect_open(move |room_id| {
            let Some(chat) = weak.upgrade() else { return };
            let mention =
                chat.rooms.borrow().iter().find(|room| room.room_id == room_id).and_then(|room| room.first_unread_mention.clone());
            match mention {
                Some(message_id) => chat.open_room_at(&room_id, &message_id),
                None => chat.open_room(&room_id, true),
            }
        });
    }

    /// The room list's menu, the archived entry, and the filter chips with their lists.
    fn wire_rooms(self: &Rc<Self>) {
        let weak = Rc::downgrade(self);
        self.room_list.connect_menu(move |anchor, room| {
            if let Some(chat) = weak.upgrade() {
                let lists = chat.lists.borrow().clone();
                rooms::menu::open(&chat, anchor, &room, &lists);
            }
        });
        let chips = Rc::downgrade(&self.chips);
        self.room_list.connect_archived(move |show| {
            if let Some(chips) = chips.upgrade() {
                // The archived view has its own header: the chips step aside.
                chips.widget.set_visible(!show);
                chips.choose(if show { Filter::Archived } else { Filter::All });
            }
        });
        let list = Rc::downgrade(&self.room_list);
        self.chips.connect_change(move |filter| {
            if let Some(list) = list.upgrade() {
                list.set_filter(filter);
            }
        });
        let weak = Rc::downgrade(self);
        self.chips.connect_new_list(move || {
            if let Some(chat) = weak.upgrade() {
                lists::create(&chat);
            }
        });
        let weak = Rc::downgrade(self);
        self.chips.connect_list_menu(move |anchor, list| {
            if let Some(chat) = weak.upgrade() {
                lists::menu(&chat, anchor, list);
            }
        });
    }

    /// What the main menu and the attach menu name: starred messages, preferences, attaching.
    fn add_actions(self: &Rc<Self>) {
        let group = gio::SimpleActionGroup::new();
        let entries: [(&str, ChatAction); 6] = [
            ("new-poll", gatherings::new_poll),
            ("new-event", gatherings::new_event),
            ("starred", acting::starred::open),
            ("attach-media", media::gallery::open),
            ("attach-file", media::picker::pick_files),
            ("share-contact", share_contact::pick),
        ];
        for (name, action) in entries {
            let entry = gio::SimpleAction::new(name, None);
            let weak = Rc::downgrade(self);
            entry.connect_activate(move |_, _| {
                if let Some(chat) = weak.upgrade() {
                    action(&chat);
                }
            });
            group.add_action(&entry);
        }
        keys::install(self, &group);
        // On the window: the application's accelerators look for actions from there.
        match self.toasts.root().and_downcast::<gtk::Window>() {
            Some(window) => window.insert_action_group("chat", Some(&group)),
            None => self.toasts.insert_action_group("chat", Some(&group)),
        }
    }

    /// A narrow window shows the room list or the conversation, one at a time, with Back; a
    /// wide one shows both side by side. The same widgets stay, so drafts and audio go on.
    fn follow_width(&self) {
        let Some(window) = self.toasts.root().and_downcast::<adw::ApplicationWindow>() else { return };
        window.set_size_request(NARROWEST.0, NARROWEST.1);
        let condition =
            adw::BreakpointCondition::new_length(adw::BreakpointConditionLengthType::MaxWidth, SIDE_BY_SIDE_MIN, adw::LengthUnit::Sp);
        let breakpoint = adw::Breakpoint::new(condition);
        breakpoint.add_setter(&self.split, "collapsed", Some(&true.to_value()));
        breakpoint.add_setter(&self.buttons.wide_only, "visible", Some(&false.to_value()));
        window.add_breakpoint(breakpoint);
    }

    /// Messages shown while the window was in the background count as read once it is back.
    fn follow_window_focus(&self) {
        let Some(window) = self.toasts.root().and_downcast::<gtk::Window>() else { return };
        let conversation = Rc::downgrade(&self.conversation);
        window.connect_is_active_notify(move |window| {
            if let (true, Some(conversation)) = (window.is_active(), conversation.upgrade()) {
                conversation.mark_read();
            }
        });
    }

    /// Escape ends a selection; the other keys are actions, in `keys`.
    fn add_shortcuts(self: &Rc<Self>) {
        let controller = gtk::ShortcutController::new();
        controller.set_scope(gtk::ShortcutScope::Global);
        controller.add_shortcut(escape_ends_selection(self));
        self.toasts.add_controller(controller);
    }
}
