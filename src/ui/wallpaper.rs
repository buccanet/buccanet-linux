//! A wallpaper and a bubble colour per room, kept on this computer only. The presets are
//! classes of the stylesheet, mixed with the view's own colour so text keeps its contrast in
//! light and dark; a picture of the person's sits under a veil of that colour.

use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;

use adw::prelude::*;
use gtk::{gdk, glib};
use serde::{Deserialize, Serialize};

use super::chat::Chat;
use super::plain_toast;
use crate::i18n::tr;

/// The wallpapers offered, by class suffix, with their names.
fn wallpapers() -> [(&'static str, String); 6] {
    [("plain", tr("None")), ("dawn", tr("Dawn")), ("sea", tr("Sea")), ("meadow", tr("Meadow")), ("dusk", tr("Dusk")), ("dots", tr("Dots"))]
}

/// The bubble colours offered, by class suffix.
const BUBBLES: [&str; 6] = ["accent", "teal", "green", "purple", "pink", "orange"];

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Look {
    /// A preset's name, or none.
    #[serde(default)]
    pub wallpaper: Option<String>,
    /// A picture copied into the app's data folder.
    #[serde(default)]
    pub picture: Option<PathBuf>,
    #[serde(default)]
    pub bubble: Option<String>,
}

fn store_path() -> PathBuf {
    glib::user_config_dir().join("buccanet").join("looks.json")
}

fn load_all() -> HashMap<String, Look> {
    std::fs::read(store_path()).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default()
}

fn save_all(looks: &HashMap<String, Look>) -> Result<(), String> {
    let path = store_path();
    std::fs::create_dir_all(path.parent().expect("a folder")).map_err(|error| error.to_string())?;
    std::fs::write(path, serde_json::to_vec_pretty(looks).map_err(|error| error.to_string())?).map_err(|error| error.to_string())
}

pub fn look_of(room_id: &str) -> Look {
    load_all().remove(room_id).unwrap_or_default()
}

/// The classes and the picture's style a look gives the conversation.
pub fn apply(widget: &gtk::Widget, provider: &gtk::CssProvider, look: &Look) {
    for class in widget.css_classes() {
        if class.starts_with("wallpaper-") || class.starts_with("bubble-") || class == "with-picture" {
            widget.remove_css_class(&class);
        }
    }
    if let Some(wallpaper) = look.wallpaper.as_deref().filter(|name| *name != "plain") {
        widget.add_css_class(&format!("wallpaper-{wallpaper}"));
    }
    if let Some(bubble) = look.bubble.as_deref().filter(|name| *name != "accent") {
        widget.add_css_class(&format!("bubble-{bubble}"));
    }
    let picture = look.picture.as_ref().and_then(|path| glib::filename_to_uri(path, None).ok());
    let css = match &picture {
        Some(uri) => format!(
            ".with-picture .timeline {{ background-image: linear-gradient(color-mix(in srgb, var(--view-bg-color) 55%, transparent), \
             color-mix(in srgb, var(--view-bg-color) 55%, transparent)), url(\"{uri}\"); background-size: cover; background-position: center; }}"
        ),
        None => String::new(),
    };
    provider.load_from_string(&css);
    if picture.is_some() {
        widget.add_css_class("with-picture");
    }
}

/// The provider that holds the picture of the open room, added once to the display.
pub fn provider() -> gtk::CssProvider {
    let provider = gtk::CssProvider::new();
    if let Some(display) = gdk::Display::default() {
        gtk::style_context_add_provider_for_display(&display, &provider, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION + 1);
    }
    provider
}

/// The chooser: a preview with two bubbles over the wallpaper, the wallpapers, a picture of
/// the person's, and the bubble colours.
pub fn open(chat: &Rc<Chat>, room_id: &str) {
    let look = Rc::new(std::cell::RefCell::new(look_of(room_id)));
    let preview = sample();
    let preview_provider = gtk::CssProvider::new();
    let page = adw::PreferencesPage::new();
    let shown = adw::PreferencesGroup::new();
    shown.add(&preview);
    page.add(&shown);
    let refresh: Rc<dyn Fn()> = {
        let (preview, provider, look) = (preview.clone(), preview_provider.clone(), look.clone());
        Rc::new(move || apply(preview.upcast_ref(), &provider, &look.borrow()))
    };
    if let Some(display) = gdk::Display::default() {
        gtk::style_context_add_provider_for_display(&display, &preview_provider, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION + 1);
    }
    page.add(&wallpaper_group(chat, &look, &refresh));
    page.add(&bubble_group(&look, &refresh));
    refresh();
    let dialog = adw::PreferencesDialog::builder().title(tr("Wallpaper and colour")).build();
    dialog.add(&page);
    let (handler, room_id) = (chat.clone(), room_id.to_string());
    dialog.connect_closed(move |_| {
        let chat = &handler;
        if let Some(display) = gdk::Display::default() {
            gtk::style_context_remove_provider_for_display(&display, &preview_provider);
        }
        let mut all = load_all();
        all.insert(room_id.clone(), look.borrow().clone());
        if let Err(error) = save_all(&all) {
            chat.toasts.add_toast(plain_toast(&error));
        }
        chat.apply_look();
    });
    dialog.present(Some(&chat.toasts));
}

/// Two bubbles over the wallpaper, as the room will look.
fn sample() -> gtk::Box {
    let timeline = gtk::Box::builder().orientation(gtk::Orientation::Vertical).css_classes(["timeline", "look-sample"]).build();
    for (own, text) in [(false, tr("The wallpaper sits behind the messages.")), (true, tr("Your bubbles take this colour."))] {
        let bubble = gtk::Label::builder().label(text).wrap(true).css_classes(["bubble", if own { "own" } else { "other" }]).build();
        bubble.set_halign(if own { gtk::Align::End } else { gtk::Align::Start });
        timeline.append(&bubble);
    }
    let frame = gtk::Box::builder().overflow(gtk::Overflow::Hidden).css_classes(["look-frame"]).build();
    frame.append(&timeline);
    timeline.set_hexpand(true);
    frame
}

fn wallpaper_group(chat: &Rc<Chat>, look: &Rc<std::cell::RefCell<Look>>, refresh: &Rc<dyn Fn()>) -> adw::PreferencesGroup {
    let group = adw::PreferencesGroup::builder().title(tr("Wallpaper")).build();
    let tiles =
        gtk::FlowBox::builder().selection_mode(gtk::SelectionMode::None).max_children_per_line(6).css_classes(["look-tiles"]).build();
    for (name, label) in wallpapers() {
        let tile = gtk::Button::builder()
            .tooltip_text(&label)
            .overflow(gtk::Overflow::Hidden)
            .css_classes(["look-tile", &format!("wallpaper-{name}")])
            .build();
        tile.set_child(Some(&gtk::Box::builder().css_classes(["timeline"]).width_request(56).height_request(56).build()));
        let (look, refresh) = (look.clone(), refresh.clone());
        tile.connect_clicked(move |_| {
            let mut chosen = look.borrow_mut();
            (chosen.wallpaper, chosen.picture) = (Some(name.to_string()), None);
            drop(chosen);
            refresh();
        });
        tiles.append(&tile);
    }
    group.add(&tiles);
    let picture = adw::ButtonRow::builder().title(tr("Choose a picture…")).build();
    let (chat, look, refresh) = (chat.clone(), look.clone(), refresh.clone());
    picture.connect_activated(move |_| choose_picture(&chat, look.clone(), refresh.clone()));
    group.add(&picture);
    group
}

fn bubble_group(look: &Rc<std::cell::RefCell<Look>>, refresh: &Rc<dyn Fn()>) -> adw::PreferencesGroup {
    let group = adw::PreferencesGroup::builder().title(tr("Your bubbles")).build();
    let tiles =
        gtk::FlowBox::builder().selection_mode(gtk::SelectionMode::None).max_children_per_line(6).css_classes(["look-tiles"]).build();
    for name in BUBBLES {
        let tile = gtk::Button::builder().css_classes(["look-swatch", "circular", &format!("bubble-{name}")]).build();
        tile.set_child(Some(&gtk::Box::builder().css_classes(["bubble", "own"]).width_request(28).height_request(28).build()));
        let (look, refresh) = (look.clone(), refresh.clone());
        tile.connect_clicked(move |_| {
            look.borrow_mut().bubble = Some(name.to_string());
            refresh();
        });
        tiles.append(&tile);
    }
    group.add(&tiles);
    group
}

/// Copies a picture into the app's data folder and makes it the wallpaper.
fn choose_picture(chat: &Rc<Chat>, look: Rc<std::cell::RefCell<Look>>, refresh: Rc<dyn Fn()>) {
    let filter = gtk::FileFilter::new();
    filter.add_mime_type("image/*");
    let filters = gtk::gio::ListStore::new::<gtk::FileFilter>();
    filters.append(&filter);
    let dialog = gtk::FileDialog::builder().title(tr("Choose a picture…")).filters(&filters).modal(true).build();
    let parent = chat.toasts.root().and_downcast::<gtk::Window>();
    let chat = chat.clone();
    glib::spawn_future_local(async move {
        let Ok(file) = dialog.open_future(parent.as_ref()).await else { return };
        let Some(source) = file.path() else { return };
        let target = glib::user_data_dir().join("buccanet").join("wallpapers").join(format!("{}.img", glib::monotonic_time()));
        let copied = std::fs::create_dir_all(target.parent().expect("a folder")).and_then(|()| std::fs::copy(&source, &target).map(|_| ()));
        match copied {
            Ok(()) => {
                let mut chosen = look.borrow_mut();
                (chosen.wallpaper, chosen.picture) = (None, Some(target));
                drop(chosen);
                refresh();
            }
            Err(error) => chat.toasts.add_toast(plain_toast(&error.to_string())),
        }
    });
}
