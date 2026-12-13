//! The one voice player of the app, through GStreamer's playbin with scaletempo, so faster
//! speeds keep the voice's pitch. It goes on when the person leaves the room, in a small bar
//! with pause and stop, and plays the next voice message of the room when one ends.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use buccanet_sdk::ChatMessage;
use gst::prelude::*;
use gtk::glib;
use gtk::prelude::*;

use super::{Playing, VoiceState};
use crate::i18n::tr_f;
use crate::session::on_runtime;
use crate::ui::chat::Chat;
use crate::ui::plain_toast;

/// How often the position is read while playing.
const TICK: Duration = Duration::from_millis(100);

pub struct Player {
    playbin: Option<gst::Element>,
    state: Rc<VoiceState>,
    now: RefCell<Option<ChatMessage>>,
    tick: RefCell<Option<glib::SourceId>>,
    watch: RefCell<Option<gst::bus::BusWatchGuard>>,
    /// The small bar that shows a voice message playing outside its room.
    pub bar: gtk::Revealer,
    title: gtk::Label,
    pause: gtk::Button,
    stop: gtk::Button,
}

impl Player {
    pub fn new(state: Rc<VoiceState>) -> Rc<Self> {
        let playbin = gst::ElementFactory::make("playbin").build().ok();
        if let (Some(playbin), Ok(tempo)) = (&playbin, gst::ElementFactory::make("scaletempo").build()) {
            playbin.set_property("audio-filter", &tempo);
        }
        let title = gtk::Label::builder()
            .hexpand(true)
            .xalign(0.0)
            .ellipsize(gtk::pango::EllipsizeMode::End)
            .css_classes(["caption-heading"])
            .build();
        let pause = gtk::Button::builder().icon_name("media-playback-pause-symbolic").css_classes(["flat", "circular", "hit-area"]).build();
        let stop = gtk::Button::builder().icon_name("window-close-symbolic").css_classes(["flat", "circular", "hit-area"]).build();
        let line = gtk::Box::builder().css_classes(["mini-player"]).build();
        line.append(&gtk::Image::from_icon_name("audio-input-microphone-symbolic"));
        line.append(&title);
        line.append(&pause);
        line.append(&stop);
        let bar = gtk::Revealer::builder().transition_type(gtk::RevealerTransitionType::SlideDown).child(&line).build();
        bar.set_widget_name("mini-player");
        Rc::new(Self {
            playbin,
            state,
            now: RefCell::default(),
            tick: RefCell::default(),
            watch: RefCell::default(),
            bar,
            title,
            pause,
            stop,
        })
    }

    pub fn connect(self: &Rc<Self>, chat: &Rc<Chat>) {
        let weak = Rc::downgrade(chat);
        self.pause.connect_clicked(move |_| {
            if let Some(chat) = weak.upgrade() {
                let now = chat.player.now.borrow().clone();
                if let Some(message) = now {
                    let index = chat.player.state.current.borrow().as_ref().map_or(0, |playing| playing.index);
                    chat.player.toggle(&chat, &message, index);
                }
            }
        });
        let weak = Rc::downgrade(self);
        self.stop.connect_clicked(move |_| {
            if let Some(player) = weak.upgrade() {
                player.stop();
            }
        });
        if let Some(bus) = self.playbin.as_ref().and_then(gst::Element::bus) {
            let weak = Rc::downgrade(chat);
            let watch = bus.add_watch_local(move |_, message| {
                if let (gst::MessageView::Eos(_), Some(chat)) = (message.view(), weak.upgrade()) {
                    chat.player.ended(&chat);
                }
                glib::ControlFlow::Continue
            });
            *self.watch.borrow_mut() = watch.ok();
        }
    }

    /// Plays a voice message, or pauses and resumes the one playing.
    pub fn toggle(self: &Rc<Self>, chat: &Rc<Chat>, message: &ChatMessage, index: usize) {
        let Some(playbin) = &self.playbin else {
            chat.toasts.add_toast(plain_toast("GStreamer playbin is missing"));
            return;
        };
        if let Some(playing) = self.state.of(&message.id, index) {
            let next = if playing.playing { gst::State::Paused } else { gst::State::Playing };
            let _ = playbin.set_state(next);
            self.set_current(Some(Playing { playing: !playing.playing, ..playing }), chat);
            return;
        }
        self.load(chat, message.clone(), index);
    }

    fn load(self: &Rc<Self>, chat: &Rc<Chat>, message: ChatMessage, index: usize) {
        let Some(attachment) = message.attachments.get(index).cloned() else { return };
        let (player, chat, client) = (self.clone(), chat.clone(), chat.client.clone());
        glib::spawn_future_local(async move {
            let id = attachment.id.clone();
            let Some(bytes) = on_runtime(async move { client.media(&id).await }).await else { return };
            let path = glib::user_cache_dir().join("buccanet").join(format!("voice-{}.ogg", attachment.id));
            let written = std::fs::create_dir_all(path.parent().expect("a folder")).and_then(|()| std::fs::write(&path, bytes));
            let (Ok(()), Some(playbin), Ok(uri)) = (written, &player.playbin, glib::filename_to_uri(&path, None)) else { return };
            let _ = playbin.set_state(gst::State::Null);
            playbin.set_property("uri", uri.as_str());
            let _ = playbin.set_state(gst::State::Playing);
            *player.now.borrow_mut() = Some(message.clone());
            player.set_current(Some(Playing { message_id: message.id.clone(), index, fraction: 0.0, playing: true }), &chat);
            player.apply_speed();
            player.follow_position(&chat);
        });
    }

    fn set_current(&self, playing: Option<Playing>, chat: &Chat) {
        let icon = if playing.as_ref().is_some_and(|playing| playing.playing) {
            "media-playback-pause-symbolic"
        } else {
            "media-playback-start-symbolic"
        };
        self.pause.set_icon_name(icon);
        *self.state.current.borrow_mut() = playing;
        self.state.redraw();
        self.show_bar(chat);
    }

    /// The bar shows while a voice message of another room plays.
    pub fn show_bar(&self, chat: &Chat) {
        let now = self.now.borrow().clone();
        let elsewhere = now
            .as_ref()
            .filter(|message| self.state.current.borrow().is_some() && chat.selected.borrow().as_deref() != Some(message.room_id.as_str()));
        if let Some(message) = elsewhere {
            self.title.set_label(&tr_f("Voice message from {name}", &[("name", &message.author_name)]));
        }
        self.bar.set_reveal_child(elsewhere.is_some());
    }

    fn follow_position(self: &Rc<Self>, chat: &Rc<Chat>) {
        if let Some(tick) = self.tick.take() {
            tick.remove();
        }
        let (player, chat) = (Rc::downgrade(self), Rc::downgrade(chat));
        let tick = glib::timeout_add_local(TICK, move || {
            let (Some(player), Some(chat)) = (player.upgrade(), chat.upgrade()) else { return glib::ControlFlow::Break };
            let Some(playbin) = &player.playbin else { return glib::ControlFlow::Break };
            let (position, length) = (playbin.query_position::<gst::ClockTime>(), playbin.query_duration::<gst::ClockTime>());
            let current = player.state.current.borrow().clone();
            match (current, position, length) {
                (Some(playing), Some(position), Some(length)) if length.mseconds() > 0 => {
                    let fraction = position.mseconds() as f64 / length.mseconds() as f64;
                    player.set_current(Some(Playing { fraction, ..playing }), &chat);
                    glib::ControlFlow::Continue
                }
                (Some(_), _, _) => glib::ControlFlow::Continue,
                (None, _, _) => {
                    player.tick.replace(None);
                    glib::ControlFlow::Break
                }
            }
        });
        *self.tick.borrow_mut() = Some(tick);
    }

    /// A voice message ended: the next one of the room plays, or playback stops.
    fn ended(self: &Rc<Self>, chat: &Rc<Chat>) {
        let now = self.now.borrow().clone();
        let index = self.state.current.borrow().as_ref().map_or(0, |playing| playing.index);
        let next = now.and_then(|message| chat.conversation.voice_after(&message.id, index));
        match next {
            Some((message, index)) => self.load(chat, message, index),
            None => self.stop(),
        }
    }

    pub fn stop(&self) {
        if let Some(playbin) = &self.playbin {
            let _ = playbin.set_state(gst::State::Null);
        }
        self.now.replace(None);
        *self.state.current.borrow_mut() = None;
        self.state.redraw();
        self.bar.set_reveal_child(false);
    }

    /// Moves the playing voice message to a share of its length.
    pub fn seek(&self, message_id: &str, index: usize, fraction: f64) {
        let (Some(playbin), Some(_)) = (&self.playbin, self.state.of(message_id, index)) else { return };
        let Some(length) = playbin.query_duration::<gst::ClockTime>() else { return };
        let at = gst::ClockTime::from_mseconds((length.mseconds() as f64 * fraction.clamp(0.0, 1.0)) as u64);
        let _ = playbin.seek(
            self.state.speed(),
            gst::SeekFlags::FLUSH | gst::SeekFlags::ACCURATE,
            gst::SeekType::Set,
            at,
            gst::SeekType::None,
            gst::ClockTime::NONE,
        );
    }

    /// 1x, 1.5x, 2x, then 1x again.
    pub fn next_speed(&self) {
        self.state.speed.set((self.state.speed.get() + 1) % super::SPEEDS.len());
        self.apply_speed();
        self.state.redraw();
    }

    fn apply_speed(&self) {
        let Some(playbin) = &self.playbin else { return };
        let Some(position) = playbin.query_position::<gst::ClockTime>() else { return };
        let _ = playbin.seek(
            self.state.speed(),
            gst::SeekFlags::FLUSH | gst::SeekFlags::ACCURATE,
            gst::SeekType::Set,
            position,
            gst::SeekType::None,
            gst::ClockTime::NONE,
        );
    }
}
