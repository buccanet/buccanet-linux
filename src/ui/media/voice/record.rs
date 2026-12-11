//! Recording from the default microphone through GStreamer: Opus in Ogg, with the peak level
//! every 50 ms for the live waveform. Pausing stops the capture; finishing ends the file.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use gst::prelude::*;

/// How often the level is measured, which is also how the length is counted.
pub const LEVEL_MS: u64 = 50;
/// How long finishing may wait for the file to end.
const FINISH_SECONDS: u64 = 3;

pub struct Recording {
    pipeline: gst::Pipeline,
    path: PathBuf,
    /// The peak of each measure, in decibels, while not paused.
    pub peaks: Rc<RefCell<Vec<f64>>>,
    watch: Option<gst::bus::BusWatchGuard>,
}

/// What a finished recording gives.
pub struct Recorded {
    pub bytes: Vec<u8>,
    pub duration_ms: u64,
    pub waveform: Vec<u8>,
}

impl Recording {
    /// Starts recording into `path`; `level` hears each new peak.
    pub fn start(path: PathBuf, level: impl Fn(f64) + 'static) -> Result<Self, String> {
        let description = format!(
            "autoaudiosrc ! audioconvert ! audioresample ! level interval={} post-messages=true \
             ! audioconvert ! opusenc bitrate=32000 ! oggmux ! filesink name=out",
            LEVEL_MS * 1_000_000
        );
        let pipeline = gst::parse::launch(&description)
            .map_err(|error| error.to_string())?
            .downcast::<gst::Pipeline>()
            .map_err(|_| "not a pipeline")?;
        let out = pipeline.by_name("out").ok_or("no file sink")?;
        out.set_property("location", path.to_string_lossy().to_string());
        let peaks: Rc<RefCell<Vec<f64>>> = Rc::default();
        let bus = pipeline.bus().ok_or("no bus")?;
        let kept = peaks.clone();
        let watch = bus
            .add_watch_local(move |_, message| {
                if let Some(peak) = peak_of(message) {
                    kept.borrow_mut().push(peak);
                    level(peak);
                }
                gst::glib::ControlFlow::Continue
            })
            .map_err(|error| error.to_string())?;
        pipeline.set_state(gst::State::Playing).map_err(|error| error.to_string())?;
        Ok(Self { pipeline, path, peaks, watch: Some(watch) })
    }

    pub fn pause(&self) {
        let _ = self.pipeline.set_state(gst::State::Paused);
    }

    pub fn resume(&self) {
        let _ = self.pipeline.set_state(gst::State::Playing);
    }

    pub fn elapsed_ms(&self) -> u64 {
        self.peaks.borrow().len() as u64 * LEVEL_MS
    }

    /// Ends the file and reads it back with its length and waveform.
    pub fn finish(mut self) -> Result<Recorded, String> {
        self.watch.take();
        let _ = self.pipeline.set_state(gst::State::Playing);
        self.pipeline.send_event(gst::event::Eos::new());
        let bus = self.pipeline.bus().ok_or("no bus")?;
        let _ = bus.timed_pop_filtered(gst::ClockTime::from_seconds(FINISH_SECONDS), &[gst::MessageType::Eos, gst::MessageType::Error]);
        let _ = self.pipeline.set_state(gst::State::Null);
        let bytes = std::fs::read(&self.path).map_err(|error| error.to_string());
        let _ = std::fs::remove_file(&self.path);
        let peaks = self.peaks.borrow().clone();
        Ok(Recorded { bytes: bytes?, duration_ms: peaks.len() as u64 * LEVEL_MS, waveform: super::waveform(&peaks) })
    }

    /// Throws the recording away.
    pub fn cancel(mut self) {
        self.watch.take();
        let _ = self.pipeline.set_state(gst::State::Null);
        let _ = std::fs::remove_file(&self.path);
    }
}

/// The loudest channel's peak of a level measure.
fn peak_of(message: &gst::Message) -> Option<f64> {
    let gst::MessageView::Element(element) = message.view() else { return None };
    let structure = element.structure().filter(|structure| structure.name() == "level")?;
    let peaks = structure.get::<gst::glib::ValueArray>("peak").ok()?;
    peaks.iter().filter_map(|value| value.get::<f64>().ok()).reduce(f64::max)
}
