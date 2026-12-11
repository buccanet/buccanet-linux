//! Recording a voice message from the composer. Holding the microphone records with a live
//! waveform and a timer; sliding left cancels, sliding up locks. Locked, the recording pauses
//! and resumes, and Stop gives a preview to play before sending or deleting it. A preview is a
//! draft of its room: the composer keeps it while the person reads elsewhere.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

use gtk::glib;
use gtk::prelude::*;

use super::record::{Recorded, Recording};
use crate::i18n::tr;

/// How far a finger or the pointer slides, in pixels, to cancel or to lock.
const CANCEL_SLIDE: f64 = 90.0;
const LOCK_SLIDE: f64 = 70.0;
/// A shorter press is a tap: it records nothing.
const HOLD_MIN: Duration = Duration::from_millis(400);
/// The live waveform's newest bars.
const LIVE_BARS: usize = 48;

/// What a button of the recorder does.
type RecorderAction = fn(&Rc<Recorder>);
/// Given the preview to keep, or None once it is gone.
type OnDraft = Box<dyn Fn(Option<&Recorded>)>;

/// What the composer hears from the recorder.
pub struct Hooks {
    /// Whether the recorder takes the composer's place.
    pub active: Box<dyn Fn(bool)>,
    /// A finished recording to send.
    pub send: Box<dyn Fn(Recorded)>,
    /// What went wrong.
    pub problem: Box<dyn Fn(String)>,
    /// The preview to keep as the room's draft, or None once it is sent or deleted.
    pub draft: OnDraft,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    Idle,
    Holding,
    Locked,
    Paused,
    Preview,
}

pub struct Recorder {
    /// The bar that takes the composer's place while recording or previewing.
    pub bar: gtk::Box,
    pub mic: gtk::Button,
    live: gtk::DrawingArea,
    /// Shows while the microphone records.
    dot: gtk::Image,
    timer: gtk::Label,
    hint: gtk::Label,
    pause: gtk::Button,
    stop: gtk::Button,
    delete: gtk::Button,
    send: gtk::Button,
    play: gtk::Button,
    phase: Cell<Phase>,
    started: Cell<Option<Instant>>,
    recording: RefCell<Option<Recording>>,
    recorded: RefCell<Option<Recorded>>,
    preview: RefCell<Option<gtk::MediaFile>>,
    peaks: Rc<RefCell<Vec<f64>>>,
    hooks: RefCell<Option<Rc<Hooks>>>,
}

fn icon_button(icon: &str, said: &str, name: &str) -> gtk::Button {
    let button =
        gtk::Button::builder().icon_name(icon).tooltip_text(said).valign(gtk::Align::Center).css_classes(["flat", "circular"]).build();
    button.update_property(&[gtk::accessible::Property::Label(said)]);
    button.set_widget_name(name);
    button
}

impl Recorder {
    pub fn new() -> Rc<Self> {
        let mic = gtk::Button::builder()
            .icon_name("audio-input-microphone-symbolic")
            .tooltip_text(tr("Hold to record a voice message"))
            .valign(gtk::Align::End)
            .css_classes(["circular", "suggested-action"])
            .build();
        mic.set_widget_name("mic");
        let live = gtk::DrawingArea::builder().content_height(28).hexpand(true).css_classes(["live-waveform"]).build();
        let timer = gtk::Label::builder().label("0:00").css_classes(["numeric", "recording-timer"]).build();
        let hint = gtk::Label::builder().label(tr("Slide left to cancel, up to lock")).css_classes(["caption", "dim-label"]).build();
        let recorder = Rc::new(Self {
            bar: gtk::Box::builder().css_classes(["recorder"]).hexpand(true).visible(false).build(),
            mic,
            live,
            dot: gtk::Image::builder().icon_name("media-record-symbolic").css_classes(["recording-dot"]).build(),
            timer,
            hint,
            pause: icon_button("media-playback-pause-symbolic", &tr("Pause"), "recording-pause"),
            stop: icon_button("media-playback-stop-symbolic", &tr("Stop and listen"), "recording-stop"),
            delete: icon_button("user-trash-symbolic", &tr("Delete"), "recording-delete"),
            send: icon_button("buccanet-send-symbolic", &tr("Send"), "recording-send"),
            play: icon_button("media-playback-start-symbolic", &tr("Listen"), "recording-play"),
            phase: Cell::new(Phase::Idle),
            started: Cell::new(None),
            recording: RefCell::default(),
            recorded: RefCell::default(),
            preview: RefCell::default(),
            peaks: Rc::default(),
            hooks: RefCell::default(),
        });
        recorder.layout();
        recorder.wire();
        recorder
    }

    pub fn connect(&self, hooks: Hooks) {
        *self.hooks.borrow_mut() = Some(Rc::new(hooks));
    }

    /// The hooks, cloned out so a hook may call back into the recorder.
    fn hooks(&self) -> Option<Rc<Hooks>> {
        self.hooks.borrow().clone()
    }

    /// Ends what is recorded or previewed, for the room the person leaves, and goes idle.
    pub fn stash(&self) -> Option<Recorded> {
        let recorded = match self.recording.take() {
            Some(recording) => recording.finish().ok(),
            None => self.recorded.take(),
        };
        self.reset();
        recorded.filter(|recorded| recorded.duration_ms > 0)
    }

    /// Shows a room's kept draft as a preview.
    pub fn restore(&self, recorded: Recorded) {
        if self.phase.get() == Phase::Idle {
            self.show_preview(recorded);
        }
    }

    fn layout(&self) {
        self.send.add_css_class("suggested-action");
        self.send.remove_css_class("flat");
        for widget in [
            self.delete.upcast_ref::<gtk::Widget>(),
            self.play.upcast_ref(),
            self.dot.upcast_ref(),
            self.timer.upcast_ref(),
            self.live.upcast_ref(),
            self.hint.upcast_ref(),
            self.pause.upcast_ref(),
            self.stop.upcast_ref(),
            self.send.upcast_ref(),
        ] {
            self.bar.append(widget);
        }
        let peaks = self.peaks.clone();
        self.live.set_draw_func(move |area, cairo, width, height| {
            let color = area.color();
            cairo.set_source_rgba(color.red().into(), color.green().into(), color.blue().into(), 0.8);
            let peaks = peaks.borrow();
            let shown: Vec<f64> = peaks.iter().rev().take(LIVE_BARS).rev().copied().collect();
            let step = f64::from(width) / LIVE_BARS as f64;
            for (bar, db) in shown.iter().enumerate() {
                let tall = (10f64.powf(db / 20.0).clamp(0.0, 1.0) * f64::from(height)).max(2.0);
                cairo.rectangle(bar as f64 * step, (f64::from(height) - tall) / 2.0, (step - 1.5).max(1.0), tall);
            }
            let _ = cairo.fill();
        });
    }

    fn wire(self: &Rc<Self>) {
        let drag = gtk::GestureDrag::new();
        let weak = Rc::downgrade(self);
        drag.connect_drag_begin(move |gesture, _, _| {
            // The composer sits in a window handle: the press is the recorder's, not a window move.
            gesture.set_state(gtk::EventSequenceState::Claimed);
            if let Some(recorder) = weak.upgrade() {
                recorder.begin();
            }
        });
        let weak = Rc::downgrade(self);
        drag.connect_drag_update(move |_, x, y| {
            if let Some(recorder) = weak.upgrade().filter(|recorder| recorder.phase.get() == Phase::Holding) {
                if x < -CANCEL_SLIDE {
                    recorder.discard();
                } else if y < -LOCK_SLIDE {
                    recorder.lock();
                }
            }
        });
        let weak = Rc::downgrade(self);
        drag.connect_drag_end(move |_, _, _| {
            if let Some(recorder) = weak.upgrade().filter(|recorder| recorder.phase.get() == Phase::Holding) {
                recorder.release();
            }
        });
        self.mic.add_controller(drag);
        let actions: [(&gtk::Button, RecorderAction); 5] = [
            (&self.pause, Self::toggle_pause),
            (&self.stop, Self::to_preview),
            (&self.delete, Self::discard),
            (&self.send, Self::send_now),
            (&self.play, Self::listen),
        ];
        for (button, action) in actions {
            let weak = Rc::downgrade(self);
            button.connect_clicked(move |_| {
                if let Some(recorder) = weak.upgrade() {
                    action(&recorder);
                }
            });
        }
    }

    fn set_phase(&self, phase: Phase) {
        self.phase.set(phase);
        let recording = matches!(phase, Phase::Holding | Phase::Locked | Phase::Paused);
        self.bar.set_visible(phase != Phase::Idle);
        self.hint.set_visible(phase == Phase::Holding);
        self.pause.set_visible(matches!(phase, Phase::Locked | Phase::Paused));
        self.pause.set_icon_name(if phase == Phase::Paused { "media-record-symbolic" } else { "media-playback-pause-symbolic" });
        self.stop.set_visible(matches!(phase, Phase::Locked | Phase::Paused));
        self.delete.set_visible(matches!(phase, Phase::Locked | Phase::Paused | Phase::Preview));
        self.send.set_visible(matches!(phase, Phase::Locked | Phase::Paused | Phase::Preview));
        self.play.set_visible(phase == Phase::Preview);
        self.live.set_visible(recording || phase == Phase::Preview);
        self.dot.set_visible(recording);
        // Held, the microphone stays under the finger; locked, the bar has its own buttons.
        self.mic.set_visible(matches!(phase, Phase::Idle | Phase::Holding));
        if let Some(hooks) = self.hooks() {
            (hooks.active)(phase != Phase::Idle);
        }
    }

    fn begin(self: &Rc<Self>) {
        if self.phase.get() != Phase::Idle {
            return;
        }
        let path = glib::user_cache_dir().join("buccanet").join(format!("recording-{}.ogg", glib::monotonic_time()));
        let _ = std::fs::create_dir_all(path.parent().expect("a folder"));
        let weak = Rc::downgrade(self);
        let started = Recording::start(path, move |_| {
            if let Some(recorder) = weak.upgrade() {
                recorder.tick();
            }
        });
        match started {
            Ok(recording) => {
                self.peaks.borrow_mut().clear();
                *self.recording.borrow_mut() = Some(recording);
                self.started.set(Some(Instant::now()));
                self.set_phase(Phase::Holding);
            }
            Err(error) => self.problem(error),
        }
    }

    fn tick(&self) {
        let Some(recording) = self.recording.borrow().as_ref().map(|recording| (recording.peaks.borrow().clone(), recording.elapsed_ms()))
        else {
            return;
        };
        *self.peaks.borrow_mut() = recording.0;
        self.timer.set_label(&crate::ui::conversation::duration(recording.1));
        self.live.queue_draw();
    }

    fn lock(&self) {
        self.set_phase(Phase::Locked);
    }

    /// Letting go sends, unless it was a tap.
    fn release(self: &Rc<Self>) {
        let held = self.started.get().is_some_and(|started| started.elapsed() >= HOLD_MIN);
        if held {
            self.send_now();
        } else {
            self.discard();
            self.problem(tr("Hold the microphone to record."));
        }
    }

    fn toggle_pause(self: &Rc<Self>) {
        let paused = self.phase.get() == Phase::Paused;
        {
            let recording = self.recording.borrow();
            let Some(recording) = recording.as_ref() else { return };
            if paused {
                recording.resume();
            } else {
                recording.pause();
            }
        }
        self.set_phase(if paused { Phase::Locked } else { Phase::Paused });
    }

    /// Ends the recording into a preview to listen to.
    fn to_preview(self: &Rc<Self>) {
        let Some(recording) = self.recording.take() else { return };
        match recording.finish() {
            Ok(recorded) => {
                if let Some(hooks) = self.hooks() {
                    (hooks.draft)(Some(&recorded));
                }
                self.show_preview(recorded);
            }
            Err(error) => {
                self.problem(error);
                self.set_phase(Phase::Idle);
            }
        }
    }

    /// The preview of a recording: its whole waveform, its length, and a file to listen to.
    fn show_preview(&self, recorded: Recorded) {
        let path = glib::user_cache_dir().join("buccanet").join("preview.ogg");
        let _ = std::fs::create_dir_all(path.parent().expect("a folder"));
        if std::fs::write(&path, &recorded.bytes).is_ok() {
            *self.preview.borrow_mut() = Some(gtk::MediaFile::for_filename(&path));
        }
        *self.peaks.borrow_mut() = recorded.waveform.iter().map(|bar| 20.0 * (f64::from(*bar) / 255.0).log10()).collect();
        self.timer.set_label(&crate::ui::conversation::duration(recorded.duration_ms));
        self.live.queue_draw();
        *self.recorded.borrow_mut() = Some(recorded);
        self.set_phase(Phase::Preview);
    }

    fn listen(self: &Rc<Self>) {
        if let Some(media) = self.preview.borrow().as_ref() {
            if media.is_playing() {
                media.pause();
            } else {
                media.seek(0);
                media.play();
            }
        }
    }

    fn send_now(self: &Rc<Self>) {
        let recorded = match self.recording.take() {
            Some(recording) => recording.finish(),
            None => self.recorded.take().ok_or_else(|| "nothing recorded".to_string()),
        };
        self.reset();
        let Some(hooks) = self.hooks() else { return };
        (hooks.draft)(None);
        match recorded {
            Ok(recorded) if recorded.duration_ms > 0 => (hooks.send)(recorded),
            Ok(_) => {}
            Err(error) => (hooks.problem)(error),
        }
    }

    fn discard(self: &Rc<Self>) {
        if let Some(recording) = self.recording.take() {
            recording.cancel();
        }
        self.recorded.take();
        self.reset();
        if let Some(hooks) = self.hooks() {
            (hooks.draft)(None);
        }
    }

    fn reset(&self) {
        if let Some(media) = self.preview.take() {
            media.pause();
        }
        self.started.set(None);
        self.peaks.borrow_mut().clear();
        self.timer.set_label("0:00");
        self.set_phase(Phase::Idle);
    }

    fn problem(&self, text: String) {
        if let Some(hooks) = self.hooks() {
            (hooks.problem)(text);
        }
    }
}
