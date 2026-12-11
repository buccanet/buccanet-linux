//! Voice messages: recording with a live waveform, a bubble with a waveform that fills as it
//! plays, and one player for the app that goes on outside the room and plays consecutive voice
//! messages in a row.

pub mod bubble;
pub mod drafts;
pub mod player;
pub mod record;
pub mod recorder;

use std::cell::{Cell, RefCell};

use gtk::glib;
use gtk::prelude::*;

/// The playback speeds offered, in turn.
pub const SPEEDS: [f64; 3] = [1.0, 1.5, 2.0];
/// The bars a waveform holds, as the SDK accepts it.
pub const WAVEFORM_BARS: usize = 64;

/// The voice message playing, as the bubbles draw it.
#[derive(Debug, Clone, PartialEq)]
pub struct Playing {
    pub message_id: String,
    pub index: usize,
    /// How far it got, as a share of its length.
    pub fraction: f64,
    pub playing: bool,
}

/// The widgets of one voice bubble, kept up to date while it plays.
pub struct Watched {
    pub message_id: String,
    pub index: usize,
    pub length_ms: u64,
    pub waveform: glib::WeakRef<gtk::DrawingArea>,
    pub play: glib::WeakRef<gtk::Button>,
    pub time: glib::WeakRef<gtk::Label>,
    pub speed: glib::WeakRef<gtk::Button>,
}

#[derive(Default)]
pub struct VoiceState {
    pub current: RefCell<Option<Playing>>,
    /// An index into `SPEEDS`.
    pub speed: Cell<usize>,
    watched: RefCell<Vec<Watched>>,
}

impl VoiceState {
    /// Where a voice message is, if it is the one playing.
    pub fn of(&self, message_id: &str, index: usize) -> Option<Playing> {
        self.current.borrow().clone().filter(|playing| playing.message_id == message_id && playing.index == index)
    }

    pub fn speed(&self) -> f64 {
        SPEEDS[self.speed.get() % SPEEDS.len()]
    }

    /// A bubble to keep up to date as playback moves.
    pub fn watch(&self, watched: Watched) {
        let mut all = self.watched.borrow_mut();
        all.retain(|kept| kept.waveform.upgrade().is_some());
        all.push(watched);
        drop(all);
        self.redraw();
    }

    /// Draws every watched bubble again: the waveform's fill, the play icon, the time and speed.
    pub fn redraw(&self) {
        for watched in self.watched.borrow().iter() {
            let playing = self.of(&watched.message_id, watched.index);
            if let Some(area) = watched.waveform.upgrade() {
                area.queue_draw();
            }
            if let Some(play) = watched.play.upgrade() {
                let on = playing.as_ref().is_some_and(|playing| playing.playing);
                play.set_icon_name(if on { "media-playback-pause-symbolic" } else { "media-playback-start-symbolic" });
            }
            if let Some(time) = watched.time.upgrade() {
                let shown = playing.as_ref().map_or(watched.length_ms, |playing| (playing.fraction * watched.length_ms as f64) as u64);
                time.set_label(&crate::ui::conversation::duration(shown));
            }
            if let Some(speed) = watched.speed.upgrade() {
                speed.set_label(&format!("{}×", self.speed()));
            }
        }
    }
}

/// The waveform of a recording: its peak levels, in decibels, gathered into `WAVEFORM_BARS`
/// bars from 0 to 255.
pub fn waveform(peaks_db: &[f64]) -> Vec<u8> {
    if peaks_db.is_empty() {
        return Vec::new();
    }
    let bars = WAVEFORM_BARS.min(peaks_db.len());
    (0..bars)
        .map(|bar| {
            let (start, end) = (bar * peaks_db.len() / bars, ((bar + 1) * peaks_db.len() / bars).max(bar * peaks_db.len() / bars + 1));
            let loudest = peaks_db[start..end].iter().copied().fold(f64::NEG_INFINITY, f64::max);
            (10f64.powf(loudest / 20.0).clamp(0.0, 1.0) * 255.0).round() as u8
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn peaks_gather_into_bars_of_their_loudest() {
        let peaks: Vec<f64> = (0..640).map(|index| if index < 320 { -60.0 } else { 0.0 }).collect();
        let bars = waveform(&peaks);
        assert_eq!(bars.len(), WAVEFORM_BARS);
        assert_eq!((bars[0], bars[63]), (0, 255));
        assert_eq!(waveform(&[-6.0, -6.0]).len(), 2);
    }
}
