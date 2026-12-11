//! Pictures of attachments, read from the media store once and kept while the app runs: the
//! thumbnail first, then the full picture once it is on the device. A widget asks with the
//! attachment's id and gets the picture when it is ready, if it still shows that attachment.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use buccanet_sdk::Client;
use gtk::prelude::*;
use gtk::{gdk, glib};

use crate::session::on_runtime;

#[derive(Default)]
pub struct MediaCache {
    full: RefCell<HashMap<String, gdk::Texture>>,
    thumbnails: RefCell<HashMap<String, gdk::Texture>>,
    loading: RefCell<HashSet<String>>,
}

impl MediaCache {
    /// Shows the best picture held for `id` in `picture`, and loads a better one if any. The
    /// picture is named after the attachment, so a recycled row never gets another's picture.
    pub fn show(self: &Rc<Self>, client: &Client, picture: &gtk::Picture, id: &str, full: bool) {
        picture.set_widget_name(id);
        let held = self.full.borrow().get(id).cloned().or_else(|| self.thumbnails.borrow().get(id).cloned());
        if let Some(texture) = &held {
            picture.set_paintable(Some(texture));
        }
        let has_full = self.full.borrow().contains_key(id);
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
            let bytes = on_runtime(async move {
                let thumbnail = client.media_thumbnail(&asked).await;
                let whole = if full { client.media(&asked).await } else { None };
                (thumbnail, whole)
            })
            .await;
            cache.loading.borrow_mut().remove(&key);
            cache.keep(&id, bytes);
            let (Some(picture), Some(texture)) = (picture.upgrade(), cache.best(&id)) else { return };
            if picture.widget_name() == id {
                picture.set_paintable(Some(&texture));
            }
        });
    }

    fn keep(&self, id: &str, (thumbnail, whole): (Option<Vec<u8>>, Option<Vec<u8>>)) {
        let texture = |bytes: Vec<u8>| gdk::Texture::from_bytes(&glib::Bytes::from_owned(bytes)).ok();
        if let Some(texture) = thumbnail.and_then(texture) {
            self.thumbnails.borrow_mut().insert(id.to_string(), texture);
        }
        if let Some(texture) = whole.and_then(texture) {
            self.full.borrow_mut().insert(id.to_string(), texture);
        }
    }

    pub fn best(&self, id: &str) -> Option<gdk::Texture> {
        self.full.borrow().get(id).cloned().or_else(|| self.thumbnails.borrow().get(id).cloned())
    }
}
