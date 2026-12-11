//! A local reminder before an event starts. Reminders follow the event by its id: an edit of its
//! title or start plans it again, and a cancellation or a declined invitation takes it away.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use buccanet_sdk::{ChatMessage, EventInfo, RsvpAnswer};
use gtk::prelude::*;
use gtk::{gio, glib};

use super::when;
use crate::i18n::tr_f;
use crate::ui::chat::Chat;
use crate::ui::notifications::{self, application};

/// How long before an event its reminder shows, in seconds.
const LEAD_SECS: i64 = 15 * 60;

/// A reminder planned for one event: what it says, and its timer until it shows.
struct Plan {
    title: String,
    starts_at: String,
    pending: Option<glib::SourceId>,
}

/// The reminders of this session, by event id.
#[derive(Default)]
pub struct Reminders {
    plans: RefCell<HashMap<String, Plan>>,
}

impl Reminders {
    /// Plans, moves or takes away the reminder of the event a message carries.
    pub fn plan(&self, chat: &Rc<Chat>, message: &ChatMessage) {
        let Some(event) = &message.event else { return };
        let wanted = !event.info.cancelled && event.mine != RsvpAnswer::Declined;
        if wanted && self.plans.borrow().get(&message.id).is_some_and(|plan| same_moment(plan, &event.info)) {
            return;
        }
        self.drop_plan(chat, &message.id);
        if !wanted {
            return;
        }
        let Some(wait) = wait_secs(&event.info, message.own) else { return };
        let (weak, id, info) = (Rc::downgrade(chat), message.id.clone(), event.info.clone());
        let room_id = message.room_id.clone();
        let pending = glib::timeout_add_seconds_local_once(wait, move || {
            let Some(chat) = weak.upgrade() else { return };
            chat.reminders.shown(&id);
            show(&chat, &id, &room_id, &info);
        });
        let plan = Plan { title: event.info.title.clone(), starts_at: event.info.starts_at.clone(), pending: Some(pending) };
        self.plans.borrow_mut().insert(message.id.clone(), plan);
    }

    fn shown(&self, id: &str) {
        if let Some(plan) = self.plans.borrow_mut().get_mut(id) {
            plan.pending = None;
        }
    }

    /// Stops the timer of an event's reminder and withdraws it when it already shows.
    fn drop_plan(&self, chat: &Chat, id: &str) {
        let Some(plan) = self.plans.borrow_mut().remove(id) else { return };
        match plan.pending {
            Some(pending) => pending.remove(),
            None => {
                if let Some(app) = application(chat) {
                    app.withdraw_notification(&notification_id(id));
                }
            }
        }
    }
}

fn same_moment(plan: &Plan, info: &EventInfo) -> bool {
    plan.title == info.title && plan.starts_at == info.starts_at
}

/// Seconds until the reminder shows: the lead before the start, or at once for an invitation
/// that arrives within the lead. None once the event started, or for the person's own event
/// created within the lead.
fn wait_secs(info: &EventInfo, own: bool) -> Option<u32> {
    let start = crate::ui::format::local_of_iso(&info.starts_at)?.to_unix();
    let now = glib::real_time() / 1_000_000;
    let until_start = start - now;
    if until_start <= 0 || (own && until_start <= LEAD_SECS) {
        return None;
    }
    u32::try_from((until_start - LEAD_SECS).max(0)).ok()
}

fn show(chat: &Chat, id: &str, room_id: &str, info: &EventInfo) {
    let Some(app) = application(chat) else { return };
    let notification = gio::Notification::new(&info.title);
    notification.set_body(Some(&tr_f("Starts at {time}", &[("time", &when::clock_of(&info.starts_at))])));
    notifications::add_actions(&notification, room_id);
    app.send_notification(Some(&notification_id(id)), &notification);
}

fn notification_id(event_id: &str) -> String {
    format!("event-{event_id}")
}
