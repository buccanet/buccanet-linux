//! Trimming a video before it is sent: a timeline of frames across the video with two handles
//! that set the part kept, a large frame at the moment a handle points to, and the part's start,
//! end and length. Frames come from GStreamer off the main thread; nothing is encoded here, the
//! transcode of the part kept runs when the sheet sends.

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use adw::prelude::*;
use gtk::{gdk, glib};
use image::DynamicImage;

use super::video::{self, Span};
use crate::i18n::{tr, tr_f};
use crate::session::on_runtime;

/// How many frames the timeline shows.
const STRIP_FRAMES: usize = 8;
/// The timeline frames' and the large frame's longest side, in pixels.
const STRIP_SIDE: u32 = 160;
const SHOT_SIDE: u32 = 640;
const STRIP_HEIGHT: i32 = 56;
/// The shortest part that may be kept.
const SPAN_MIN_MS: u64 = 1000;
/// How far a key moves a handle.
const KEY_STEP_MS: u64 = 500;
/// How long a handle rests before its frame is fetched.
const SETTLE: Duration = Duration::from_millis(120);
const HANDLE_WIDTH: f64 = 10.0;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Handle {
    Start,
    End,
}

pub struct Trimmer {
    pub widget: gtk::Box,
    shot: gtk::Picture,
    strip: gtk::Box,
    handles: gtk::DrawingArea,
    times: gtk::Label,
    path: RefCell<Option<PathBuf>>,
    duration_ms: Cell<u64>,
    span: Cell<Span>,
    dragged: Cell<Handle>,
    /// Bumped by every new video and every frame asked, so a late answer is dropped.
    asked: Cell<u32>,
}

impl Trimmer {
    pub fn new() -> Rc<Self> {
        let handles = gtk::DrawingArea::builder().focusable(true).hexpand(true).build();
        handles.set_widget_name("trim-handles");
        handles.update_property(&[
            gtk::accessible::Property::Label(&tr("Part of the video kept")),
            gtk::accessible::Property::Description(&tr("Left and Right move the start, with Shift the end.")),
        ]);
        let trimmer = Rc::new(Self {
            widget: gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(8).css_classes(["trimmer"]).build(),
            shot: gtk::Picture::builder().vexpand(true).content_fit(gtk::ContentFit::Contain).build(),
            strip: gtk::Box::builder().homogeneous(true).css_classes(["trim-strip"]).height_request(STRIP_HEIGHT).build(),
            handles,
            times: gtk::Label::builder().css_classes(["caption", "numeric"]).build(),
            path: RefCell::new(None),
            duration_ms: Cell::new(0),
            span: Cell::new(Span { start_ms: 0, end_ms: 0 }),
            dragged: Cell::new(Handle::Start),
            asked: Cell::new(0),
        });
        trimmer.layout();
        trimmer.wire();
        trimmer
    }

    fn layout(&self) {
        let timeline = gtk::Overlay::builder().child(&self.strip).css_classes(["trim-timeline"]).build();
        timeline.add_overlay(&self.handles);
        self.widget.append(&self.shot);
        self.widget.append(&timeline);
        self.widget.append(&self.times);
    }

    fn wire(self: &Rc<Self>) {
        let weak = Rc::downgrade(self);
        self.handles.set_draw_func(move |_, cairo, width, height| {
            if let Some(trimmer) = weak.upgrade() {
                trimmer.draw(cairo, f64::from(width), f64::from(height));
            }
        });
        let drag = gtk::GestureDrag::new();
        let weak = Rc::downgrade(self);
        drag.connect_drag_begin(move |_, x, _| {
            if let Some(trimmer) = weak.upgrade() {
                trimmer.handles.grab_focus();
                trimmer.dragged.set(trimmer.nearest(x));
                trimmer.move_to(x);
            }
        });
        let weak = Rc::downgrade(self);
        drag.connect_drag_update(move |gesture, dx, _| {
            let (Some(trimmer), Some((x, _))) = (weak.upgrade(), gesture.start_point()) else { return };
            trimmer.move_to(x + dx);
        });
        self.handles.add_controller(drag);
        self.handles.add_controller(self.keys());
    }

    fn keys(self: &Rc<Self>) -> gtk::EventControllerKey {
        let keys = gtk::EventControllerKey::new();
        let weak = Rc::downgrade(self);
        keys.connect_key_pressed(move |_, key, _, modifiers| {
            let Some(trimmer) = weak.upgrade() else { return glib::Propagation::Proceed };
            let step = match key {
                gdk::Key::Left => -(KEY_STEP_MS as i64),
                gdk::Key::Right => KEY_STEP_MS as i64,
                _ => return glib::Propagation::Proceed,
            };
            let handle = if modifiers.contains(gdk::ModifierType::SHIFT_MASK) { Handle::End } else { Handle::Start };
            trimmer.dragged.set(handle);
            let at = trimmer.at(handle).saturating_add_signed(step);
            trimmer.set(handle, at);
            glib::Propagation::Stop
        });
        keys
    }

    /// Shows `path`, keeping `span` when it was trimmed before, else all of it.
    pub fn set_video(self: &Rc<Self>, path: &Path, span: Option<Span>) {
        self.asked.set(self.asked.get().wrapping_add(1));
        *self.path.borrow_mut() = Some(path.to_path_buf());
        crate::ui::clear_box(&self.strip);
        self.shot.set_paintable(None::<&gdk::Paintable>);
        self.duration_ms.set(0);
        self.times.set_label(&tr("Reading the video…"));
        let (weak, asked, path, held) = (Rc::downgrade(self), self.asked.get(), path.to_path_buf(), span);
        glib::spawn_future_local(async move {
            let read = blocking(move || timeline(&path)).await;
            let Some(trimmer) = weak.upgrade().filter(|trimmer| trimmer.asked.get() == asked) else { return };
            match read {
                Ok((duration_ms, frames)) => trimmer.show_timeline(duration_ms, frames, held),
                Err(error) => trimmer.times.set_label(&tr_f("This video cannot be read: {reason}", &[("reason", &error)])),
            }
        });
    }

    fn show_timeline(self: &Rc<Self>, duration_ms: u64, frames: Vec<DynamicImage>, held: Option<Span>) {
        self.duration_ms.set(duration_ms);
        self.span.set(held.unwrap_or(Span { start_ms: 0, end_ms: duration_ms }));
        for frame in frames {
            let picture = gtk::Picture::builder().content_fit(gtk::ContentFit::Cover).can_shrink(true).build();
            picture.set_paintable(Some(&texture(&frame)));
            self.strip.append(&picture);
        }
        self.changed();
    }

    /// The part kept, or none when it is the whole video.
    pub fn span(&self) -> Option<Span> {
        let span = self.span.get();
        let whole = self.duration_ms.get() == 0 || span == (Span { start_ms: 0, end_ms: self.duration_ms.get() });
        (!whole).then_some(span)
    }

    fn at(&self, handle: Handle) -> u64 {
        match handle {
            Handle::Start => self.span.get().start_ms,
            Handle::End => self.span.get().end_ms,
        }
    }

    fn x_of(&self, ms: u64) -> f64 {
        f64::from(self.handles.width()) * ms as f64 / self.duration_ms.get().max(1) as f64
    }

    fn nearest(&self, x: f64) -> Handle {
        let (start, end) = (self.x_of(self.at(Handle::Start)), self.x_of(self.at(Handle::End)));
        if (x - start).abs() <= (x - end).abs() { Handle::Start } else { Handle::End }
    }

    fn move_to(self: &Rc<Self>, x: f64) {
        let width = f64::from(self.handles.width()).max(1.0);
        let ms = (x.clamp(0.0, width) / width * self.duration_ms.get() as f64) as u64;
        self.set(self.dragged.get(), ms);
    }

    /// Moves a handle, keeping the part at least `SPAN_MIN_MS` long and within the video.
    fn set(self: &Rc<Self>, handle: Handle, ms: u64) {
        let (duration, span) = (self.duration_ms.get(), self.span.get());
        if duration == 0 {
            return;
        }
        self.span.set(clamped(span, handle, ms, duration));
        self.changed();
    }

    fn changed(self: &Rc<Self>) {
        let span = self.span.get();
        self.times.set_label(&tr_f(
            "{start} to {end}, {length}",
            &[("start", &clock(span.start_ms)), ("end", &clock(span.end_ms)), ("length", &clock(span.length_ms()))],
        ));
        self.handles.update_property(&[gtk::accessible::Property::ValueText(&self.times.label())]);
        self.handles.queue_draw();
        self.show_frame_later(self.at(self.dragged.get()));
    }

    /// Shows the frame at `ms` once the handle rests, dropping frames asked before.
    fn show_frame_later(self: &Rc<Self>, ms: u64) {
        self.asked.set(self.asked.get().wrapping_add(1));
        let (weak, asked) = (Rc::downgrade(self), self.asked.get());
        let Some(path) = self.path.borrow().clone() else { return };
        glib::spawn_future_local(async move {
            glib::timeout_future(SETTLE).await;
            if weak.upgrade().is_none_or(|trimmer| trimmer.asked.get() != asked) {
                return;
            }
            let shot = blocking(move || video::frames(&path, &[ms], Some(SHOT_SIDE))).await;
            let Some(trimmer) = weak.upgrade().filter(|trimmer| trimmer.asked.get() == asked) else { return };
            if let Some(frame) = shot.ok().and_then(|mut frames| frames.pop()) {
                trimmer.shot.set_paintable(Some(&texture(&frame)));
            }
        });
    }

    /// The part outside the kept one dimmed, a frame around the kept one, and its two handles.
    fn draw(&self, cairo: &gtk::cairo::Context, width: f64, height: f64) {
        if self.duration_ms.get() == 0 {
            return;
        }
        let (start, end) = (self.x_of(self.at(Handle::Start)), self.x_of(self.at(Handle::End)));
        cairo.set_source_rgba(0.0, 0.0, 0.0, 0.55);
        cairo.rectangle(0.0, 0.0, start, height);
        cairo.rectangle(end, 0.0, width - end, height);
        let _ = cairo.fill();
        let accent = adw::StyleManager::default().accent_color_rgba();
        cairo.set_source_rgba(f64::from(accent.red()), f64::from(accent.green()), f64::from(accent.blue()), 1.0);
        cairo.set_line_width(3.0);
        cairo.rectangle(start, 1.5, end - start, height - 3.0);
        let _ = cairo.stroke();
        for x in [start, end - HANDLE_WIDTH] {
            cairo.rectangle(x.clamp(0.0, width - HANDLE_WIDTH), 0.0, HANDLE_WIDTH, height);
        }
        let _ = cairo.fill();
    }
}

/// The span after moving `handle` to `ms`, at least `SPAN_MIN_MS` long and within the video.
fn clamped(span: Span, handle: Handle, ms: u64, duration: u64) -> Span {
    let shortest = SPAN_MIN_MS.min(duration);
    match handle {
        Handle::Start => Span { start_ms: ms.min(span.end_ms.saturating_sub(shortest)), ..span },
        Handle::End => Span { end_ms: ms.clamp(span.start_ms + shortest, duration), ..span },
    }
}

/// The video's length and frames spread across it.
fn timeline(path: &Path) -> Result<(u64, Vec<DynamicImage>), String> {
    let info = video::probe(path)?;
    let step = info.duration_ms / STRIP_FRAMES as u64;
    let moments: Vec<u64> = (0..STRIP_FRAMES as u64).map(|index| index * step + step / 2).collect();
    Ok((info.duration_ms, video::frames(path, &moments, Some(STRIP_SIDE))?))
}

async fn blocking<T: Send + 'static>(work: impl FnOnce() -> Result<T, String> + Send + 'static) -> Result<T, String> {
    on_runtime(async move { tokio::task::spawn_blocking(work).await.unwrap_or_else(|error| Err(error.to_string())) }).await
}

fn texture(frame: &DynamicImage) -> gdk::MemoryTexture {
    let rgba = frame.to_rgba8();
    let (width, height) = rgba.dimensions();
    let bytes = glib::Bytes::from_owned(rgba.into_raw());
    gdk::MemoryTexture::new(width as i32, height as i32, gdk::MemoryFormat::R8g8b8a8, &bytes, width as usize * 4)
}

/// A moment as minutes and seconds, with tenths under a minute.
fn clock(ms: u64) -> String {
    let seconds = ms / 1000;
    if seconds < 60 {
        return format!("0:{:02}.{}", seconds, ms % 1000 / 100);
    }
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_handle_stays_within_the_video_and_keeps_a_second() {
        let whole = Span { start_ms: 0, end_ms: 10_000 };
        assert_eq!(clamped(whole, Handle::Start, 9_800, 10_000), Span { start_ms: 9_000, end_ms: 10_000 });
        assert_eq!(clamped(whole, Handle::End, 50_000, 10_000), whole);
        let kept = Span { start_ms: 4_000, end_ms: 10_000 };
        assert_eq!(clamped(kept, Handle::End, 4_200, 10_000), Span { start_ms: 4_000, end_ms: 5_000 });
        assert_eq!(clock(3_400), "0:03.4");
        assert_eq!(clock(75_000), "1:15");
    }
}
