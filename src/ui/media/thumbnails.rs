//! Thumbnails of the person's photos and videos for the gallery, from the system's shared
//! thumbnail cache (the freedesktop layout under the XDG cache folder). A photo without a valid
//! thumbnail there gets one, read at its small size so the original is never decoded whole, and
//! saved to the cache for every app. A video without one shows its icon.

use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use gtk::gdk_pixbuf::Pixbuf;
use gtk::prelude::*;
use gtk::{gdk, glib};

/// The freedesktop "normal" size, in pixels.
const NORMAL_SIDE: i32 = 128;

/// A thumbnail's pixels, read on a worker thread and made a texture on the main one.
pub struct Pixels {
    width: i32,
    height: i32,
    stride: usize,
    alpha: bool,
    bytes: Vec<u8>,
}

impl Pixels {
    fn of(pixbuf: &Pixbuf) -> Self {
        Self {
            width: pixbuf.width(),
            height: pixbuf.height(),
            stride: pixbuf.rowstride() as usize,
            alpha: pixbuf.has_alpha(),
            bytes: pixbuf.read_pixel_bytes().to_vec(),
        }
    }

    pub fn texture(self) -> gdk::Texture {
        let format = if self.alpha { gdk::MemoryFormat::R8g8b8a8 } else { gdk::MemoryFormat::R8g8b8 };
        gdk::MemoryTexture::new(self.width, self.height, format, &glib::Bytes::from_owned(self.bytes), self.stride).upcast()
    }
}

/// The thumbnail of `path`, from the shared cache or made now for a photo. Call it off the
/// main thread.
pub fn thumbnail(path: &Path, photo: bool) -> Option<Pixels> {
    let uri = glib::filename_to_uri(path, None).ok()?.to_string();
    let mtime = modified_secs(path)?;
    let cached = cache_path(&uri)?;
    if let Ok(held) = Pixbuf::from_file(&cached)
        && held.option("tEXt::Thumb::MTime").is_some_and(|stamp| stamp.as_str() == mtime.to_string())
    {
        return Some(Pixels::of(&held));
    }
    if !photo {
        return None;
    }
    let made = Pixbuf::from_file_at_scale(path, NORMAL_SIDE, NORMAL_SIDE, true).ok()?;
    let made = made.apply_embedded_orientation().unwrap_or(made);
    save(&made, &cached, &uri, mtime);
    Some(Pixels::of(&made))
}

fn modified_secs(path: &Path) -> Option<u64> {
    std::fs::metadata(path).ok()?.modified().ok()?.duration_since(UNIX_EPOCH).ok().map(|since| since.as_secs())
}

/// Where the freedesktop layout keeps the normal thumbnail of `uri`.
fn cache_path(uri: &str) -> Option<PathBuf> {
    let digest = glib::compute_checksum_for_string(glib::ChecksumType::Md5, uri)?;
    Some(glib::user_cache_dir().join("thumbnails").join("normal").join(format!("{digest}.png")))
}

/// Saves a thumbnail with the tags other apps check, through a temporary file so no app reads a
/// half written one.
fn save(pixbuf: &Pixbuf, target: &Path, uri: &str, mtime: u64) {
    let Some(folder) = target.parent() else { return };
    if std::fs::create_dir_all(folder).is_err() {
        return;
    }
    let partial = target.with_extension(format!("{}.part", std::process::id()));
    let stamp = mtime.to_string();
    let tags = [("tEXt::Thumb::URI", uri), ("tEXt::Thumb::MTime", stamp.as_str())];
    if pixbuf.savev(&partial, "png", &tags).is_ok() {
        let _ = std::fs::rename(&partial, target);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_thumbnail_lives_under_the_digest_of_its_uri() {
        let path = cache_path("file:///home/ada/Pictures/a.jpg").expect("a path");
        assert!(path.ends_with(format!(
            "{}.png",
            glib::compute_checksum_for_string(glib::ChecksumType::Md5, "file:///home/ada/Pictures/a.jpg").unwrap()
        )));
        assert!(path.to_string_lossy().contains("thumbnails/normal"));
    }
}
