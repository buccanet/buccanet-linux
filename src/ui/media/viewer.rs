//! Photos and videos full screen: the room's media in order, Left and Right, the arrows or a
//! sideways swipe to move between them, a zoom by double click or tap, Ctrl and the wheel, or a
//! pinch around the fingers, a drag to move around a zoomed picture, Save and Copy, and Escape
//! or a swipe down to close, the picture shrinking and fading with the finger and coming back
//! when let go short.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use buccanet_sdk::{AttachmentKind, ChatMessage};
use gtk::prelude::*;
use gtk::{gdk, glib};

use crate::i18n::tr_f;
use crate::session::on_runtime;
use crate::ui::chat::Chat;
use crate::ui::{format, plain_toast};

/// The zoom a double click gives, and the most there is.
const ZOOM_IN: f64 = 2.5;
const ZOOM_MAX: f64 = 6.0;
/// How far a swipe down closes the viewer, and a sideways one moves to the next item, in pixels.
const SWIPE_CLOSE: f64 = 140.0;
const SWIPE_STEP: f64 = 100.0;
/// How long a picture let go short of closing takes to come back.
const SETTLE_MS: u32 = 180;

/// What a control of the viewer does.
type ViewerAction = fn(&Rc<Viewer>);

struct Viewer {
    chat: Rc<Chat>,
    window: gtk::Window,
    items: Vec<(ChatMessage, usize)>,
    at: Cell<usize>,
    stage: gtk::ScrolledWindow,
    picture: gtk::Picture,
    title: gtk::Label,
    zoom: Cell<f64>,
    /// Where the stage scrolls once the zoomed picture is laid out, to keep the pinch's focus
    /// under the fingers.
    focus_scroll: Cell<Option<(f64, f64)>>,
    video: RefCell<Option<gtk::Video>>,
}

fn button(icon: &str, said: &str) -> gtk::Button {
    let button = gtk::Button::builder().icon_name(icon).tooltip_text(said).css_classes(["osd", "circular"]).build();
    button.update_property(&[gtk::accessible::Property::Label(said)]);
    button
}

/// Opens the viewer at one attachment of a message.
pub fn open(chat: &Rc<Chat>, message: &ChatMessage, index: usize) {
    let items = chat.conversation.media_items();
    let at = items.iter().position(|(shown, place)| shown.id == message.id && *place == index).unwrap_or(0);
    let picture = gtk::Picture::builder().content_fit(gtk::ContentFit::Contain).can_shrink(true).build();
    let stage = gtk::ScrolledWindow::builder().child(&picture).hexpand(true).vexpand(true).build();
    let window = gtk::Window::builder()
        .modal(true)
        .decorated(false)
        .css_classes(["media-viewer"])
        .title(crate::i18n::tr("Photos and videos"))
        .build();
    if let Some(parent) = chat.toasts.root().and_downcast::<gtk::Window>() {
        window.set_transient_for(Some(&parent));
        window.set_default_size(parent.width(), parent.height());
    }
    let viewer = Rc::new(Viewer {
        chat: chat.clone(),
        window,
        items,
        at: Cell::new(at),
        stage,
        picture,
        title: gtk::Label::builder().css_classes(["osd", "viewer-title"]).build(),
        zoom: Cell::new(1.0),
        focus_scroll: Cell::new(None),
        video: RefCell::new(None),
    });
    viewer.layout();
    viewer.show();
    // The viewer lives as long as its window: its buttons hold it weakly.
    let keeper = RefCell::new(Some(viewer.clone()));
    viewer.window.connect_close_request(move |_| {
        keeper.take();
        glib::Propagation::Proceed
    });
    viewer.window.present();
    viewer.window.fullscreen();
}

impl Viewer {
    fn layout(self: &Rc<Self>) {
        let overlay = gtk::Overlay::builder().child(&self.stage).build();
        let top = gtk::Box::builder().halign(gtk::Align::Fill).valign(gtk::Align::Start).css_classes(["viewer-bar"]).build();
        let (save, copy, close) = (
            button("document-save-symbolic", &crate::i18n::tr("Save")),
            button("edit-copy-symbolic", &crate::i18n::tr("Copy")),
            button("window-close-symbolic", &crate::i18n::tr("Close")),
        );
        close.set_widget_name("viewer-close");
        self.title.set_hexpand(true);
        self.title.set_xalign(0.0);
        top.append(&self.title);
        top.append(&save);
        top.append(&copy);
        top.append(&close);
        overlay.add_overlay(&top);
        let (previous, next) =
            (button("go-previous-symbolic", &crate::i18n::tr("Previous")), button("go-next-symbolic", &crate::i18n::tr("Next")));
        previous.set_halign(gtk::Align::Start);
        next.set_halign(gtk::Align::End);
        for arrow in [&previous, &next] {
            arrow.set_valign(gtk::Align::Center);
            arrow.add_css_class("viewer-arrow");
            overlay.add_overlay(arrow);
        }
        self.window.set_child(Some(&overlay));
        let steps: [(&gtk::Button, ViewerAction); 5] = [
            (&previous, |viewer| viewer.step(-1)),
            (&next, |viewer| viewer.step(1)),
            (&close, |viewer| viewer.close()),
            (&save, Self::save),
            (&copy, Self::copy),
        ];
        for (control, act) in steps {
            let weak = Rc::downgrade(self);
            control.connect_clicked(move |_| {
                if let Some(viewer) = weak.upgrade() {
                    act(&viewer);
                }
            });
        }
        self.keys();
        self.gestures();
    }

    fn keys(self: &Rc<Self>) {
        let keys = gtk::EventControllerKey::new();
        let weak = Rc::downgrade(self);
        keys.connect_key_pressed(move |_, key, _, _| {
            let Some(viewer) = weak.upgrade() else { return glib::Propagation::Proceed };
            match key {
                gdk::Key::Left => viewer.step(-1),
                gdk::Key::Right => viewer.step(1),
                gdk::Key::Escape => viewer.close(),
                gdk::Key::plus | gdk::Key::equal => viewer.set_zoom(viewer.zoom.get() * 1.25),
                gdk::Key::minus => viewer.set_zoom(viewer.zoom.get() / 1.25),
                _ => return glib::Propagation::Proceed,
            }
            glib::Propagation::Stop
        });
        self.window.add_controller(keys);
    }

    fn gestures(self: &Rc<Self>) {
        // In the capture phase, so the stage's own touch scrolling leaves the double tap to it.
        let double = gtk::GestureClick::builder().propagation_phase(gtk::PropagationPhase::Capture).build();
        let weak = Rc::downgrade(self);
        double.connect_pressed(move |_, presses, _, _| {
            if let (2, Some(viewer)) = (presses, weak.upgrade()) {
                viewer.set_zoom(if viewer.zoom.get() > 1.0 { 1.0 } else { ZOOM_IN });
            }
        });
        self.stage.add_controller(double);
        self.pinch();
        let wheel = gtk::EventControllerScroll::new(gtk::EventControllerScrollFlags::VERTICAL);
        let weak = Rc::downgrade(self);
        wheel.connect_scroll(move |controller, _, dy| {
            let ctrl = controller.current_event_state().contains(gdk::ModifierType::CONTROL_MASK);
            let Some(viewer) = weak.upgrade().filter(|_| ctrl) else { return glib::Propagation::Proceed };
            viewer.set_zoom(viewer.zoom.get() * if dy < 0.0 { 1.15 } else { 1.0 / 1.15 });
            glib::Propagation::Stop
        });
        self.stage.add_controller(wheel);
        self.swipes();
    }

    /// A pinch zooms around the point between the fingers.
    fn pinch(self: &Rc<Self>) {
        let pinch = gtk::GestureZoom::new();
        let (weak, start) = (Rc::downgrade(self), Rc::new(Cell::new(1.0)));
        let (begin, begun) = (start.clone(), weak.clone());
        pinch.connect_begin(move |_, _| begin.set(begun.upgrade().map_or(1.0, |viewer| viewer.zoom.get())));
        pinch.connect_scale_changed(move |gesture, scale| {
            let Some(viewer) = weak.upgrade() else { return };
            let focus = gesture.bounding_box_center().unwrap_or((viewer.stage.width() as f64 / 2.0, viewer.stage.height() as f64 / 2.0));
            viewer.zoom_at(start.get() * scale, focus);
        });
        self.stage.add_controller(pinch);
        for adjustment in [self.stage.hadjustment(), self.stage.vadjustment()] {
            let weak = Rc::downgrade(self);
            adjustment.connect_changed(move |_| {
                if let Some(viewer) = weak.upgrade() {
                    viewer.scroll_to_focus();
                }
            });
        }
    }

    /// Zooms keeping the picture's point under `focus`, in the stage's coordinates, where it is.
    fn zoom_at(&self, zoom: f64, focus: (f64, f64)) {
        let before = self.zoom.get();
        let (across, down) = (self.stage.hadjustment().value() + focus.0, self.stage.vadjustment().value() + focus.1);
        self.set_zoom(zoom);
        let ratio = self.zoom.get() / before;
        self.focus_scroll.set(Some((across * ratio - focus.0, down * ratio - focus.1)));
    }

    /// Once the zoomed picture is laid out, scrolls to where the pinch asked.
    fn scroll_to_focus(&self) {
        let Some((across, down)) = self.focus_scroll.get() else { return };
        self.stage.hadjustment().set_value(across);
        self.stage.vadjustment().set_value(down);
        let (h, v) = (self.stage.hadjustment(), self.stage.vadjustment());
        if h.upper() - h.page_size() >= across && v.upper() - v.page_size() >= down {
            self.focus_scroll.set(None);
        }
    }

    /// At the picture's own size, a finger down shrinks and fades it, closing past the
    /// threshold and coming back short of it; sideways it moves to the next or previous item.
    fn swipes(self: &Rc<Self>) {
        let swipe = gtk::GestureDrag::builder().touch_only(true).build();
        let weak = Rc::downgrade(self);
        swipe.connect_drag_update(move |_, x, y| {
            if let Some(viewer) = weak.upgrade().filter(|viewer| viewer.zoom.get() <= 1.0 && y > x.abs()) {
                viewer.follow_down(y);
            }
        });
        let weak = Rc::downgrade(self);
        swipe.connect_drag_end(move |_, x, y| {
            let Some(viewer) = weak.upgrade().filter(|viewer| viewer.zoom.get() <= 1.0) else { return };
            if y > SWIPE_CLOSE && y > x.abs() {
                viewer.close();
            } else if x.abs() > SWIPE_STEP && x.abs() > y.abs() {
                viewer.step(if x < 0.0 { 1 } else { -1 });
            } else {
                viewer.settle(y.max(0.0));
            }
        });
        self.stage.add_controller(swipe);
    }

    /// The picture lowered by `down` pixels, smaller and fainter as it goes.
    fn follow_down(&self, down: f64) {
        self.picture.set_margin_top(down.max(0.0) as i32);
        self.picture.set_opacity(1.0 - (down / (SWIPE_CLOSE * 3.0)).clamp(0.0, 0.6));
    }

    /// Brings the picture back from `down` to its place.
    fn settle(self: &Rc<Self>, down: f64) {
        let weak = Rc::downgrade(self);
        let target = adw::CallbackAnimationTarget::new(move |value| {
            if let Some(viewer) = weak.upgrade() {
                viewer.follow_down(value);
            }
        });
        let animation = adw::TimedAnimation::new(&self.picture, down, 0.0, SETTLE_MS, target);
        adw::prelude::AnimationExt::play(&animation);
    }

    fn set_zoom(&self, zoom: f64) {
        let zoom = zoom.clamp(1.0, ZOOM_MAX);
        self.zoom.set(zoom);
        let fit = zoom <= 1.0;
        self.picture.set_can_shrink(fit);
        let (width, height) = (self.stage.width(), self.stage.height());
        let request = |side: i32| if fit { -1 } else { (f64::from(side) * zoom) as i32 };
        self.picture.set_size_request(request(width), request(height));
    }

    fn step(self: &Rc<Self>, by: isize) {
        let next = self.at.get() as isize + by;
        if next >= 0 && (next as usize) < self.items.len() {
            self.at.set(next as usize);
            self.show();
        }
    }

    fn show(self: &Rc<Self>) {
        self.set_zoom(1.0);
        self.follow_down(0.0);
        if let Some(video) = self.video.take() {
            video.set_file(None::<&gtk::gio::File>);
        }
        let Some((message, index)) = self.items.get(self.at.get()).cloned() else { return };
        let Some(attachment) = message.attachments.get(index).cloned() else { return };
        let when = format::local_of_iso(&message.at).map(|moment| format::contextual(&moment, &format::now())).unwrap_or_default();
        let count = (self.at.get() + 1).to_string();
        let total = self.items.len().to_string();
        self.title.set_label(&tr_f(
            "{author} · {when} · {at} of {count}",
            &[("author", &message.author_name), ("when", &when), ("at", &count), ("count", &total)],
        ));
        if attachment.kind == AttachmentKind::Video {
            self.play_video(&attachment.id);
        } else {
            self.stage.set_child(Some(&self.picture));
            self.chat.conversation.context.media.show(&self.chat.client, &self.picture, &attachment.id, true);
        }
    }

    /// A video plays from a copy in the cache folder, as GTK's media files read from a path.
    fn play_video(self: &Rc<Self>, id: &str) {
        let (viewer, client, id) = (self.clone(), self.chat.client.clone(), id.to_string());
        glib::spawn_future_local(async move {
            let asked = id.clone();
            let Some(bytes) = on_runtime(async move { client.media(&asked).await }).await else { return };
            let path = glib::user_cache_dir().join("buccanet").join(format!("video-{id}.mp4"));
            if std::fs::create_dir_all(path.parent().expect("a folder")).and_then(|()| std::fs::write(&path, bytes)).is_err() {
                return;
            }
            let video = gtk::Video::builder().autoplay(true).hexpand(true).vexpand(true).build();
            video.set_filename(Some(&path));
            viewer.stage.set_child(Some(&video));
            *viewer.video.borrow_mut() = Some(video);
        });
    }

    fn current(&self) -> Option<(ChatMessage, usize)> {
        self.items.get(self.at.get()).cloned()
    }

    fn save(self: &Rc<Self>) {
        let Some((message, index)) = self.current() else { return };
        super::save_attachment(&self.chat, &message, index, Some(&self.window));
    }

    /// Copies the photo, for pasting into another app.
    fn copy(self: &Rc<Self>) {
        let Some((message, index)) = self.current() else { return };
        let texture = message.attachments.get(index).and_then(|attachment| self.chat.conversation.context.media.best(&attachment.id));
        if let Some(texture) = texture {
            self.window.clipboard().set_texture(&texture);
            self.chat.toasts.add_toast(plain_toast(&crate::i18n::tr("Copied")));
        }
    }

    fn close(&self) {
        if let Some(video) = self.video.take() {
            video.set_file(None::<&gtk::gio::File>);
        }
        self.window.close();
    }
}
