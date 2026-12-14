//! What the send sheet holds and makes: the items picked, as they will be prepared, each made
//! into an attachment off the main thread, and the messages their captions group them in.

use std::path::PathBuf;

use buccanet_sdk::AttachmentDraft;
use gtk::glib;
use image::DynamicImage;

use super::prepare::{self, Stroke};
use super::video::{self, Span};
use crate::i18n::tr;

/// One thing picked, as it will be prepared.
#[derive(Clone)]
pub enum Item {
    Photo {
        name: Option<String>,
        image: DynamicImage,
        strokes: Vec<Stroke>,
    },
    /// Animated pictures go as they are.
    Gif {
        name: Option<String>,
        bytes: Vec<u8>,
    },
    /// `span` is the part kept when the video was trimmed.
    Video {
        name: Option<String>,
        path: PathBuf,
        span: Option<Span>,
    },
    File {
        name: String,
        mime: String,
        bytes: Vec<u8>,
    },
}

impl Item {
    pub fn label(&self) -> String {
        match self {
            Item::Photo { name, .. } | Item::Gif { name, .. } => name.clone().unwrap_or_else(|| tr("Photo")),
            Item::Video { name, .. } => name.clone().unwrap_or_else(|| tr("Video")),
            Item::File { name, .. } => name.clone(),
        }
    }
}

/// The messages the items go in, as their caption and how many items each carries, in the order
/// picked: one for them all when only the first item has words or every item has the same, else
/// one per item with its own caption.
pub fn messages_of(captions: &[String]) -> Vec<(String, usize)> {
    let Some((first, rest)) = captions.split_first() else { return Vec::new() };
    if rest.iter().all(|caption| caption.is_empty() || caption == first) {
        return vec![(first.clone(), captions.len())];
    }
    captions.iter().map(|caption| (caption.clone(), 1)).collect()
}

/// Each item as an attachment: photos painted, resized and compressed; videos transcoded.
pub fn prepare_all(items: Vec<Item>, hd: bool) -> Result<Vec<AttachmentDraft>, String> {
    items
        .into_iter()
        .map(|item| match item {
            Item::Photo { name, image, strokes } => prepare::image_draft(&prepare::draw(&image, &strokes), hd, name),
            Item::Gif { name, bytes } => prepare::gif_draft(bytes, name),
            Item::Video { name, path, span } => {
                let folder = glib::user_cache_dir().join("buccanet");
                std::fs::create_dir_all(&folder).map_err(|error| error.to_string())?;
                video::video_draft(&path, name, span, folder.join(format!("video-{}.mp4", glib::monotonic_time())))
            }
            Item::File { name, mime, bytes } => prepare::file_draft(bytes, name, mime),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn owned(captions: &[&str]) -> Vec<String> {
        captions.iter().map(|caption| caption.to_string()).collect()
    }

    #[test]
    fn one_caption_or_the_same_one_makes_one_message() {
        assert_eq!(messages_of(&owned(&["Beach", "", ""])), vec![("Beach".to_string(), 3)]);
        assert_eq!(messages_of(&owned(&["Beach", "Beach"])), vec![("Beach".to_string(), 2)]);
        assert_eq!(messages_of(&owned(&["", ""])), vec![(String::new(), 2)]);
    }

    #[test]
    fn different_captions_make_a_message_each() {
        let groups = messages_of(&owned(&["Beach", "", "Dinner"]));
        assert_eq!(groups, vec![("Beach".to_string(), 1), (String::new(), 1), ("Dinner".to_string(), 1)]);
        assert_eq!(messages_of(&owned(&["", "Dinner"])).len(), 2);
    }
}
