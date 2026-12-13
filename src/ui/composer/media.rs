//! The composer's media: the attach menu, the microphone that records a voice message in place
//! of the send button while the field is empty, each room's voice draft, and pasting photos or
//! files.

use std::rc::Rc;

use buccanet_sdk::{AttachmentDraft, AttachmentKind};
use gtk::gio;
use gtk::prelude::*;

use super::{Composer, Request};
use crate::i18n::tr;
use crate::ui::media::voice::drafts;
use crate::ui::media::voice::record::Recorded;
use crate::ui::media::voice::recorder::{Hooks, Recorder};

/// The attach button's menu, naming the chat's actions.
pub fn attach_button() -> gtk::MenuButton {
    let menu = gio::Menu::new();
    menu.append(Some(&tr("Photos and videos…")), Some("chat.attach-media"));
    menu.append(Some(&tr("Files…")), Some("chat.attach-file"));
    menu.append(Some(&tr("Contact…")), Some("chat.share-contact"));
    let gather = gio::Menu::new();
    gather.append(Some(&tr("Poll…")), Some("chat.new-poll"));
    gather.append(Some(&tr("Event…")), Some("chat.new-event"));
    menu.append_section(None, &gather);
    let attach = gtk::MenuButton::builder()
        .icon_name("mail-attachment-symbolic")
        .tooltip_text(tr("Attach"))
        .valign(gtk::Align::End)
        .menu_model(&menu)
        .css_classes(["flat", "circular", "hit-area"])
        .build();
    attach.set_widget_name("attach");
    attach
}

impl Composer {
    /// The recorder takes the line's place while active, sends what it recorded, and keeps its
    /// preview as the room's draft.
    pub(super) fn wire_media(self: &Rc<Self>, recorder: &Rc<Recorder>) {
        let (active, sending, problem, draft) = (Rc::downgrade(self), Rc::downgrade(self), Rc::downgrade(self), Rc::downgrade(self));
        recorder.connect(Hooks {
            active: Box::new(move |on| {
                if let Some(composer) = active.upgrade() {
                    composer.recorder_active(on);
                }
            }),
            send: Box::new(move |recorded| {
                if let Some(composer) = sending.upgrade() {
                    composer.send_voice(recorded);
                }
            }),
            problem: Box::new(move |text| {
                if let Some(composer) = problem.upgrade() {
                    let _ = composer.requests.try_send(Request::Problem(text));
                }
            }),
            draft: Box::new(move |recorded| {
                if let Some(composer) = draft.upgrade() {
                    composer.set_voice_draft(recorded);
                }
            }),
        });
        let weak = Rc::downgrade(self);
        self.field.connect_paste_clipboard(move |field| {
            let Some(composer) = weak.upgrade() else { return };
            let clipboard = field.clipboard();
            let formats = clipboard.formats();
            let carries_media =
                formats.contains_type(gtk::gdk::FileList::static_type()) || formats.contains_type(gtk::gdk::Texture::static_type());
            if carries_media && !formats.contain_mime_type("text/plain") {
                field.stop_signal_emission_by_name("paste-clipboard");
                let _ = composer.requests.try_send(Request::Paste);
            }
        });
    }

    fn recorder_active(&self, active: bool) {
        if let Some(room_id) = self.room.borrow().clone() {
            let _ = self.requests.try_send(Request::Recording { room_id, active });
        }
        // The microphone stays under the finger: only the field and attach step aside.
        self.attach.set_visible(!active);
        self.emoji.set_visible(!active);
        self.field_area.set_visible(!active);
        self.send.set_visible(!active);
        if !active {
            self.show_mic(self.text().is_empty());
        }
    }

    fn send_voice(&self, recorded: Recorded) {
        let Some(room_id) = self.room.borrow().clone() else { return };
        let draft = AttachmentDraft {
            kind: Some(AttachmentKind::Voice),
            mime: "audio/ogg".into(),
            bytes: recorded.bytes,
            duration_ms: Some(recorded.duration_ms),
            waveform: recorded.waveform,
            ..AttachmentDraft::default()
        };
        let _ = self.requests.try_send(Request::Media { room_id, caption: String::new(), drafts: vec![draft] });
    }

    /// Keeps the preview as the room's draft, or forgets it once sent or deleted.
    fn set_voice_draft(&self, recorded: Option<&Recorded>) {
        let Some(room_id) = self.room.borrow().clone() else { return };
        match recorded {
            Some(recorded) => {
                if let Err(error) = drafts::save(&room_id, recorded) {
                    let _ = self.requests.try_send(Request::Problem(error.to_string()));
                }
            }
            None => drafts::remove(&room_id),
        }
        let _ = self.requests.try_send(Request::RoomsChanged);
    }

    /// Leaving a room, what the recorder holds stays as that room's draft.
    pub(super) fn keep_voice_draft(&self) {
        let Some(room_id) = self.room.borrow().clone() else { return };
        let Some(recorded) = self.recorder.stash() else { return };
        if let Err(error) = drafts::save(&room_id, &recorded) {
            let _ = self.requests.try_send(Request::Problem(error.to_string()));
        }
        let _ = self.requests.try_send(Request::RoomsChanged);
    }

    /// Opening a room, its voice draft shows as a preview.
    pub(super) fn show_voice_draft(&self) {
        let Some(recorded) = self.room.borrow().as_deref().and_then(drafts::load) else { return };
        self.recorder.restore(recorded);
    }

    /// The microphone shows while the field is empty, the send button otherwise, in the same
    /// place and size.
    pub(super) fn show_mic(&self, empty: bool) {
        let recording_allowed = empty && !self.editing();
        let shown: &gtk::Button = if recording_allowed { &self.recorder.mic } else { &self.send };
        self.action.set_visible_child(shown);
    }
}
