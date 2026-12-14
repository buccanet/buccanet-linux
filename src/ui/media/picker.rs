//! Where attachments come from: the gallery or the file chooser for photos and videos, the file
//! chooser for any file, files dropped on the conversation, and photos or files pasted into the
//! composer. Each is read and sorted off the main thread, then the preview opens.

use std::rc::Rc;

use gtk::prelude::*;
use gtk::{gdk, gio, glib};

use super::items::Item;
use super::prepare;
use super::preview;
use crate::i18n::tr;
use crate::session::on_runtime;
use crate::ui::chat::Chat;
use crate::ui::plain_toast;

fn window(chat: &Chat) -> Option<gtk::Window> {
    chat.toasts.root().and_downcast::<gtk::Window>()
}

pub fn pick_media(chat: &Rc<Chat>) {
    let filter = gtk::FileFilter::new();
    filter.set_name(Some(&tr("Photos and videos")));
    filter.add_mime_type("image/*");
    filter.add_mime_type("video/*");
    choose(chat, &tr("Photos and videos"), Some(filter));
}

pub fn pick_files(chat: &Rc<Chat>) {
    choose(chat, &tr("Files"), None);
}

fn choose(chat: &Rc<Chat>, title: &str, filter: Option<gtk::FileFilter>) {
    let dialog = gtk::FileDialog::builder().title(title).modal(true).build();
    if let Some(filter) = filter {
        let filters = gio::ListStore::new::<gtk::FileFilter>();
        filters.append(&filter);
        dialog.set_filters(Some(&filters));
        dialog.set_default_filter(Some(&filter));
    }
    let chat = chat.clone();
    glib::spawn_future_local(async move {
        let Ok(chosen) = dialog.open_multiple_future(window(&chat).as_ref()).await else { return };
        let files: Vec<gio::File> = (0..chosen.n_items()).filter_map(|index| chosen.item(index).and_downcast::<gio::File>()).collect();
        open_files(&chat, files).await;
    });
}

/// Files dropped on the conversation open the preview.
pub fn accept_drops(chat: &Rc<Chat>) {
    let target = gtk::DropTarget::new(gdk::FileList::static_type(), gdk::DragAction::COPY);
    let weak = Rc::downgrade(chat);
    target.connect_drop(move |_, value, _, _| {
        let (Some(chat), Ok(list)) = (weak.upgrade(), value.get::<gdk::FileList>()) else { return false };
        let files = list.files();
        glib::spawn_future_local(async move { open_files(&chat, files).await });
        true
    });
    chat.conversation.widget.add_controller(target);
}

/// What the clipboard holds: files, or a picture.
pub fn paste(chat: &Rc<Chat>) {
    let clipboard = chat.toasts.clipboard();
    let chat = chat.clone();
    glib::spawn_future_local(async move {
        let files = clipboard.read_value_future(gdk::FileList::static_type(), glib::Priority::DEFAULT);
        if clipboard.formats().contains_type(gdk::FileList::static_type())
            && let Ok(Some(list)) = files.await.map(|value| value.get::<gdk::FileList>().ok())
        {
            return open_files(&chat, list.files()).await;
        }
        let Ok(Some(texture)) = clipboard.read_texture_future().await else { return };
        let bytes = texture.save_to_png_bytes().to_vec();
        match on_runtime(async move { prepare::load_image(&bytes) }).await {
            Ok(image) => preview::open(&chat, vec![Item::Photo { name: None, image, strokes: Vec::new() }]),
            Err(error) => chat.toasts.add_toast(plain_toast(&error)),
        }
    });
}

pub(super) async fn open_files(chat: &Rc<Chat>, files: Vec<gio::File>) {
    let mut items = Vec::new();
    for file in files.into_iter().take(preview::ITEMS_MAX) {
        match item_of(file).await {
            Ok(item) => items.push(item),
            Err(error) => chat.toasts.add_toast(plain_toast(&error)),
        }
    }
    preview::open(chat, items);
}

/// Reads one file and sorts it: a photo, an animated picture, a video or a document.
async fn item_of(file: gio::File) -> Result<Item, String> {
    let info = file
        .query_info_future("standard::content-type,standard::display-name", gio::FileQueryInfoFlags::NONE, glib::Priority::DEFAULT)
        .await
        .map_err(|error| error.to_string())?;
    let name = info.display_name().to_string();
    let content_type = info.content_type().map(|kind| kind.to_string()).unwrap_or_default();
    let mime =
        gio::content_type_get_mime_type(&content_type).map_or_else(|| "application/octet-stream".to_string(), |mime| mime.to_string());
    if mime.starts_with("video/") {
        let path = file.path().ok_or_else(|| tr("This video is not on this computer"))?;
        return Ok(Item::Video { name: Some(name), path, span: None });
    }
    let (bytes, _) = file.load_contents_future().await.map_err(|error| error.to_string())?;
    let bytes = bytes.to_vec();
    if mime == "image/gif" {
        return Ok(Item::Gif { name: Some(name), bytes });
    }
    if mime.starts_with("image/") {
        let image = on_runtime(async move { prepare::load_image(&bytes) }).await?;
        return Ok(Item::Photo { name: Some(name), image, strokes: Vec::new() });
    }
    Ok(Item::File { name, mime, bytes })
}
