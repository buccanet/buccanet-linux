//! The screen between picking and sending: the items numbered in the order they go, each shown
//! large (photos in the editor with rotate, crop, drawing and undo), a caption for each, and HD
//! for photos. Send prepares every item off the main thread and queues one message, or one per
//! item when their captions differ.

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;

use adw::prelude::*;
use buccanet_sdk::AttachmentDraft;
use gtk::glib;
use image::DynamicImage;

use super::editor::{self, Editor, Mode};
use super::prepare::{self, Stroke};
use super::video;
use crate::i18n::{tr, tr_f};
use crate::session::on_runtime;
use crate::ui::chat::Chat;
use crate::ui::{clear_box, plain_toast};

/// What a message carries at most.
pub const ITEMS_MAX: usize = 10;
const SHEET_WIDTH: i32 = 760;
const SHEET_HEIGHT: i32 = 640;
/// The drawing colours: red, yellow, green, blue, white and black.
const COLOURS: [[u8; 4]; 6] =
    [[255, 59, 48, 255], [255, 204, 0, 255], [52, 199, 89, 255], [0, 122, 255, 255], [255, 255, 255, 255], [0, 0, 0, 255]];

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
    Video {
        name: Option<String>,
        path: PathBuf,
    },
    File {
        name: String,
        mime: String,
        bytes: Vec<u8>,
    },
}

impl Item {
    fn label(&self) -> String {
        match self {
            Item::Photo { name, .. } | Item::Gif { name, .. } => name.clone().unwrap_or_else(|| tr("Photo")),
            Item::Video { name, .. } => name.clone().unwrap_or_else(|| tr("Video")),
            Item::File { name, .. } => name.clone(),
        }
    }
}

/// An item with the caption written for it.
struct Picked {
    item: Item,
    caption: String,
}

struct Sheet {
    chat: Rc<Chat>,
    room_id: String,
    items: RefCell<Vec<Picked>>,
    shown: Cell<usize>,
    dialog: adw::Dialog,
    strip: gtk::Box,
    stage: gtk::Stack,
    other: adw::StatusPage,
    editor: Rc<Editor>,
    tools: gtk::Box,
    caption: gtk::Entry,
    hd: gtk::ToggleButton,
    send: gtk::Button,
}

/// Opens the sheet for the items picked for the open room.
pub fn open(chat: &Rc<Chat>, items: Vec<Item>) {
    let Some(room_id) = chat.composer.room() else { return };
    if items.is_empty() {
        return;
    }
    let items: Vec<Picked> = items.into_iter().take(ITEMS_MAX).map(|item| Picked { item, caption: String::new() }).collect();
    let sheet = Rc::new(Sheet {
        chat: chat.clone(),
        room_id,
        items: RefCell::new(items),
        shown: Cell::new(0),
        dialog: adw::Dialog::builder().title(tr("Send")).content_width(SHEET_WIDTH).content_height(SHEET_HEIGHT).build(),
        strip: gtk::Box::builder().css_classes(["media-strip"]).build(),
        stage: gtk::Stack::builder().vexpand(true).build(),
        other: adw::StatusPage::new(),
        editor: Editor::new(),
        tools: gtk::Box::builder().css_classes(["editor-tools"]).halign(gtk::Align::Center).build(),
        caption: gtk::Entry::builder().placeholder_text(tr("Add a caption")).hexpand(true).build(),
        hd: gtk::ToggleButton::builder().label("HD").tooltip_text(tr("Send photos in high definition")).build(),
        send: gtk::Button::builder().label(tr("Send")).css_classes(["suggested-action"]).build(),
    });
    sheet.layout();
    sheet.draw_strip();
    sheet.show(0);
    // The sheet lives as long as its dialog: its buttons hold it weakly.
    let keeper = RefCell::new(Some(sheet.clone()));
    sheet.dialog.connect_closed(move |_| {
        keeper.take();
    });
    sheet.dialog.present(Some(&chat.toasts));
}

impl Sheet {
    fn layout(self: &Rc<Self>) {
        self.caption.set_widget_name("caption");
        self.send.set_widget_name("media-send");
        self.stage.add_named(&self.editor.widget, Some("photo"));
        self.stage.add_named(&self.other, Some("other"));
        self.build_tools();
        let header = adw::HeaderBar::new();
        header.pack_end(&self.send);
        let footer = gtk::Box::builder().css_classes(["media-footer"]).build();
        footer.append(&self.caption);
        footer.append(&self.hd);
        let column = gtk::Box::builder().orientation(gtk::Orientation::Vertical).css_classes(["media-sheet"]).build();
        column.append(&gtk::ScrolledWindow::builder().vscrollbar_policy(gtk::PolicyType::Never).child(&self.strip).build());
        column.append(&self.stage);
        column.append(&self.tools);
        column.append(&footer);
        let view = adw::ToolbarView::new();
        view.add_top_bar(&header);
        view.set_content(Some(&column));
        self.dialog.set_child(Some(&view));
        let weak = Rc::downgrade(self);
        self.send.connect_clicked(move |_| {
            if let Some(sheet) = weak.upgrade() {
                sheet.send();
            }
        });
        let weak = Rc::downgrade(self);
        self.caption.connect_activate(move |_| {
            if let Some(sheet) = weak.upgrade() {
                sheet.send();
            }
        });
    }

    fn build_tools(self: &Rc<Self>) {
        let rotate = tool("object-rotate-right-symbolic", &tr("Rotate"), "rotate");
        let editor = self.editor.clone();
        rotate.connect_clicked(move |_| editor.transform(editor::turned));
        let crop = gtk::ToggleButton::builder().icon_name("buccanet-crop-symbolic").tooltip_text(tr("Crop")).build();
        let draw = gtk::ToggleButton::builder().icon_name("document-edit-symbolic").tooltip_text(tr("Draw")).group(&crop).build();
        let apply = tool("object-select-symbolic", &tr("Apply the crop"), "apply-crop");
        let undo = tool("edit-undo-symbolic", &tr("Undo"), "undo");
        // Apply shows with the crop; Undo stays, ready while there is a stroke, turn or crop to take back.
        let (editor, own) = (self.editor.clone(), apply.clone());
        crop.connect_toggled(move |toggle| {
            if toggle.is_active() {
                editor.set_mode(Mode::Crop);
            }
            own.set_visible(toggle.is_active());
        });
        let editor = self.editor.clone();
        draw.connect_toggled(move |toggle| {
            if toggle.is_active() {
                editor.set_mode(Mode::Draw);
            }
        });
        let ready = undo.clone();
        self.editor.connect_history(move |can_undo| ready.set_sensitive(can_undo));
        let editor = self.editor.clone();
        apply.connect_clicked(move |_| editor.transform(editor::cropped));
        let editor = self.editor.clone();
        undo.connect_clicked(move |_| editor.undo());
        apply.set_visible(false);
        for widget in [rotate.upcast_ref::<gtk::Widget>(), crop.upcast_ref(), apply.upcast_ref(), draw.upcast_ref(), undo.upcast_ref()] {
            self.tools.append(widget);
        }
        self.tools.append(&self.swatches(&draw));
    }

    fn swatches(&self, draw: &gtk::ToggleButton) -> gtk::Box {
        let row = gtk::Box::builder().css_classes(["swatches"]).build();
        let mut group: Option<gtk::ToggleButton> = None;
        for color in COLOURS {
            let swatch = gtk::ToggleButton::builder().css_classes(["swatch", "circular"]).active(group.is_none()).build();
            swatch.set_group(group.as_ref());
            let [r, g, b, _] = color;
            swatch.set_tooltip_text(Some(&format!("#{r:02x}{g:02x}{b:02x}")));
            swatch.add_css_class(&format!("swatch-{r:02x}{g:02x}{b:02x}"));
            let editor = self.editor.clone();
            swatch.connect_toggled(move |swatch| {
                if swatch.is_active() {
                    editor.set_color(color);
                }
            });
            row.append(&swatch);
            group.get_or_insert(swatch);
        }
        draw.bind_property("active", &row, "visible").sync_create().build();
        row
    }

    /// The numbered items, the one shown highlighted, each with a button that takes it out.
    fn draw_strip(self: &Rc<Self>) {
        clear_box(&self.strip);
        for (index, Picked { item, .. }) in self.items.borrow().iter().enumerate() {
            let chip = gtk::Box::builder().css_classes(["linked"]).build();
            let pick =
                gtk::ToggleButton::builder().label(format!("{} {}", index + 1, item.label())).active(index == self.shown.get()).build();
            let remove = gtk::Button::builder().icon_name("window-close-symbolic").tooltip_text(tr("Remove")).build();
            let weak = Rc::downgrade(self);
            pick.connect_clicked(move |_| {
                if let Some(sheet) = weak.upgrade() {
                    sheet.show(index);
                }
            });
            let weak = Rc::downgrade(self);
            remove.connect_clicked(move |_| {
                if let Some(sheet) = weak.upgrade() {
                    sheet.remove(index);
                }
            });
            chip.append(&pick);
            chip.append(&remove);
            self.strip.append(&chip);
        }
    }

    /// Keeps the edits and caption of the item shown, then shows another item with its caption.
    fn show(self: &Rc<Self>, index: usize) {
        self.keep_edits();
        self.shown.set(index);
        let items = self.items.borrow();
        let Some(Picked { item, caption }) = items.get(index) else { return };
        self.caption.set_text(caption);
        let placeholder =
            if items.len() > 1 { tr_f("Caption for item {number}", &[("number", &(index + 1).to_string())]) } else { tr("Add a caption") };
        self.caption.set_placeholder_text(Some(&placeholder));
        match item {
            Item::Photo { image, strokes, .. } => {
                self.editor.set_image(image.clone(), strokes.clone());
                self.stage.set_visible_child_name("photo");
            }
            other => {
                let (icon, detail) = match other {
                    Item::Video { .. } => ("video-x-generic-symbolic", tr("Video, sent as H.264 within 16 MB")),
                    Item::Gif { bytes, .. } | Item::File { bytes, .. } => {
                        ("text-x-generic-symbolic", glib::format_size(bytes.len() as u64).to_string())
                    }
                    Item::Photo { .. } => unreachable!("handled above"),
                };
                self.other.set_icon_name(Some(icon));
                self.other.set_title(&other.label());
                self.other.set_description(Some(&detail));
                self.stage.set_visible_child_name("other");
            }
        }
        self.tools.set_visible(matches!(item, Item::Photo { .. }));
        // HD only changes photos.
        self.hd.set_visible(items.iter().any(|picked| matches!(picked.item, Item::Photo { .. })));
        drop(items);
        self.draw_strip();
    }

    fn keep_edits(&self) {
        let mut items = self.items.borrow_mut();
        let Some(picked) = items.get_mut(self.shown.get()) else { return };
        picked.caption = self.caption.text().trim().to_string();
        let Some((image, edits)) = self.editor.take() else { return };
        if let Item::Photo { image: kept, strokes, .. } = &mut picked.item {
            *kept = image;
            *strokes = edits;
        }
    }

    fn remove(self: &Rc<Self>, index: usize) {
        self.keep_edits();
        self.items.borrow_mut().remove(index);
        let count = self.items.borrow().len();
        if count == 0 {
            self.dialog.close();
            return;
        }
        let shown = self.shown.get();
        let next = if index < shown { shown - 1 } else { shown.min(count - 1) };
        // Nothing to keep from the editor: the item it showed may be gone.
        self.shown.set(usize::MAX);
        self.show(next);
    }

    /// Prepares every item off the main thread, then queues them in the messages their captions
    /// make. The sheet stays, with its items, when one cannot be prepared.
    fn send(self: &Rc<Self>) {
        if !self.send.is_sensitive() {
            return;
        }
        self.keep_edits();
        let (items, captions): (Vec<Item>, Vec<String>) =
            self.items.borrow().iter().map(|picked| (picked.item.clone(), picked.caption.clone())).unzip();
        let hd = self.hd.is_active();
        let busy = crate::ui::busy::Busy::start(&self.send);
        let sheet = self.clone();
        glib::spawn_future_local(async move {
            let prepared = on_runtime(async move {
                tokio::task::spawn_blocking(move || prepare_all(items, hd)).await.unwrap_or_else(|error| Err(error.to_string()))
            })
            .await;
            match prepared {
                Ok(mut drafts) => {
                    sheet.dialog.close();
                    for (caption, count) in messages_of(&captions) {
                        let carried: Vec<AttachmentDraft> = drafts.drain(..count).collect();
                        crate::ui::sending::send_media(&sheet.chat, sheet.room_id.clone(), caption, carried).await;
                    }
                }
                Err(error) => {
                    sheet.chat.toasts.add_toast(plain_toast(&tr_f("Not sent: {reason}", &[("reason", &error)])));
                    drop(busy);
                }
            }
        });
    }
}

fn tool(icon: &str, said: &str, name: &str) -> gtk::Button {
    let button = gtk::Button::builder().icon_name(icon).tooltip_text(said).build();
    button.set_widget_name(name);
    button
}

/// The messages the items go in, as their caption and how many items each carries, in the order
/// picked: one for them all when only the first item has words or every item has the same, else
/// one per item with its own caption.
fn messages_of(captions: &[String]) -> Vec<(String, usize)> {
    let Some((first, rest)) = captions.split_first() else { return Vec::new() };
    if rest.iter().all(|caption| caption.is_empty() || caption == first) {
        return vec![(first.clone(), captions.len())];
    }
    captions.iter().map(|caption| (caption.clone(), 1)).collect()
}

/// Each item as an attachment: photos painted, resized and compressed; videos transcoded.
fn prepare_all(items: Vec<Item>, hd: bool) -> Result<Vec<AttachmentDraft>, String> {
    items
        .into_iter()
        .map(|item| match item {
            Item::Photo { name, image, strokes } => prepare::image_draft(&prepare::draw(&image, &strokes), hd, name),
            Item::Gif { name, bytes } => prepare::gif_draft(bytes, name),
            Item::Video { name, path } => {
                let folder = glib::user_cache_dir().join("buccanet");
                std::fs::create_dir_all(&folder).map_err(|error| error.to_string())?;
                video::video_draft(&path, name, folder.join(format!("video-{}.mp4", glib::monotonic_time())))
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
