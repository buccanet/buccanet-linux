//! Videos through GStreamer, off the main thread: what a file holds, a frame for the
//! thumbnail, and a transcode to H.264 in MP4 that fits in 16 MB, upright and at most 1280
//! pixels on its longest side.

use std::path::{Path, PathBuf};

use buccanet_sdk::{AttachmentDraft, AttachmentKind};
use gst::prelude::*;
use image::{DynamicImage, RgbaImage};

use super::prepare;

/// The longest side of a video sent.
const VIDEO_SIDE: u32 = 1280;
/// What the transcode aims under, leaving room for the container.
const TARGET_BYTES: u64 = 15 * 1024 * 1024;
const AUDIO_BITS_PER_SECOND: u64 = 96_000;
/// Below this the picture is too poor to send: the video is too long.
const VIDEO_KBPS_MIN: u64 = 250;
const VIDEO_KBPS_MAX: u64 = 4000;
/// How long a probe may take.
const PROBE_SECONDS: u64 = 15;

#[derive(Debug, Clone, Copy)]
pub struct VideoInfo {
    pub duration_ms: u64,
    pub width: u32,
    pub height: u32,
    pub has_audio: bool,
}

fn uri(path: &Path) -> Result<String, String> {
    gst::glib::filename_to_uri(path, None).map(|uri| uri.to_string()).map_err(|error| error.to_string())
}

pub fn probe(path: &Path) -> Result<VideoInfo, String> {
    let discoverer = gst_pbutils::Discoverer::new(gst::ClockTime::from_seconds(PROBE_SECONDS)).map_err(|error| error.to_string())?;
    let info = discoverer.discover_uri(&uri(path)?).map_err(|error| error.to_string())?;
    let video = info.video_streams().into_iter().next().ok_or("this file holds no video")?;
    Ok(VideoInfo {
        duration_ms: info.duration().map_or(0, gst::ClockTime::mseconds),
        width: video.width(),
        height: video.height(),
        has_audio: !info.audio_streams().is_empty(),
    })
}

/// The size sent: within `VIDEO_SIDE`, even on both sides as H.264 needs.
fn sent_size(info: &VideoInfo) -> (u32, u32) {
    let longest = info.width.max(info.height).max(1);
    let scale = (VIDEO_SIDE as f64 / longest as f64).min(1.0);
    let even = |side: u32| ((side as f64 * scale) as u32 / 2 * 2).max(2);
    (even(info.width), even(info.height))
}

/// The video bitrate, in kbit/s, that fits the video in the target size.
fn video_kbps(duration_ms: u64) -> Result<u64, String> {
    let seconds = (duration_ms / 1000).max(1);
    let kbps = (TARGET_BYTES * 8 / seconds).saturating_sub(AUDIO_BITS_PER_SECOND) / 1000;
    if kbps < VIDEO_KBPS_MIN {
        return Err("this video is too long to send".into());
    }
    Ok(kbps.min(VIDEO_KBPS_MAX))
}

/// Runs a pipeline until its end, or says why it stopped.
fn run(pipeline: &gst::Pipeline) -> Result<(), String> {
    pipeline.set_state(gst::State::Playing).map_err(|error| error.to_string())?;
    let bus = pipeline.bus().ok_or("the pipeline has no bus")?;
    let result = match bus.timed_pop_filtered(gst::ClockTime::NONE, &[gst::MessageType::Eos, gst::MessageType::Error]) {
        Some(message) => match message.view() {
            gst::MessageView::Error(error) => Err(error.error().to_string()),
            _ => Ok(()),
        },
        None => Err("the pipeline stopped".into()),
    };
    let _ = pipeline.set_state(gst::State::Null);
    result
}

fn launch(description: &str) -> Result<gst::Pipeline, String> {
    gst::parse::launch(description)
        .map_err(|error| error.to_string())?
        .downcast::<gst::Pipeline>()
        .map_err(|_| "not a pipeline".to_string())
}

fn set_location(pipeline: &gst::Pipeline, name: &str, path: &Path) -> Result<(), String> {
    let element = pipeline.by_name(name).ok_or("an element is missing")?;
    element.set_property("location", path.to_string_lossy().to_string());
    Ok(())
}

/// Transcodes to H.264 and AAC in MP4, written to `out`.
pub fn transcode(input: &Path, out: &Path, info: &VideoInfo) -> Result<(), String> {
    let (width, height) = sent_size(info);
    let kbps = video_kbps(info.duration_ms)?;
    let video = format!(
        "queue ! videoconvert ! videoflip video-direction=auto ! videoscale ! video/x-raw,width={width},height={height},pixel-aspect-ratio=1/1 \
         ! x264enc bitrate={kbps} speed-preset=veryfast ! video/x-h264,profile=main ! h264parse ! m."
    );
    let audio = if info.has_audio {
        format!("d. ! queue ! audioconvert ! audioresample ! avenc_aac bitrate={AUDIO_BITS_PER_SECOND} ! aacparse ! m.")
    } else {
        String::new()
    };
    let description = format!("filesrc name=in ! decodebin name=d d. ! {video} {audio} mp4mux name=m faststart=true ! filesink name=out");
    let pipeline = launch(&description)?;
    set_location(&pipeline, "in", input)?;
    set_location(&pipeline, "out", out)?;
    run(&pipeline)
}

/// A frame a second in, or half way through a shorter video, upright.
pub fn frame(input: &Path, info: &VideoInfo) -> Result<DynamicImage, String> {
    let pipeline = launch(
        "filesrc name=in ! decodebin ! videoconvert ! videoflip video-direction=auto ! videoscale \
         ! video/x-raw,format=RGBA,pixel-aspect-ratio=1/1 ! appsink name=sink",
    )?;
    set_location(&pipeline, "in", input)?;
    let sink = pipeline.by_name("sink").and_then(|sink| sink.downcast::<gst_app::AppSink>().ok()).ok_or("no frame sink")?;
    pipeline.set_state(gst::State::Paused).map_err(|error| error.to_string())?;
    let _ = pipeline.state(gst::ClockTime::from_seconds(PROBE_SECONDS));
    let at = gst::ClockTime::from_mseconds((info.duration_ms / 2).min(1000));
    let _ = pipeline.seek_simple(gst::SeekFlags::FLUSH | gst::SeekFlags::KEY_UNIT, at);
    let sample = sink.pull_preroll().map_err(|error| error.to_string());
    let _ = pipeline.set_state(gst::State::Null);
    rgba_of(&sample?)
}

fn rgba_of(sample: &gst::Sample) -> Result<DynamicImage, String> {
    let caps = sample.caps().ok_or("a frame without caps")?;
    let structure = caps.structure(0).ok_or("a frame without format")?;
    let (width, height) = (
        structure.get::<i32>("width").map_err(|error| error.to_string())?,
        structure.get::<i32>("height").map_err(|error| error.to_string())?,
    );
    let buffer = sample.buffer().ok_or("a frame without pixels")?.map_readable().map_err(|error| error.to_string())?;
    let (width, height) = (width as u32, height as u32);
    let stride = buffer.len() / height.max(1) as usize;
    let mut pixels = Vec::with_capacity((width * height * 4) as usize);
    for row in buffer.chunks(stride).take(height as usize) {
        pixels.extend_from_slice(&row[..(width * 4) as usize]);
    }
    RgbaImage::from_raw(width, height, pixels).map(DynamicImage::ImageRgba8).ok_or_else(|| "a frame of the wrong size".to_string())
}

/// A video as sent: transcoded, with its thumbnail, size and length. The work file goes away.
pub fn video_draft(input: &Path, name: Option<String>, work: PathBuf) -> Result<AttachmentDraft, String> {
    let info = probe(input)?;
    let shot = frame(input, &info)?;
    transcode(input, &work, &info)?;
    let bytes = std::fs::read(&work).map_err(|error| error.to_string());
    let _ = std::fs::remove_file(&work);
    let bytes = bytes?;
    if bytes.len() > prepare::ATTACHMENT_MAX {
        return Err("this video is too long to send".into());
    }
    let (width, height) = sent_size(&info);
    Ok(AttachmentDraft {
        kind: Some(AttachmentKind::Video),
        mime: "video/mp4".into(),
        name,
        bytes,
        width: Some(width),
        height: Some(height),
        duration_ms: Some(info.duration_ms),
        thumbnail: prepare::thumbnail(&shot)?,
        ..AttachmentDraft::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_large_video_is_scaled_within_the_side_and_stays_even() {
        let info = VideoInfo { duration_ms: 10_000, width: 1919, height: 1081, has_audio: true };
        let (width, height) = sent_size(&info);
        assert!(width <= VIDEO_SIDE && width % 2 == 0 && height % 2 == 0, "{width}x{height}");
    }

    #[test]
    fn the_bitrate_fits_the_length_and_a_long_video_is_refused() {
        assert_eq!(video_kbps(10_000), Ok(VIDEO_KBPS_MAX));
        assert!(video_kbps(120_000).is_ok_and(|kbps| kbps * 120 / 8 < TARGET_BYTES / 1000));
        assert!(video_kbps(60 * 60 * 1000).is_err());
    }
}
