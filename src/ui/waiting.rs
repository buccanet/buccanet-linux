//! The rooms this device asked to join and waits for, above the rooms: one card each, naming the
//! group, until an admin lets the device in (the room arrives) or turns the request down, which
//! the card then says.

use std::cell::RefCell;
use std::rc::Rc;

use adw::prelude::*;

use super::chat::Chat;
use crate::i18n::{tr, tr_f};

/// A request this device sent, by its id, with the group's name as the link gave it.
#[derive(Clone)]
struct Waiting {
    room_id: String,
    request_id: String,
    name: String,
}

/// The waiting cards and the requests they show.
pub struct WaitingList {
    pub widget: gtk::ListBox,
    requests: RefCell<Vec<Waiting>>,
}

impl WaitingList {
    pub fn new() -> Rc<Self> {
        let widget = gtk::ListBox::builder()
            .css_classes(["boxed-list", "invitations"])
            .selection_mode(gtk::SelectionMode::None)
            .visible(false)
            .build();
        widget.set_widget_name("waiting");
        Rc::new(Self { widget, requests: RefCell::default() })
    }

    /// Shows a request sent to join `name`, until it is answered.
    pub fn add(&self, room_id: &str, request_id: &str, name: &str) {
        let waiting = Waiting { room_id: room_id.into(), request_id: request_id.into(), name: name.into() };
        self.requests.borrow_mut().push(waiting);
        self.redraw();
    }

    /// The device is in the room: the request is answered.
    pub fn joined(&self, room_id: &str) {
        self.requests.borrow_mut().retain(|waiting| waiting.room_id != room_id);
        self.redraw();
    }

    /// An admin turned the request down, or the room closed: the card goes and says so.
    pub fn rejected(&self, chat: &Chat, request_id: &str) {
        let gone = {
            let mut requests = self.requests.borrow_mut();
            let at = requests.iter().position(|waiting| waiting.request_id == request_id);
            at.map(|at| requests.remove(at))
        };
        self.redraw();
        let said = match gone {
            Some(gone) => tr_f(
                "Your request to join {name} was turned down. Ask a member for a new invite if you still want to join.",
                &[("name", &gone.name)],
            ),
            None => tr("Your request to join was turned down. Ask a member for a new invite if you still want to join."),
        };
        // It stays until closed: the person may be away when the answer comes.
        chat.toasts.add_toast(adw::Toast::builder().title(said).timeout(0).build());
    }

    fn redraw(&self) {
        crate::ui::clear(&self.widget);
        for waiting in self.requests.borrow().iter() {
            let row =
                adw::ActionRow::builder().title(&waiting.name).subtitle(tr("Waiting for an admin to let you in")).use_markup(false).build();
            row.add_prefix(&adw::Spinner::new());
            self.widget.append(&row);
        }
        self.widget.set_visible(!self.requests.borrow().is_empty());
    }
}
