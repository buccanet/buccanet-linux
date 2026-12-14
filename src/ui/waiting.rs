//! The rooms this device asked to join and waits for, above the rooms: one card each, naming the
//! group, read from the SDK's `waiting_joins` at start and after each change, so the cards come
//! back after a restart. A request leaves the list once its room arrives or it is turned down,
//! which a toast then says.

use std::cell::RefCell;
use std::rc::Rc;

use adw::prelude::*;
use buccanet_sdk::JoinPending;

use super::chat::Chat;
use crate::i18n::{tr, tr_f};
use crate::session::on_runtime;

/// The waiting cards, and the requests as last read, which name a group once the SDK has
/// dropped its request.
pub struct WaitingList {
    pub widget: gtk::ListBox,
    shown: RefCell<Vec<JoinPending>>,
}

impl WaitingList {
    pub fn new() -> Self {
        let widget = gtk::ListBox::builder()
            .css_classes(["boxed-list", "invitations"])
            .selection_mode(gtk::SelectionMode::None)
            .visible(false)
            .build();
        widget.set_widget_name("waiting");
        Self { widget, shown: RefCell::default() }
    }

    fn show(&self, waiting: Vec<JoinPending>) {
        crate::ui::clear(&self.widget);
        for request in &waiting {
            let row = adw::ActionRow::builder()
                .title(name_of(request))
                .subtitle(tr("Waiting for an admin to let you in"))
                .use_markup(false)
                .build();
            row.add_prefix(&adw::Spinner::new());
            self.widget.append(&row);
        }
        self.widget.set_visible(!waiting.is_empty());
        *self.shown.borrow_mut() = waiting;
    }

    fn name_of(&self, request_id: &str) -> Option<String> {
        self.shown.borrow().iter().find(|request| request.request_id == request_id).map(name_of)
    }
}

/// Reads the requests still waiting and redraws their cards.
pub async fn load(chat: &Rc<Chat>) {
    let client = chat.client.clone();
    let waiting = on_runtime(async move { client.waiting_joins().await }).await;
    chat.waiting.show(waiting);
}

/// An admin turned the request down, or the room closed. The toast stays until closed: the
/// person may be away when the answer comes.
pub async fn rejected(chat: &Rc<Chat>, request_id: &str) {
    let said = match chat.waiting.name_of(request_id) {
        Some(name) => tr_f(
            "Your request to join {name} was turned down. Ask a member for a new invite if you still want to join.",
            &[("name", &name)],
        ),
        None => tr("Your request to join was turned down. Ask a member for a new invite if you still want to join."),
    };
    chat.toasts.add_toast(adw::Toast::builder().custom_title(&crate::ui::toast_text(&said)).timeout(0).build());
    load(chat).await;
}

fn name_of(request: &JoinPending) -> String {
    request.title.clone().unwrap_or_else(|| tr("A group without a name"))
}
