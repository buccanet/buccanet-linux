//! The composer: a field that grows with its text up to a height and then scrolls, with a draft
//! per room. Enter sends and Shift+Enter starts a new line; Enter while an input method
//! composes belongs to the input method. The field is only written when the room changes, a
//! text leaves, or a reply or an edit starts, so the cursor and the selection survive
//! everything else. `context` holds the reply and edit banner, `mentions` the member picker.

mod context;
mod link_card;
mod media;
mod mentions;

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Duration;

use buccanet_sdk::{AttachmentDraft, ChatMessage, LinkPreview};
use gtk::prelude::*;
use gtk::{gdk, glib};

use crate::i18n::tr;
use crate::ui::media::voice::recorder::Recorder;
pub use context::Context;

/// How long the microphone and the send button take to trade places, in milliseconds.
const ACTION_CROSSFADE_MS: u32 = 120;
/// How long typing pauses before the draft is kept.
const DRAFT_PAUSE: Duration = Duration::from_millis(400);

/// What the composer asks of the app.
pub enum Request {
    /// Keep this draft for the room; a blank one clears it.
    Draft { room_id: String, text: String },
    /// Send this text to the room, as a reply when `reply_to` names a message, with the
    /// preview of its first link when one was made.
    Send { room_id: String, text: String, reply_to: Option<String>, preview: Option<LinkPreview> },
    /// Give a message of the person this text.
    Edit { room_id: String, message_id: String, text: String },
    /// The person types in the room, or stopped.
    Typing { room_id: String, active: bool },
    /// Send these attachments to the room, with a caption.
    Media { room_id: String, caption: String, drafts: Vec<AttachmentDraft> },
    /// The clipboard holds photos or files to send.
    Paste,
    /// A voice draft came or went: the room list shows it.
    RoomsChanged,
    /// Something to tell the person.
    Problem(String),
}

pub struct Composer {
    pub widget: gtk::Box,
    /// Takes the composer's place where only admins write.
    notice: gtk::Label,
    field: gtk::TextView,
    placeholder: gtk::Label,
    send: gtk::Button,
    /// The microphone or the send button, in one place, crossfading as the field fills.
    action: gtk::Stack,
    /// The attach button, the field, and the microphone or the send button.
    line: gtk::Box,
    /// What the recorder takes the place of while it records.
    attach: gtk::MenuButton,
    field_area: gtk::Overlay,
    recorder: Rc<Recorder>,
    banner: context::Banner,
    link_card: Rc<link_card::LinkCard>,
    picker: mentions::Picker,
    room: RefCell<Option<String>>,
    /// This session's drafts by room, ahead of what the SDK has stored.
    drafts: RefCell<HashMap<String, String>>,
    contexts: RefCell<HashMap<String, Context>>,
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
        let placeholder = placeholder_label();
        let field_area = context::field_area(&field, &placeholder);
        let picker = mentions::Picker::new(&field);
        let recorder = Recorder::new();
        let composer = Rc::new(Self {
            widget: gtk::Box::builder().orientation(gtk::Orientation::Vertical).css_classes(["composer"]).visible(false).build(),
            notice: gtk::Label::builder().wrap(true).visible(false).css_classes(["dim-label", "composer-notice"]).build(),
            field,
            placeholder,
            send: send_button(),
            action: gtk::Stack::builder()
                .transition_type(gtk::StackTransitionType::Crossfade)
                .transition_duration(ACTION_CROSSFADE_MS)
                .valign(gtk::Align::End)
                .build(),
            line: gtk::Box::builder().css_classes(["composer-line"]).build(),
            attach: media::attach_button(),
            field_area,
            recorder: recorder.clone(),
            banner: context::Banner::new(),
            link_card: link_card::LinkCard::new(crate::ui::settings::load().link_previews),
            picker,
            room: RefCell::new(None),
            drafts: RefCell::new(HashMap::new()),
            contexts: RefCell::new(HashMap::new()),
            composing: Cell::new(false),
            writing: Cell::new(false),
            pause: RefCell::new(None),
            requests,
        });
        composer.layout();
        composer.wire();
        composer.wire_media(&recorder);
        composer.show_mic(true);
        composer
    }

    /// The line holds attach, the field, the recorder and send; above it the link card and the
    /// reply or edit banner, below it the notice for rooms where only admins write.
    fn layout(&self) {
        self.line.append(&self.attach);
        self.line.append(&self.field_area);
        self.line.append(&self.recorder.bar);
        self.action.add_child(&self.recorder.mic);
        self.action.add_child(&self.send);
        self.line.append(&self.action);
        self.widget.append(&self.link_card.widget);
        self.widget.append(&self.banner.widget);
        self.widget.append(&self.line);
        self.widget.append(&self.notice);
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
        let weak = Rc::downgrade(self);
        self.banner.close.connect_clicked(move |_| {
            if let Some(composer) = weak.upgrade() {
                composer.drop_context();
            }
        });
        let weak = Rc::downgrade(self);
        self.picker.connect_pick(move |name| {
            if let Some(composer) = weak.upgrade() {
                composer.insert_mention(&name);
            }
        });
        self.field.add_controller(self.keys());
    }

    /// Enter sends, before the field turns it into a new line; Shift+Enter is a new line. While
    /// the member picker is open, its keys come first; Escape ends a reply or an edit.
    fn keys(self: &Rc<Self>) -> gtk::EventControllerKey {
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        let weak = Rc::downgrade(self);
        keys.connect_key_pressed(move |_, key, _, modifiers| {
            let Some(composer) = weak.upgrade() else { return glib::Propagation::Proceed };
            if composer.picker.is_open() && composer.picker_key(key) {
                return glib::Propagation::Stop;
            }
            if key == gdk::Key::Escape && composer.current_context().is_some() {
                composer.drop_context();
                return glib::Propagation::Stop;
            }
            let enter = matches!(key, gdk::Key::Return | gdk::Key::KP_Enter | gdk::Key::ISO_Enter);
            if !enter || modifiers.contains(gdk::ModifierType::SHIFT_MASK) || composer.composing.get() {
                return glib::Propagation::Proceed;
            }
            composer.submit();
            glib::Propagation::Stop
        });
        keys
    }

    pub(super) fn text(&self) -> String {
        let buffer = self.field.buffer();
        buffer.text(&buffer.start_iter(), &buffer.end_iter(), false).to_string()
    }

    fn current_context(&self) -> Option<Context> {
        let room = self.room.borrow().clone()?;
        self.contexts.borrow().get(&room).cloned()
    }

    fn editing(&self) -> bool {
        matches!(self.current_context(), Some(Context::Edit { .. }))
    }

    fn changed(self: &Rc<Self>) {
        let text = self.text();
        self.send.set_sensitive(!text.trim().is_empty());
        self.show_mic(text.is_empty());
        self.follow_mention();
        self.link_card.follow(&text);
        let Some(room_id) = self.room.borrow().clone() else { return };
        // An edit's text is no draft, and writing it is no typing.
        if self.writing.get() || self.editing() {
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
        self.keep_voice_draft();
        self.picker.close();
        *self.room.borrow_mut() = room_id.map(str::to_string);
        self.show_voice_draft();
        let context = self.current_context();
        let draft = match &context {
            Some(Context::Edit { .. }) => None,
            _ => room_id.and_then(|id| self.drafts.borrow().get(id).cloned()).or(stored_draft.map(str::to_string)),
        };
        if context.is_none() || draft.is_some() {
            self.write(&draft.unwrap_or_default());
        }
        self.banner.show(context.as_ref());
        self.widget.set_visible(room_id.is_some());
    }

    fn write(&self, text: &str) {
        self.writing.set(true);
        self.field.buffer().set_text(text);
        self.writing.set(false);
    }

    /// Quotes a message above the field; the next text answers it.
    pub fn start_reply(&self, message: &ChatMessage) {
        let Some(room) = self.room.borrow().clone() else { return };
        if self.editing() {
            self.drop_context();
        }
        let context = Context::reply(message);
        self.banner.show(Some(&context));
        self.contexts.borrow_mut().insert(room, context);
        self.focus();
    }

    /// Puts a message's text in the field to change it; what the field held comes back after.
    pub fn start_edit(&self, message_id: &str, text: &str) {
        let Some(room) = self.room.borrow().clone() else { return };
        let before = match self.current_context() {
            Some(Context::Edit { before, .. }) => before,
            _ => self.text(),
        };
        let context = Context::Edit { message_id: message_id.to_string(), before };
        self.banner.show(Some(&context));
        self.contexts.borrow_mut().insert(room, context);
        self.write(text);
        self.focus();
    }

    /// Takes the reply quote away, or cancels the edit and gives back what the field held.
    fn drop_context(&self) {
        let Some(room) = self.room.borrow().clone() else { return };
        let dropped = self.contexts.borrow_mut().remove(&room);
        if let Some(Context::Edit { before, .. }) = dropped {
            self.write(&before);
        }
        self.banner.show(None);
    }

    /// Sends the text as written, or saves the edit; a blank text sends nothing. The field
    /// empties at once.
    fn submit(&self) {
        let text = self.text();
        let Some(room_id) = self.room.borrow().clone() else { return };
        if text.trim().is_empty() {
            return;
        }
        if let Some(pending) = self.pause.take() {
            pending.remove();
        }
        // Before the field empties, which lets the card go.
        let preview = self.link_card.take_for(&text);
        let context = self.contexts.borrow_mut().remove(&room_id);
        self.banner.show(None);
        self.picker.close();
        if let Some(Context::Edit { message_id, before }) = context {
            self.write(&before);
            let _ = self.requests.try_send(Request::Edit { room_id, message_id, text });
            return;
        }
        self.drafts.borrow_mut().remove(&room_id);
        self.write("");
        let reply_to = match context {
            Some(Context::Reply { message_id, .. }) => Some(message_id),
            _ => None,
        };
        let _ = self.requests.try_send(Request::Typing { room_id: room_id.clone(), active: false });
        let _ = self.requests.try_send(Request::Send { room_id, text, reply_to, preview });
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

    /// Where only admins write, a notice takes the field's place; reactions and votes still work.
    pub fn set_may_write(&self, may_write: bool) {
        self.line.set_visible(may_write);
        self.banner.widget.set_visible(may_write);
        self.notice.set_label(&tr("Only admins can send messages"));
        self.notice.set_visible(!may_write);
    }

    /// Whether the first link of a text gets a preview, as the person chose.
    pub fn set_link_previews(&self, allowed: bool) {
        self.link_card.allowed.set(allowed);
    }

    /// The room the composer writes to now.
    pub fn room(&self) -> Option<String> {
        self.room.borrow().clone()
    }

    pub fn focus(&self) {
        self.field.grab_focus();
    }
}

fn placeholder_label() -> gtk::Label {
    gtk::Label::builder()
        .halign(gtk::Align::Start)
        .valign(gtk::Align::Start)
        .can_target(false)
        .ellipsize(gtk::pango::EllipsizeMode::End)
        .css_classes(["dim-label", "composer-placeholder"])
        .build()
}

fn send_button() -> gtk::Button {
    let send = gtk::Button::builder()
        .icon_name("buccanet-send-symbolic")
        .tooltip_text(tr("Send"))
        .valign(gtk::Align::End)
        .sensitive(false)
        .css_classes(["suggested-action", "circular"])
        .build();
    send.set_widget_name("send");
    send
}
