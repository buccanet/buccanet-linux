//! Blocking and reporting a member, kept apart: Block stops a person on every device of this
//! person, and its confirmation offers Report instead; Report sends what happened to the relay's
//! operator and then offers to block. Either closes the sheet it came from, when there is one.

use std::cell::Cell;
use std::rc::Rc;

use adw::prelude::*;
use buccanet_sdk::{MemberInfo, Report, ReportReason};
use gtk::glib;

use crate::i18n::{tr, tr_f};
use crate::session::on_runtime;
use crate::ui::chat::Chat;
use crate::ui::plain_toast;

/// The longest the person's own words may run, as the relay accepts them.
const DETAILS_MAX: i32 = 2000;

pub fn confirm_block(chat: &Rc<Chat>, sheet: Option<&adw::Dialog>, room_id: &str, member: &MemberInfo) {
    let Some(person) = member.person_id.clone() else { return };
    let ask = adw::AlertDialog::new(
        Some(&tr_f("Block {name}?", &[("name", &member.name)])),
        Some(&tr(
            "Their invitations are deleted unread on all your devices and they leave your contacts. They are not told, and nothing is reported.",
        )),
    );
    ask.add_responses(&[("cancel", &tr("Cancel")), ("report", &tr("Report…")), ("block", &tr("Block"))]);
    ask.set_response_appearance("block", adw::ResponseAppearance::Destructive);
    ask.set_close_response("cancel");
    let (handler, closing, name) = (chat.clone(), sheet.cloned(), member.name.clone());
    ask.connect_response(Some("block"), move |_, _| {
        if let Some(sheet) = &closing {
            sheet.close();
        }
        block(&handler, person.clone(), name.clone());
    });
    let (handler, closing, room_id, shown) = (chat.clone(), sheet.cloned(), room_id.to_string(), member.clone());
    ask.connect_response(Some("report"), move |_, _| open(&handler, closing.as_ref(), &room_id, &shown));
    ask.present(Some(&chat.toasts));
}

fn block(chat: &Rc<Chat>, person: String, name: String) {
    let (chat, client) = (chat.clone(), chat.client.clone());
    glib::spawn_future_local(async move {
        let said = match on_runtime(async move { client.block(&person).await }).await {
            Ok(_) => tr_f("{name} is blocked.", &[("name", &name)]),
            Err(error) => crate::ui::failure_text(&error),
        };
        chat.toasts.add_toast(plain_toast(&said));
    });
}

fn reasons() -> [(ReportReason, String); 6] {
    [
        (ReportReason::Spam, tr("Spam")),
        (ReportReason::Harassment, tr("Harassment")),
        (ReportReason::SexualContent, tr("Sexual content")),
        (ReportReason::Violence, tr("Violence")),
        (ReportReason::IllegalContent, tr("Illegal content")),
        (ReportReason::Other, tr("Something else")),
    ]
}

/// The report form: a reason, the person's own words, and what the report sends.
pub fn open(chat: &Rc<Chat>, sheet: Option<&adw::Dialog>, room_id: &str, member: &MemberInfo) {
    let ask = adw::AlertDialog::new(
        Some(&tr_f("Report {name}", &[("name", &member.name)])),
        Some(&tr("The relay's operator receives the reason, your words and who they are. Nobody is blocked by a report.")),
    );
    let chosen = Rc::new(Cell::new(ReportReason::Spam));
    let list = gtk::ListBox::builder().css_classes(["boxed-list"]).selection_mode(gtk::SelectionMode::None).build();
    let mut first: Option<gtk::CheckButton> = None;
    for (reason, label) in reasons() {
        let check = gtk::CheckButton::builder().active(first.is_none()).build();
        check.set_group(first.as_ref());
        let picked = chosen.clone();
        check.connect_toggled(move |check| {
            if check.is_active() {
                picked.set(reason);
            }
        });
        let row = adw::ActionRow::builder().title(label).activatable_widget(&check).build();
        row.add_prefix(&check);
        list.append(&row);
        first.get_or_insert(check);
    }
    let details = adw::EntryRow::builder().title(tr("What happened (optional)")).max_length(DETAILS_MAX).build();
    list.append(&details);
    ask.set_extra_child(Some(&list));
    ask.add_responses(&[("cancel", &tr("Cancel")), ("report", &tr("Report"))]);
    ask.set_response_appearance("report", adw::ResponseAppearance::Destructive);
    ask.set_close_response("cancel");
    let (handler, closing, room_id, shown) = (chat.clone(), sheet.cloned(), room_id.to_string(), member.clone());
    ask.connect_response(Some("report"), move |_, _| {
        if let Some(sheet) = &closing {
            sheet.close();
        }
        let report = Report {
            room_id: Some(room_id.clone()),
            subject: shown.person_id.clone().unwrap_or_else(|| shown.device_id.clone()),
            reason: chosen.get(),
            details: Some(details.text().to_string()).filter(|text| !text.trim().is_empty()),
            message_seqs: Vec::new(),
        };
        send(&handler, report, shown.clone());
    });
    ask.present(Some(&chat.toasts));
}

/// Sends the report, then offers to block the person as well.
fn send(chat: &Rc<Chat>, report: Report, member: MemberInfo) {
    let (chat, client) = (chat.clone(), chat.client.clone());
    glib::spawn_future_local(async move {
        match on_runtime(async move { client.report(report).await }).await {
            Ok(_) => offer_block(&chat, &member),
            Err(error) => chat.toasts.add_toast(plain_toast(&crate::ui::failure_text(&error))),
        }
    });
}

fn offer_block(chat: &Rc<Chat>, member: &MemberInfo) {
    let Some(person) = member.person_id.clone() else {
        chat.toasts.add_toast(plain_toast(&tr("Report sent.")));
        return;
    };
    let ask = adw::AlertDialog::new(
        Some(&tr("Report sent")),
        Some(&tr_f("Block {name} as well? Their invitations stop reaching you.", &[("name", &member.name)])),
    );
    ask.add_responses(&[("keep", &tr("Not now")), ("block", &tr("Block"))]);
    ask.set_response_appearance("block", adw::ResponseAppearance::Destructive);
    ask.set_close_response("keep");
    let (handler, name) = (chat.clone(), member.name.clone());
    ask.connect_response(Some("block"), move |_, _| block(&handler, person.clone(), name.clone()));
    ask.present(Some(&chat.toasts));
}
