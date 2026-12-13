//! Pictures of attachments, read from the media store and decoded off the main thread, the
//! thumbnail first, then the full picture once it is on the device. Decoded pictures stay in
//! memory up to a budget, the least recently shown going first; their bytes stay in the media
//! store, so a picture that left memory is read and decoded again without the network. A widget
//! asks with the attachment's id and gets the picture when it is ready, if it still shows that
//! attachment.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::rc::Rc;

use buccanet_sdk::Client;
use gtk::prelude::*;
use gtk::{gdk, glib};

use crate::session::on_runtime;

/// What full pictures and thumbnails may take in memory, in bytes of decoded pixels.
const FULL_BUDGET: usize = 96 * 1024 * 1024;
const THUMBNAIL_BUDGET: usize = 8 * 1024 * 1024;

/// A picture decoded on a worker thread: its pixels, ready for a texture.
struct Decoded {
    width: u32,
    height: u32,
    rgba: Vec<u8>,
}

/// Textures by id, the least recently used going first once they pass their budget.
pub(super) struct Lru {
    textures: HashMap<String, gdk::Texture>,
    order: VecDeque<String>,
    total: usize,
    budget: usize,
}

impl Lru {
    pub(super) fn new(budget: usize) -> Self {
        Self { textures: HashMap::new(), order: VecDeque::new(), total: 0, budget }
    }

    pub(super) fn get(&mut self, id: &str) -> Option<gdk::Texture> {
        let texture = self.textures.get(id).cloned()?;
        self.order.retain(|kept| kept != id);
        self.order.push_back(id.to_string());
        Some(texture)
    }

    fn contains(&self, id: &str) -> bool {
        self.textures.contains_key(id)
    }

    pub(super) fn insert(&mut self, id: &str, texture: gdk::Texture) {
        if let Some(old) = self.textures.insert(id.to_string(), texture.clone()) {
            self.total -= weight(&old);
            self.order.retain(|kept| kept != id);
        }
        self.total += weight(&texture);
        self.order.push_back(id.to_string());
        while self.total > self.budget && self.order.len() > 1 {
            let Some(oldest) = self.order.pop_front() else { break };
            if let Some(gone) = self.textures.remove(&oldest) {
                self.total -= weight(&gone);
            }
        }
    }
}

/// The bytes a texture's pixels take.
fn weight(texture: &gdk::Texture) -> usize {
    (texture.width().max(0) as usize) * (texture.height().max(0) as usize) * 4
}

pub struct MediaCache {
    full: RefCell<Lru>,
    thumbnails: RefCell<Lru>,
    loading: RefCell<HashSet<String>>,
}

impl Default for MediaCache {
    fn default() -> Self {
        Self {
            full: RefCell::new(Lru::new(FULL_BUDGET)),
            thumbnails: RefCell::new(Lru::new(THUMBNAIL_BUDGET)),
            loading: RefCell::default(),
        }
    }
}

impl MediaCache {
    /// Shows the best picture held for `id` in `picture`, and loads a better one if any. The
    /// picture is named after the attachment, so a recycled row never gets another's picture.
    pub fn show(self: &Rc<Self>, client: &Client, picture: &gtk::Picture, id: &str, full: bool) {
        picture.set_widget_name(id);
        let held = self.best(id);
        if let Some(texture) = &held {
            picture.set_paintable(Some(texture));
        }
        let has_full = self.full.borrow().contains(id);
        if has_full || (!full && held.is_some()) {
            return;
        }
        let key = format!("{id}/{full}");
        if !self.loading.borrow_mut().insert(key.clone()) {
            return;
        }
        let (cache, client, picture, id) = (self.clone(), client.clone(), picture.downgrade(), id.to_string());
        glib::spawn_future_local(async move {
            let asked = id.clone();
            let decoded = on_runtime(async move {
                let thumbnail = client.media_thumbnail(&asked).await;
                let whole = if full { client.media(&asked).await } else { None };
                tokio::task::spawn_blocking(move || (thumbnail.and_then(decode), whole.and_then(decode))).await.unwrap_or((None, None))
            })
            .await;
            cache.loading.borrow_mut().remove(&key);
            cache.keep(&id, decoded);
            let (Some(picture), Some(texture)) = (picture.upgrade(), cache.best(&id)) else { return };
            if picture.widget_name() == id {
                picture.set_paintable(Some(&texture));
            }
        });
    }

    fn keep(&self, id: &str, (thumbnail, whole): (Option<Decoded>, Option<Decoded>)) {
        if let Some(texture) = thumbnail.map(texture_of) {
            self.thumbnails.borrow_mut().insert(id, texture);
        }
        if let Some(texture) = whole.map(texture_of) {
            self.full.borrow_mut().insert(id, texture);
        }
    }

    pub fn best(&self, id: &str) -> Option<gdk::Texture> {
        self.full.borrow_mut().get(id).or_else(|| self.thumbnails.borrow_mut().get(id))
    }
}

/// Decodes a picture, turned upright, on the calling worker thread.
fn decode(bytes: Vec<u8>) -> Option<Decoded> {
    let image = super::prepare::load_image(&bytes).ok()?.into_rgba8();
    let (width, height) = image.dimensions();
    Some(Decoded { width, height, rgba: image.into_raw() })
}

fn texture_of(decoded: Decoded) -> gdk::Texture {
    let stride = decoded.width as usize * 4;
    let bytes = glib::Bytes::from_owned(decoded.rgba);
    gdk::MemoryTexture::new(decoded.width as i32, decoded.height as i32, gdk::MemoryFormat::R8g8b8a8, &bytes, stride).upcast()
}
