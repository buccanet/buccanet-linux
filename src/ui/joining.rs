//! Joining from an invite link. The dialog first shows what the link leads to (the group's name,
//! how many are in it, whether an admin decides, until when the link works) so the person
//! recognizes the group before asking to join.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use adw::prelude::*;
use buccanet_sdk::{INVITE_EXPIRED_CODE, NOT_FOUND_CODE, RoomPreview, SdkError};
use gtk::glib;

use super::chat::Chat;
use super::dialogs::{entry_list, focus_later, toast};
use super::format;
use crate::i18n::{ntr_f, tr};
use crate::session::on_runtime;

/// Typing pauses this long before the link is looked up.
const SETTLE: Duration = Duration::from_millis(300);

/// The link the preview shows, with what the relay said of it.
type Shown = Rc<RefCell<Option<(String, RoomPreview)>>>;

pub fn open(chat: &Rc<Chat>) {
    let dialog =
        adw::AlertDialog::new(Some(&tr("Join a room")), Some(&tr("Paste an invite link to see the group before you ask to join.")));
    let (list, entry) = entry_list(&tr("Invite link"), "invite-link");
    let preview = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(12).build();
    preview.set_widget_name("invite-preview");
    let content = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(12).build();
    content.append(&list);
    content.append(&preview);
    dialog.set_extra_child(Some(&content));
    dialog.add_responses(&[("cancel", &tr("Cancel")), ("confirm", &tr("Ask to join"))]);
    dialog.set_response_appearance("confirm", adw::ResponseAppearance::Suggested);
    dialog.set_default_response(Some("confirm"));
    dialog.set_response_enabled("confirm", false);
    let shown: Shown = Rc::default();
    watch(chat, &dialog, &entry, &preview, &shown);
    let handler = chat.clone();
    dialog.connect_response(Some("confirm"), move |_, _| match shown.borrow().clone() {
        Some((_, seen)) if seen.joined => handler.open_room(&seen.room_id, true),
        Some((link, seen)) => ask(&handler, link, &seen),
        None => {}
    });
    dialog.present(Some(&chat.toasts));
    focus_later(&entry);
}

/// Looks the link up once typing settles, dropping answers a newer edit made stale.
fn watch(chat: &Rc<Chat>, dialog: &adw::AlertDialog, entry: &adw::EntryRow, preview: &gtk::Box, shown: &Shown) {
    let edits = Rc::new(Cell::new(0_u32));
    let (chat, dialog, preview, shown) = (chat.clone(), dialog.clone(), preview.clone(), shown.clone());
    entry.connect_changed(move |entry| {
        let edit = edits.get().wrapping_add(1);
        edits.set(edit);
        shown.replace(None);
        dialog.set_response_enabled("confirm", false);
        dialog.set_response_label("confirm", &tr("Ask to join"));
        super::clear_box(&preview);
        let link = entry.text().trim().to_string();
        if link.is_empty() {
            return;
        }
        let (chat, dialog, preview, shown, edits) = (chat.clone(), dialog.clone(), preview.clone(), shown.clone(), edits.clone());
        glib::spawn_future_local(async move {
            glib::timeout_future(SETTLE).await;
            if edits.get() != edit {
                return;
            }
            let client = chat.client.clone();
            let asked = link.clone();
            let answer = on_runtime(async move { client.preview_invite(&asked).await }).await;
            if edits.get() != edit {
                return;
            }
            match answer {
                Ok(seen) => {
                    preview.append(&summary(&seen));
                    dialog.set_response_label("confirm", &if seen.joined { tr("Open") } else { tr("Ask to join") });
                    dialog.set_response_enabled("confirm", true);
                    shown.replace(Some((link, seen)));
                }
                Err(error) => preview.append(&refusal(&error)),
            }
        });
    });
}

/// The group as the link describes it, and what joining means.
fn summary(seen: &RoomPreview) -> gtk::Widget {
    let name = seen.title.clone().unwrap_or_else(|| tr("A group without a name"));
    let members = ntr_f("{count} member", "{count} members", seen.member_count, &[("count", &seen.member_count.to_string())]);
    let group = adw::ActionRow::builder().title(&name).subtitle(&members).use_markup(false).build();
    group.add_prefix(&adw::Avatar::builder().size(40).text(&name).show_initials(true).build());
    let (door, door_detail) = door(seen);
    let rows = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).css_classes(["boxed-list"]).build();
    rows.append(&group);
    rows.append(&detail_row("system-users-symbolic", &door, &door_detail));
    if let Some(until) = format::local_of_iso(&seen.expires_at) {
        rows.append(&detail_row("alarm-symbolic", &format::expiry(&until, &format::now()), ""));
    }
    let note = gtk::Label::builder()
        .label(tr("Joining adds you to this group. Its members see your name and what you send there."))
        .wrap(true)
        .xalign(0.0)
        .css_classes(["caption", "dim-label"])
        .build();
    let summary = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(8).build();
    summary.append(&rows);
    if !seen.joined {
        summary.append(&note);
    }
    summary.upcast()
}

/// What happens on the way in: nothing for a member, an admin's decision, or none.
fn door(seen: &RoomPreview) -> (String, String) {
    if seen.joined {
        (tr("You're already in this room"), tr("Open takes you to it."))
    } else if seen.approval {
        (tr("An admin lets you in"), tr("Your request waits until an admin of the group accepts it."))
    } else {
        (tr("You join right away"), tr("This group lets in anyone who has the link."))
    }
}

fn detail_row(icon: &str, title: &str, subtitle: &str) -> adw::ActionRow {
    let row = adw::ActionRow::builder().title(title).subtitle(subtitle).use_markup(false).build();
    row.add_prefix(&gtk::Image::from_icon_name(icon));
    row
}

/// Why the link leads nowhere, in a sentence the person can act on.
fn refusal(error: &SdkError) -> gtk::Widget {
    let text = match error.code() {
        Some(INVITE_EXPIRED_CODE) => tr("This link expired or an admin revoked it. Ask someone in the group for a new one."),
        Some(NOT_FOUND_CODE) => tr("No group has this link. Check that it was copied whole."),
        _ => super::failure_text(error),
    };
    let label = gtk::Label::builder().label(text).wrap(true).xalign(0.0).css_classes(["error"]).build();
    label.set_widget_name("invite-refusal");
    label.upcast()
}

fn ask(chat: &Rc<Chat>, link: String, seen: &RoomPreview) {
    let (chat, approval) = (chat.clone(), seen.approval);
    let name = seen.title.clone().unwrap_or_else(|| tr("A group without a name"));
    glib::spawn_future_local(async move {
        let client = chat.client.clone();
        match on_runtime(async move { client.join(&link).await }).await {
            // The card above the rooms waits with it until an admin answers.
            Ok(pending) if approval => chat.waiting.add(&pending.room_id, &pending.request_id, &name),
            Ok(_) => toast(&chat, &tr("Joining. The room appears in a moment.")),
            Err(error) => toast(&chat, &super::failure_text(&error)),
        }
    });
}
