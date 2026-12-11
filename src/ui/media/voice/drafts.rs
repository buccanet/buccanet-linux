//! Voice drafts, one per room, kept on disk until sent or deleted so they last across restarts:
//! the Ogg file next to its length and waveform.

use std::path::PathBuf;

use gtk::glib;
use serde::{Deserialize, Serialize};

use super::record::Recorded;

/// What the file alone does not tell.
#[derive(Serialize, Deserialize)]
struct Shape {
    duration_ms: u64,
    waveform: Vec<u8>,
}

pub fn save(room_id: &str, recorded: &Recorded) -> std::io::Result<()> {
    let (audio, shape) = paths(room_id);
    std::fs::create_dir_all(folder())?;
    std::fs::write(audio, &recorded.bytes)?;
    let shape_json = serde_json::to_vec(&Shape { duration_ms: recorded.duration_ms, waveform: recorded.waveform.clone() })?;
    std::fs::write(shape, shape_json)
}

pub fn load(room_id: &str) -> Option<Recorded> {
    let (audio, shape) = paths(room_id);
    let shape: Shape = serde_json::from_slice(&std::fs::read(shape).ok()?).ok()?;
    let bytes = std::fs::read(audio).ok()?;
    Some(Recorded { bytes, duration_ms: shape.duration_ms, waveform: shape.waveform })
}

/// The length of the room's voice draft, when it has one.
pub fn length_ms(room_id: &str) -> Option<u64> {
    let (_, shape) = paths(room_id);
    serde_json::from_slice::<Shape>(&std::fs::read(shape).ok()?).ok().map(|shape| shape.duration_ms)
}

pub fn remove(room_id: &str) {
    let (audio, shape) = paths(room_id);
    let _ = std::fs::remove_file(audio);
    let _ = std::fs::remove_file(shape);
}

fn folder() -> PathBuf {
    glib::user_data_dir().join("buccanet").join("voice-drafts")
}

/// The draft's two files, named after the room id written in hexadecimal so any id makes a
/// file name.
fn paths(room_id: &str) -> (PathBuf, PathBuf) {
    let stem: String = room_id.bytes().map(|byte| format!("{byte:02x}")).collect();
    (folder().join(format!("{stem}.ogg")), folder().join(format!("{stem}.json")))
}
