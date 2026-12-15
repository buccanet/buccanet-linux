//! Invitations waiting for an answer, above the rooms: from anyone outside the contacts.

use std::rc::Rc;

use adw::prelude::*;
use buccanet_sdk::{INVITE_EXPIRED_CODE, Invitation, NOT_FOUND_CODE};
use gtk::glib;

use super::chat::Chat;
use super::dialogs::toast;
use crate::i18n::{tr, tr_f};
use crate::session::on_runtime;

/// Reads the waiting invitations and redraws their section; it hides when none waits.
pub async fn load(chat: &Rc<Chat>) {
    let client = chat.client.clone();
    let invitations = on_runtime(async move { client.invitations().await }).await;
    let list = &chat.invitations_list;
    super::clear(list);
    for invitation in &invitations {
        list.append(&invitation_row(chat, invitation));
    }
    list.set_visible(!invitations.is_empty());
}

/// Ctrl+I puts the keyboard on the first invitation's Accept button.
pub fn focus_first(chat: &Rc<Chat>) {
    let Some(row) = chat.invitations_list.row_at_index(0) else {
        return toast(chat, &tr("No invitation waits for you."));
    };
    if let Some(accept) = find_named(row.upcast_ref(), "accept") {
        accept.grab_focus();
    }
}

fn find_named(widget: &gtk::Widget, name: &str) -> Option<gtk::Widget> {
    if widget.widget_name() == name {
        return Some(widget.clone());
    }
    let mut child = widget.first_child();
    while let Some(current) = child {
        if let Some(found) = find_named(&current, name) {
            return Some(found);
        }
        child = current.next_sibling();
    }
    None
}

/// What the invitation brings, under the sender's name. Names and titles come from the sender:
/// plain text.
fn summary(invitation: &Invitation) -> String {
    match (&invitation.title, invitation.direct) {
        (_, true) => tr("Invites you to a direct chat"),
        (Some(title), false) => tr_f("Invites you to {title}", &[("title", title)]),
        (None, false) => tr("Invites you to a room"),
    }
}

fn invitation_row(chat: &Rc<Chat>, invitation: &Invitation) -> adw::ActionRow {
    let row = adw::ActionRow::builder().title(&invitation.name).subtitle(summary(invitation)).use_markup(false).build();
    let accept = gtk::Button::builder().label(tr("Accept")).css_classes(["suggested-action"]).valign(gtk::Align::Center).build();
    accept.set_widget_name("accept");
    let decline =
        gtk::Button::builder().label(tr("Decline")).css_classes(["flat", "destructive-action"]).valign(gtk::Align::Center).build();
    let (handler, letter, name, answering) = (chat.clone(), invitation.letter_id.clone(), invitation.name.clone(), row.clone());
    accept.connect_clicked(move |_| {
        answering.set_sensitive(false);
        answer(&handler, letter.clone(), Some(name.clone()));
    });
    let (handler, letter, answering) = (chat.clone(), invitation.letter_id.clone(), row.clone());
    decline.connect_clicked(move |_| {
        answering.set_sensitive(false);
        answer(&handler, letter.clone(), None);
    });
    row.add_suffix(&accept);
    row.add_suffix(&decline);
    row
}

/// Accepts with the sender's name, declines without. The list is read again after: an answer
/// that went through takes the invitation away, and one that failed for a reason that may pass,
/// such as the network, leaves it to answer again.
fn answer(chat: &Rc<Chat>, letter: String, accepted_from: Option<String>) {
    let chat = chat.clone();
    glib::spawn_future_local(async move {
        let client = chat.client.clone();
        let accept = accepted_from.is_some();
        let outcome =
            on_runtime(
                async move { if accept { client.accept_invitation(&letter).await } else { client.decline_invitation(&letter).await } },
            )
            .await;
        match (outcome, accepted_from) {
            (Ok(()), Some(name)) => {
                toast(&chat, &tr_f("Asked to join. The room opens once {name}'s device lets you in.", &[("name", &name)]))
            }
            (Ok(()), None) => {}
            (Err(error), _) => toast(&chat, &refusal(&error)),
        }
        load(&chat).await;
    });
}

/// Why an answer failed: a chat whose sender gave it up says so plainly, as the core has
/// already cleared its invitation.
fn refusal(error: &buccanet_sdk::SdkError) -> String {
    match error.code() {
        Some(INVITE_EXPIRED_CODE | NOT_FOUND_CODE) => tr("This chat no longer exists."),
        _ => super::failure_text(error),
    }
}
