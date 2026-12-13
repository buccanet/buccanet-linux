//! The in app gallery: the person's recent photos and videos, newest first, from the Pictures and
//! Videos folders, in a grid that builds only the cells on screen. Each cell shows the system's
//! thumbnail, made once at its small size when the system has none. Picked items open the
//! preview; Browse opens the file chooser for anything else.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use adw::prelude::*;
use gtk::{gio, glib};

use super::cache::Lru;
use super::thumbnails;
use crate::i18n::{tr, tr_f};
use crate::session::on_runtime;
use crate::ui::chat::Chat;

const CELL_SIDE: i32 = 112;
/// How deep the gallery looks inside the Pictures and Videos folders.
const DEPTH_MAX: usize = 4;
/// What the shown thumbnails may take in memory, in bytes.
const THUMBNAIL_BUDGET: usize = 32 * 1024 * 1024;
const PHOTO_EXTENSIONS: [&str; 6] = ["jpg", "jpeg", "png", "webp", "gif", "bmp"];
const VIDEO_EXTENSIONS: [&str; 5] = ["mp4", "webm", "mkv", "mov", "m4v"];

thread_local! {
    static THUMBNAILS: RefCell<Lru> = RefCell::new(Lru::new(THUMBNAIL_BUDGET));
}

pub fn open(chat: &Rc<Chat>) {
    let chat = chat.clone();
    glib::spawn_future_local(async move {
        let folders: Vec<PathBuf> =
            [glib::UserDirectory::Pictures, glib::UserDirectory::Videos].into_iter().filter_map(glib::user_special_dir).collect();
        let found = on_runtime(async move { tokio::task::spawn_blocking(move || recent(&folders)).await.unwrap_or_default() }).await;
        show(&chat, found);
    });
}

/// Is a file a photo, a video, or neither, by its extension.
fn kind_of(path: &Path) -> Option<bool> {
    let extension = path.extension()?.to_str()?.to_lowercase();
    if PHOTO_EXTENSIONS.contains(&extension.as_str()) {
        Some(true)
    } else {
        VIDEO_EXTENSIONS.contains(&extension.as_str()).then_some(false)
    }
}

/// Every photo and video under `folders`, newest first. Hidden folders stay out.
fn recent(folders: &[PathBuf]) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut pending: Vec<(PathBuf, usize)> = folders.iter().map(|folder| (folder.clone(), 0)).collect();
    while let Some((folder, depth)) = pending.pop() {
        let Ok(entries) = std::fs::read_dir(&folder) else { continue };
        for entry in entries.flatten() {
            let path = entry.path();
            let hidden = entry.file_name().to_string_lossy().starts_with('.');
            match entry.file_type() {
                Ok(kind) if kind.is_dir() && !hidden && depth < DEPTH_MAX => pending.push((path, depth + 1)),
                Ok(kind) if kind.is_file() && !hidden && kind_of(&path).is_some() => {
                    let modified = entry.metadata().and_then(|meta| meta.modified()).ok();
                    found.push((modified, path));
                }
                _ => {}
            }
        }
    }
    found.sort_by(|a, b| b.0.cmp(&a.0));
    found.into_iter().map(|(_, path)| path).collect()
}

fn show(chat: &Rc<Chat>, found: Vec<PathBuf>) {
    let store = gio::ListStore::new::<gtk::StringObject>();
    for path in &found {
        store.append(&gtk::StringObject::new(&path.to_string_lossy()));
    }
    let selection = gtk::MultiSelection::new(Some(store));
    let grid = gtk::GridView::builder().model(&selection).factory(&factory()).max_columns(8).css_classes(["gallery"]).build();
    grid.set_widget_name("gallery-grid");
    let add = gtk::Button::builder().label(tr("Add")).sensitive(false).css_classes(["suggested-action"]).build();
    add.set_widget_name("gallery-add");
    let browse = gtk::Button::builder().label(tr("Browse…")).build();
    let header = adw::HeaderBar::new();
    header.pack_start(&browse);
    header.pack_end(&add);
    let view = adw::ToolbarView::new();
    view.add_top_bar(&header);
    view.set_content(Some(&content(found.is_empty(), &grid)));
    let dialog = adw::Dialog::builder().title(tr("Photos and videos")).content_width(760).content_height(600).child(&view).build();
    count_on(&add, &selection);
    let (handler, handle, picked) = (chat.clone(), dialog.clone(), selection.clone());
    add.connect_clicked(move |_| {
        handle.close();
        let files = chosen(&picked);
        let chat = handler.clone();
        glib::spawn_future_local(async move { super::picker::open_files(&chat, files).await });
    });
    let (handler, handle) = (chat.clone(), dialog.clone());
    browse.connect_clicked(move |_| {
        handle.close();
        super::picker::pick_media(&handler);
    });
    dialog.present(Some(&chat.toasts));
}

/// The grid, or a word on what to do when there is nothing to show.
fn content(empty: bool, grid: &gtk::GridView) -> gtk::Widget {
    if !empty {
        return gtk::ScrolledWindow::builder().child(grid).vexpand(true).build().upcast();
    }
    adw::StatusPage::builder()
        .icon_name("image-x-generic-symbolic")
        .title(tr("No photos or videos yet"))
        .description(tr("Browse to pick them from any folder."))
        .build()
        .upcast()
}

/// Keeps `add` naming how many items it adds, and off while none is picked.
fn count_on(add: &gtk::Button, selection: &gtk::MultiSelection) {
    let add = add.clone();
    selection.connect_selection_changed(move |selection, _, _| {
        let count = selection.selection().size() as u32;
        add.set_sensitive(count > 0);
        add.set_label(&if count > 0 { tr_f("Add {count}", &[("count", &count.to_string())]) } else { tr("Add") });
    });
}

/// The files picked, in the grid's order.
fn chosen(selection: &gtk::MultiSelection) -> Vec<gio::File> {
    let picked = selection.selection();
    (0..picked.size() as u32)
        .filter_map(|nth| selection.item(picked.nth(nth)).and_downcast::<gtk::StringObject>())
        .map(|path| gio::File::for_path(path.string().as_str()))
        .collect()
}

/// Cells made once and filled as they scroll in; a recycled cell never gets another's picture.
fn factory() -> gtk::SignalListItemFactory {
    let factory = gtk::SignalListItemFactory::new();
    factory.connect_setup(|_, item| {
        let Some(item) = item.downcast_ref::<gtk::ListItem>() else { return };
        let picture =
            gtk::Picture::builder().content_fit(gtk::ContentFit::Cover).width_request(CELL_SIDE).height_request(CELL_SIDE).build();
        let badge = gtk::Image::builder().icon_name("video-x-generic-symbolic").halign(gtk::Align::End).valign(gtk::Align::End).build();
        badge.add_css_class("gallery-badge");
        let cell = gtk::Overlay::builder().child(&picture).css_classes(["gallery-cell"]).overflow(gtk::Overflow::Hidden).build();
        cell.add_overlay(&badge);
        item.set_child(Some(&cell));
    });
    factory.connect_bind(|_, item| {
        let Some(item) = item.downcast_ref::<gtk::ListItem>() else { return };
        let (Some(cell), Some(path)) = (item.child().and_downcast::<gtk::Overlay>(), item.item().and_downcast::<gtk::StringObject>())
        else {
            return;
        };
        let (Some(picture), Some(badge)) = (cell.child().and_downcast::<gtk::Picture>(), cell.last_child()) else { return };
        let path = path.string().to_string();
        let photo = kind_of(Path::new(&path)).unwrap_or(true);
        badge.set_visible(!photo);
        item.set_accessible_label(&Path::new(&path).file_name().map(|name| name.to_string_lossy().to_string()).unwrap_or_default());
        fill(&picture, path, photo);
    });
    factory
}

fn fill(picture: &gtk::Picture, path: String, photo: bool) {
    picture.set_widget_name(&path);
    picture.set_content_fit(gtk::ContentFit::Cover);
    let held = THUMBNAILS.with(|held| held.borrow_mut().get(&path));
    picture.set_paintable(held.as_ref());
    if held.is_some() {
        return;
    }
    let (picture, asked) = (picture.downgrade(), path.clone());
    glib::spawn_future_local(async move {
        let made =
            on_runtime(
                async move { tokio::task::spawn_blocking(move || thumbnails::thumbnail(Path::new(&asked), photo)).await.ok().flatten() },
            )
            .await;
        let texture = made.map(thumbnails::Pixels::texture);
        if let Some(texture) = &texture {
            THUMBNAILS.with(|held| held.borrow_mut().insert(&path, texture.clone()));
        }
        let Some(picture) = picture.upgrade().filter(|picture| picture.widget_name() == path) else { return };
        match texture {
            Some(texture) => picture.set_paintable(Some(&texture)),
            // A video the system has no thumbnail of shows its kind, small and centred.
            None => {
                picture.set_content_fit(gtk::ContentFit::ScaleDown);
                picture.set_paintable(Some(&placeholder(&picture)));
            }
        }
    });
}

fn placeholder(picture: &gtk::Picture) -> gtk::IconPaintable {
    let theme = gtk::IconTheme::for_display(&picture.display());
    theme.lookup_icon("video-x-generic-symbolic", &[], 48, picture.scale_factor(), gtk::TextDirection::None, gtk::IconLookupFlags::empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn photos_and_videos_are_told_by_their_extension() {
        assert_eq!(kind_of(Path::new("/a/Beach.JPG")), Some(true));
        assert_eq!(kind_of(Path::new("/a/clip.mp4")), Some(false));
        assert_eq!(kind_of(Path::new("/a/notes.txt")), None);
    }
}
