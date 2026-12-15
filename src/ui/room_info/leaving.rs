//! Leaving a room from its details, behind a confirmation that says what goes: a group, the
//! last member of a group, which closes it, or a direct chat, which is deleted. The group's only
//! admin names a new one first (in `successor`).

use std::rc::Rc;

use adw::prelude::*;
use buccanet_sdk::RoomInfo;
use gtk::glib;

use crate::i18n::{tr, tr_f};
use crate::session::on_runtime;
use crate::ui::chat::Chat;
use crate::ui::rooms::room_name;

/// What leaving does to the room.
#[derive(Clone, Copy)]
enum Leaving {
    /// The others stay and see that this person left.
    Group,
    /// Nobody else is in the group: leaving closes it.
    LastMember,
    /// A direct chat: it goes from this computer.
    Chat,
}

impl Leaving {
    fn of(room: &RoomInfo) -> Self {
        if room.peer.is_some() {
            Self::Chat
        } else if room.members.iter().all(|member| member.own) {
            Self::LastMember
        } else {
            Self::Group
        }
    }

    /// The question, what goes, and the two answers: stay, then leave.
    fn words(self, name: &str) -> (String, String, String, String) {
        match self {
            Self::Group => (
                tr_f("Leave {name}?", &[("name", name)]),
                tr("Its messages and keys go from this computer, and the members see that you left. Coming back takes a new invitation."),
                tr("Stay"),
                tr("Leave"),
            ),
            Self::LastMember => (
                tr_f("Leave {name}?", &[("name", name)]),
                tr("You're the only member. Leaving deletes this room."),
                tr("Stay"),
                tr("Leave"),
            ),
            Self::Chat => (
                tr_f("Delete the chat with {name}?", &[("name", name)]),
                tr_f(
                    "Its messages and keys go from this computer, and {name} sees that you left. Writing again starts a new chat.",
                    &[("name", name)],
                ),
                tr("Cancel"),
                tr("Delete chat"),
            ),
        }
    }
}

/// Leave room, or Delete chat for a direct chat.
pub fn group(chat: &Rc<Chat>, dialog: &adw::PreferencesDialog, room: &RoomInfo) -> adw::PreferencesGroup {
    let group = adw::PreferencesGroup::new();
    let kind = Leaving::of(room);
    let leave = adw::ButtonRow::builder().title(if matches!(kind, Leaving::Chat) { tr("Delete chat") } else { tr("Leave room") }).build();
    leave.add_css_class("destructive-action");
    leave.set_widget_name("leave-room");
    let (handler, sheet, shown, name) = (chat.clone(), dialog.clone(), room.clone(), room_name(room));
    leave.connect_activated(move |_| {
        if super::successor::needed(&shown) {
            super::successor::ask(&handler, &sheet, &shown, None);
        } else {
            confirm(&handler, &sheet, shown.room_id.clone(), &name, kind);
        }
    });
    group.add(&leave);
    group
}

fn confirm(chat: &Rc<Chat>, sheet: &adw::PreferencesDialog, room_id: String, name: &str, kind: Leaving) {
    let (question, what_goes, stay, leave) = kind.words(name);
    let ask = adw::AlertDialog::new(Some(&question), Some(&what_goes));
    ask.add_responses(&[("stay", &stay), ("leave", &leave)]);
    ask.set_response_appearance("leave", adw::ResponseAppearance::Destructive);
    ask.set_close_response("stay");
    let (handler, sheet) = (chat.clone(), sheet.clone());
    ask.connect_response(Some("leave"), move |_, _| {
        let (chat, client, room, sheet) = (handler.clone(), handler.client.clone(), room_id.clone(), sheet.clone());
        glib::spawn_future_local(async move {
            match on_runtime(async move { client.leave_room(&room).await }).await {
                Ok(()) => {
                    sheet.close();
                    chat.refresh_rooms().await;
                }
                Err(error) => refused(&sheet, &crate::ui::failure_text(&error)),
            }
        });
    });
    ask.present(Some(&chat.toasts));
}

/// Why the core kept the person in the room.
pub(super) fn refused(sheet: &adw::PreferencesDialog, reason: &str) {
    let alert = adw::AlertDialog::new(Some(&tr("You're still in this room")), Some(reason));
    alert.add_response("close", &tr("Close"));
    alert.present(Some(sheet));
}
