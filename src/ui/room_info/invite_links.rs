//! The invite links an admin made for a room, in its details, each with Revoke: whoever opens a
//! revoked link is told it no longer works.

use std::rc::Rc;

use adw::prelude::*;
use buccanet_sdk::{InviteLinkInfo, RoomInfo};
use gtk::glib;

use crate::i18n::tr;
use crate::session::on_runtime;
use crate::ui::busy::Busy;
use crate::ui::chat::Chat;
use crate::ui::{failure_text, format, plain_toast};

pub fn group(chat: &Rc<Chat>, dialog: &adw::PreferencesDialog, room: &RoomInfo) -> adw::PreferencesGroup {
    let group = adw::PreferencesGroup::builder()
        .title(tr("Invite links"))
        .description(tr("Links you made for this room. A revoked link tells whoever opens it that it no longer works."))
        .build();
    let (chat, dialog, room_id, shown) = (chat.clone(), dialog.clone(), room.room_id.clone(), group.clone());
    glib::spawn_future_local(async move {
        let client = chat.client.clone();
        let asked = room_id.clone();
        match on_runtime(async move { client.invite_links(&asked).await }).await {
            Ok(links) if links.is_empty() => shown.add(&none_yet()),
            Ok(links) => {
                for link in links {
                    shown.add(&link_row(&chat, &dialog, &room_id, link));
                }
            }
            Err(error) => dialog.add_toast(plain_toast(&failure_text(&error))),
        }
    });
    group
}

fn none_yet() -> adw::ActionRow {
    adw::ActionRow::builder().title(tr("No live links")).subtitle(tr("Invite in the header makes one.")).build()
}

/// The link's address without its fragment, which holds keys, and the day it stops working.
fn link_row(chat: &Rc<Chat>, dialog: &adw::PreferencesDialog, room_id: &str, link: InviteLinkInfo) -> adw::ActionRow {
    let until = format::local_of_iso(&link.expires_at).map(|until| format::expiry(&until, &format::now())).unwrap_or_default();
    let address = link.link.split('#').next().unwrap_or_default().to_string();
    let row = adw::ActionRow::builder().title(&address).subtitle(&until).use_markup(false).title_lines(1).build();
    let revoke = gtk::Button::builder().label(tr("Revoke")).valign(gtk::Align::Center).css_classes(["destructive-action"]).build();
    revoke.update_property(&[gtk::accessible::Property::Description(&until)]);
    row.add_suffix(&revoke);
    let (chat, dialog, room_id, shown) = (chat.clone(), dialog.clone(), room_id.to_string(), row.clone());
    revoke.connect_clicked(move |button| {
        let busy = Busy::start(button);
        let (chat, dialog, room_id, invite_id, shown) =
            (chat.clone(), dialog.clone(), room_id.clone(), link.invite_id.clone(), shown.clone());
        glib::spawn_future_local(async move {
            let client = chat.client.clone();
            match on_runtime(async move { client.revoke_invite(&room_id, &invite_id).await }).await {
                Ok(()) => {
                    busy.finish(&tr("Revoked"));
                    shown.set_subtitle(&tr("This link no longer works."));
                }
                Err(error) => dialog.add_toast(plain_toast(&failure_text(&error))),
            }
        });
    });
    row
}
