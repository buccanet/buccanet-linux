//! The composer's media: the attach menu, the microphone that records a voice message in place
//! of the send button while the field is empty, and pasting photos or files.

use std::rc::Rc;

use buccanet_sdk::{AttachmentDraft, AttachmentKind};
use gtk::gio;
use gtk::prelude::*;

use super::{Composer, Request};
use crate::i18n::tr;
use crate::ui::media::voice::recorder::Recorder;

/// The attach button's menu, naming the chat's actions.
pub fn attach_button() -> gtk::MenuButton {
    let menu = gio::Menu::new();
    menu.append(Some(&tr("Photos and videos…")), Some("chat.attach-media"));
    menu.append(Some(&tr("Files…")), Some("chat.attach-file"));
    let gather = gio::Menu::new();
    gather.append(Some(&tr("Poll…")), Some("chat.new-poll"));
    gather.append(Some(&tr("Event…")), Some("chat.new-event"));
    menu.append_section(None, &gather);
    let attach = gtk::MenuButton::builder()
        .icon_name("mail-attachment-symbolic")
        .tooltip_text(tr("Attach"))
        .valign(gtk::Align::End)
        .menu_model(&menu)
        .css_classes(["flat", "circular"])
        .build();
    attach.set_widget_name("attach");
    attach
}

impl Composer {
    /// The recorder takes the line's place while active, and sends what it recorded.
    pub(super) fn wire_media(self: &Rc<Self>, recorder: &Rc<Recorder>) {
        let weak = Rc::downgrade(self);
        let sending = Rc::downgrade(self);
        let problem = Rc::downgrade(self);
        recorder.connect(
            move |active| {
                if let Some(composer) = weak.upgrade() {
                    // The microphone stays under the finger: only the field and attach step aside.
                    composer.attach.set_visible(!active);
                    composer.field_area.set_visible(!active);
                    composer.send.set_visible(false);
                    if !active {
                        composer.show_mic(composer.text().is_empty());
                    }
                }
            },
            move |recorded| {
                let Some(composer) = sending.upgrade() else { return };
                let Some(room_id) = composer.room.borrow().clone() else { return };
                let draft = AttachmentDraft {
                    kind: Some(AttachmentKind::Voice),
                    mime: "audio/ogg".into(),
                    bytes: recorded.bytes,
                    duration_ms: Some(recorded.duration_ms),
                    waveform: recorded.waveform,
                    ..AttachmentDraft::default()
                };
                let _ = composer.requests.try_send(Request::Media { room_id, caption: String::new(), drafts: vec![draft] });
            },
            move |text| {
                if let Some(composer) = problem.upgrade() {
                    let _ = composer.requests.try_send(Request::Problem(text));
                }
            },
        );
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

    /// The microphone shows while the field is empty, the send button otherwise.
    pub(super) fn show_mic(&self, empty: bool) {
        let recording_allowed = empty && !self.editing();
        self.recorder.mic.set_visible(recording_allowed);
        self.send.set_visible(!recording_allowed);
    }
}
