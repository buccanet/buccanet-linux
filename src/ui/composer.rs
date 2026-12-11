//! The composer: a field that grows with its text up to a height and then scrolls, with a draft
//! per room. Enter sends and Shift+Enter starts a new line; Enter while an input method
//! composes belongs to the input method. The field is only written when the room changes or a
//! text leaves, so the cursor and the selection survive everything else.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Duration;

use gtk::prelude::*;
use gtk::{gdk, glib};

use crate::i18n::tr;

/// The tallest the field grows, in pixels, before its text scrolls.
const FIELD_MAX_HEIGHT: i32 = 160;
/// How long typing pauses before the draft is kept.
const DRAFT_PAUSE: Duration = Duration::from_millis(400);

/// What the composer asks of the app.
pub enum Request {
    /// Keep this draft for the room; a blank one clears it.
    Draft { room_id: String, text: String },
    /// Send this text to the room.
    Send { room_id: String, text: String },
    /// The person types in the room, or stopped.
    Typing { room_id: String, active: bool },
}

pub struct Composer {
    pub widget: gtk::Box,
    field: gtk::TextView,
    placeholder: gtk::Label,
    send: gtk::Button,
    room: RefCell<Option<String>>,
    /// This session's drafts by room, ahead of what the SDK has stored.
    drafts: RefCell<HashMap<String, String>>,
    /// An input method holds text that is not committed yet.
    composing: Cell<bool>,
    /// The app writes the field itself: no draft, no typing.
    writing: Cell<bool>,
    pause: RefCell<Option<glib::SourceId>>,
    requests: async_channel::Sender<Request>,
}

impl Composer {
    pub fn new(requests: async_channel::Sender<Request>) -> Rc<Self> {
        let field = gtk::TextView::builder().wrap_mode(gtk::WrapMode::WordChar).accepts_tab(false).build();
        field.set_widget_name("composer");
        let placeholder = gtk::Label::builder()
            .halign(gtk::Align::Start)
            .valign(gtk::Align::Start)
            .can_target(false)
            .ellipsize(gtk::pango::EllipsizeMode::End)
            .css_classes(["dim-label", "composer-placeholder"])
            .build();
        let send = gtk::Button::builder()
            .icon_name("buccanet-send-symbolic")
            .tooltip_text(tr("Send"))
            .valign(gtk::Align::End)
            .sensitive(false)
            .css_classes(["suggested-action", "circular"])
            .build();
        send.set_widget_name("send");
        let widget = gtk::Box::builder().css_classes(["composer"]).visible(false).build();
        widget.append(&field_area(&field, &placeholder));
        widget.append(&send);
        let composer = Rc::new(Self {
            widget,
            field,
            placeholder,
            send,
            room: RefCell::new(None),
            drafts: RefCell::new(HashMap::new()),
            composing: Cell::new(false),
            writing: Cell::new(false),
            pause: RefCell::new(None),
            requests,
        });
        composer.wire();
        composer
    }

    fn wire(self: &Rc<Self>) {
        self.field
            .buffer()
            .bind_property("text", &self.placeholder, "visible")
            .transform_to(|_, text: String| Some(text.is_empty()))
            .sync_create()
            .build();
        let weak = Rc::downgrade(self);
        self.field.buffer().connect_changed(move |_| {
            if let Some(composer) = weak.upgrade() {
                composer.changed();
            }
        });
        let weak = Rc::downgrade(self);
        self.field.connect_preedit_changed(move |_, preedit| {
            if let Some(composer) = weak.upgrade() {
                composer.composing.set(!preedit.is_empty());
            }
        });
        let weak = Rc::downgrade(self);
        self.send.connect_clicked(move |_| {
            if let Some(composer) = weak.upgrade() {
                composer.submit();
            }
        });
        self.field.add_controller(self.enter_sends());
    }

    /// Enter sends, before the field turns it into a new line; Shift+Enter is a new line.
    fn enter_sends(self: &Rc<Self>) -> gtk::EventControllerKey {
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        let weak = Rc::downgrade(self);
        keys.connect_key_pressed(move |_, key, _, modifiers| {
            let enter = matches!(key, gdk::Key::Return | gdk::Key::KP_Enter | gdk::Key::ISO_Enter);
            let Some(composer) = weak.upgrade() else { return glib::Propagation::Proceed };
            if !enter || modifiers.contains(gdk::ModifierType::SHIFT_MASK) || composer.composing.get() {
                return glib::Propagation::Proceed;
            }
            composer.submit();
            glib::Propagation::Stop
        });
        keys
    }

    fn text(&self) -> String {
        let buffer = self.field.buffer();
        buffer.text(&buffer.start_iter(), &buffer.end_iter(), false).to_string()
    }

    fn changed(self: &Rc<Self>) {
        let text = self.text();
        self.send.set_sensitive(!text.trim().is_empty());
        let Some(room_id) = self.room.borrow().clone() else { return };
        if self.writing.get() {
            return;
        }
        self.drafts.borrow_mut().insert(room_id.clone(), text.clone());
        let _ = self.requests.try_send(Request::Typing { room_id: room_id.clone(), active: !text.is_empty() });
        if let Some(pending) = self.pause.take() {
            pending.remove();
        }
        let weak = Rc::downgrade(self);
        let source = glib::timeout_add_local_once(DRAFT_PAUSE, move || {
            if let Some(composer) = weak.upgrade() {
                composer.pause.replace(None);
                let _ = composer.requests.try_send(Request::Draft { room_id, text });
            }
        });
        self.pause.replace(Some(source));
    }

    /// Keeps the open room's draft now rather than after the pause.
    fn keep_draft(&self) {
        let Some(pending) = self.pause.take() else { return };
        pending.remove();
        if let Some(room_id) = self.room.borrow().clone() {
            let _ = self.requests.try_send(Request::Draft { room_id, text: self.text() });
        }
    }

    /// Names where the text goes, in the empty field and for screen readers.
    pub fn set_placeholder(&self, placeholder: &str) {
        self.placeholder.set_label(placeholder);
        self.field.update_property(&[gtk::accessible::Property::Label(placeholder)]);
    }

    /// Moves to another room: the draft of the room left is kept, the new room's comes back.
    pub fn switch_to(&self, room_id: Option<&str>, stored_draft: Option<&str>) {
        if self.room.borrow().as_deref() == room_id {
            return;
        }
        self.keep_draft();
        *self.room.borrow_mut() = room_id.map(str::to_string);
        let draft = room_id.and_then(|id| self.drafts.borrow().get(id).cloned()).or(stored_draft.map(str::to_string));
        self.write(&draft.unwrap_or_default());
        self.widget.set_visible(room_id.is_some());
    }

    fn write(&self, text: &str) {
        self.writing.set(true);
        self.field.buffer().set_text(text);
        self.writing.set(false);
    }

    /// Sends the text as written; a blank text sends nothing. The field empties at once.
    fn submit(&self) {
        let text = self.text();
        let Some(room_id) = self.room.borrow().clone() else { return };
        if text.trim().is_empty() {
            return;
        }
        if let Some(pending) = self.pause.take() {
            pending.remove();
        }
        self.drafts.borrow_mut().remove(&room_id);
        self.write("");
        let _ = self.requests.try_send(Request::Typing { room_id: room_id.clone(), active: false });
        let _ = self.requests.try_send(Request::Send { room_id, text });
    }

    /// A text that could not be queued comes back to its room's field, above anything the
    /// person wrote since.
    pub fn give_back(&self, room_id: &str, text: &str) {
        if self.room.borrow().as_deref() != Some(room_id) {
            let mut drafts = self.drafts.borrow_mut();
            let draft = drafts.entry(room_id.to_string()).or_default();
            *draft = if draft.is_empty() { text.to_string() } else { format!("{text}\n{draft}") };
            return;
        }
        let current = self.text();
        let restored = if current.is_empty() { text.to_string() } else { format!("{text}\n{current}") };
        self.field.buffer().set_text(&restored);
    }

    pub fn focus(&self) {
        self.field.grab_focus();
    }
}

/// The field that grows with its text up to a height, then scrolls, under its placeholder.
fn field_area(field: &gtk::TextView, placeholder: &gtk::Label) -> gtk::Overlay {
    let scroller = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        // No scrollbar to reserve height for: the field is one line tall until the text grows.
        .vscrollbar_policy(gtk::PolicyType::External)
        .propagate_natural_height(true)
        .max_content_height(FIELD_MAX_HEIGHT)
        .child(field)
        .build();
    let area = gtk::Overlay::builder().hexpand(true).child(&scroller).css_classes(["composer-field"]).build();
    area.add_overlay(placeholder);
    area
}
