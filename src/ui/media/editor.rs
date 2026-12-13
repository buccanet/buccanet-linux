//! The photo being prepared: shown whole, with the lines drawn on it and the crop frame on
//! top. Drawing adds strokes in the chosen colour; cropping drags a frame and Apply keeps what is
//! inside; rotating turns the photo a quarter. Strokes are painted into the photo before it turns
//! or is cropped, and again before it is sent. Undo takes back the last stroke, then the last
//! crop or turn, back to the photo as picked: each turn and crop keeps the state before it.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gtk::prelude::*;
use gtk::{gdk, glib};
use image::DynamicImage;

use super::prepare::{self, Stroke};
use crate::session::on_runtime;

/// The width of a stroke, as a share of the photo's shorter side.
const STROKE_WIDTH: f32 = 0.012;

/// Told whether the editor holds anything to undo.
type OnHistory = Box<dyn Fn(bool)>;

/// A crop frame: left, top, width and height, as shares of the photo's size.
pub type Frame = (f32, f32, f32, f32);
/// A change to the photo, given the crop frame drawn.
pub type Change = fn(&DynamicImage, Option<Frame>) -> DynamicImage;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    View,
    Draw,
    Crop,
}

/// Where the photo sits in the editor: its offset and scale.
#[derive(Debug, Clone, Copy)]
struct Fit {
    x: f64,
    y: f64,
    scale: f64,
    width: f64,
    height: f64,
}

pub struct Editor {
    pub widget: gtk::Overlay,
    picture: gtk::Picture,
    marks: gtk::DrawingArea,
    image: RefCell<Option<DynamicImage>>,
    strokes: Rc<RefCell<Vec<Stroke>>>,
    /// The photo and its strokes before each turn or crop, the latest last.
    history: RefCell<Vec<(DynamicImage, Vec<Stroke>)>>,
    /// Told whether there is anything to undo.
    on_history: RefCell<Option<OnHistory>>,
    crop: Rc<Cell<Option<Frame>>>,
    mode: Cell<Mode>,
    color: Cell<[u8; 4]>,
}

/// Where a photo of `size` fits in an area, whole and centred.
fn fit(area: (f64, f64), size: (u32, u32)) -> Fit {
    let (width, height) = (f64::from(size.0.max(1)), f64::from(size.1.max(1)));
    let scale = (area.0 / width).min(area.1 / height);
    Fit { x: (area.0 - width * scale) / 2.0, y: (area.1 - height * scale) / 2.0, scale, width, height }
}

fn texture_of(image: &DynamicImage) -> gdk::Texture {
    let rgba = image.to_rgba8();
    let (width, height) = rgba.dimensions();
    let bytes = glib::Bytes::from_owned(rgba.into_raw());
    gdk::MemoryTexture::new(width as i32, height as i32, gdk::MemoryFormat::R8g8b8a8, &bytes, (width * 4) as usize).upcast()
}

impl Editor {
    pub fn new() -> Rc<Self> {
        let picture = gtk::Picture::builder().content_fit(gtk::ContentFit::Contain).hexpand(true).vexpand(true).build();
        let marks = gtk::DrawingArea::builder().hexpand(true).vexpand(true).build();
        let widget = gtk::Overlay::builder().child(&picture).css_classes(["photo-editor"]).build();
        widget.add_overlay(&marks);
        let editor = Rc::new(Self {
            widget,
            picture,
            marks,
            image: RefCell::default(),
            strokes: Rc::default(),
            history: RefCell::default(),
            on_history: RefCell::default(),
            crop: Rc::default(),
            mode: Cell::new(Mode::View),
            color: Cell::new([255, 59, 48, 255]),
        });
        editor.draw_marks();
        editor.follow_pointer();
        editor
    }

    /// Shows another photo with its strokes; what was undoable belonged to the one before.
    pub fn set_image(&self, image: DynamicImage, strokes: Vec<Stroke>) {
        self.history.borrow_mut().clear();
        self.show(image, strokes);
    }

    fn show(&self, image: DynamicImage, strokes: Vec<Stroke>) {
        self.picture.set_paintable(Some(&texture_of(&image)));
        *self.image.borrow_mut() = Some(image);
        *self.strokes.borrow_mut() = strokes;
        self.crop.set(None);
        self.marks.queue_draw();
        self.tell_history();
    }

    pub fn connect_history(&self, changed: impl Fn(bool) + 'static) {
        *self.on_history.borrow_mut() = Some(Box::new(changed));
        self.tell_history();
    }

    fn tell_history(&self) {
        let can_undo = !self.strokes.borrow().is_empty() || !self.history.borrow().is_empty();
        if let Some(changed) = self.on_history.borrow().as_ref() {
            changed(can_undo);
        }
    }

    /// The photo and its strokes as they stand.
    pub fn take(&self) -> Option<(DynamicImage, Vec<Stroke>)> {
        Some((self.image.borrow().clone()?, self.strokes.borrow().clone()))
    }

    pub fn set_mode(&self, mode: Mode) {
        self.mode.set(mode);
        if mode != Mode::Crop {
            self.crop.set(None);
        }
        self.marks.queue_draw();
    }

    pub fn set_color(&self, color: [u8; 4]) {
        self.color.set(color);
    }

    /// Takes back the last stroke, else the last turn or crop.
    pub fn undo(&self) {
        if self.strokes.borrow_mut().pop().is_some() {
            self.marks.queue_draw();
            self.tell_history();
            return;
        }
        let previous = self.history.borrow_mut().pop();
        if let Some((image, strokes)) = previous {
            self.show(image, strokes);
        }
    }

    /// Paints the strokes in, then turns or crops the photo, off the main thread. The state
    /// before is kept for Undo.
    pub fn transform(self: &Rc<Self>, change: Change) {
        let (Some((image, strokes)), crop) = (self.take(), self.crop.get()) else { return };
        self.history.borrow_mut().push((image.clone(), strokes.clone()));
        let editor = self.clone();
        glib::spawn_future_local(async move {
            let changed = on_runtime(async move { change(&prepare::draw(&image, &strokes), crop) }).await;
            editor.show(changed, Vec::new());
        });
    }

    fn fit(&self) -> Option<Fit> {
        let image = self.image.borrow();
        let image = image.as_ref()?;
        Some(fit((f64::from(self.marks.width()), f64::from(self.marks.height())), (image.width(), image.height())))
    }

    /// A point of the editor as shares of the photo's width and height.
    fn share_of(&self, x: f64, y: f64) -> Option<(f32, f32)> {
        let fit = self.fit()?;
        let share = (((x - fit.x) / (fit.width * fit.scale)) as f32, ((y - fit.y) / (fit.height * fit.scale)) as f32);
        Some((share.0.clamp(0.0, 1.0), share.1.clamp(0.0, 1.0)))
    }

    fn follow_pointer(self: &Rc<Self>) {
        let drag = gtk::GestureDrag::new();
        let weak = Rc::downgrade(self);
        drag.connect_drag_begin(move |_, x, y| {
            let Some(editor) = weak.upgrade() else { return };
            let Some(point) = editor.share_of(x, y) else { return };
            match editor.mode.get() {
                Mode::Draw => {
                    editor.strokes.borrow_mut().push(Stroke { color: editor.color.get(), width: STROKE_WIDTH, points: vec![point] });
                    editor.tell_history();
                }
                Mode::Crop => editor.crop.set(Some((point.0, point.1, 0.0, 0.0))),
                Mode::View => {}
            }
            editor.marks.queue_draw();
        });
        let weak = Rc::downgrade(self);
        drag.connect_drag_update(move |gesture, offset_x, offset_y| {
            let (Some(editor), Some((x, y))) = (weak.upgrade(), gesture.start_point()) else { return };
            let Some(point) = editor.share_of(x + offset_x, y + offset_y) else { return };
            match editor.mode.get() {
                Mode::Draw => {
                    if let Some(stroke) = editor.strokes.borrow_mut().last_mut() {
                        stroke.points.push(point);
                    }
                }
                Mode::Crop => {
                    let Some(start) = editor.share_of(x, y) else { return };
                    let (left, top) = (start.0.min(point.0), start.1.min(point.1));
                    editor.crop.set(Some((left, top, (start.0 - point.0).abs(), (start.1 - point.1).abs())));
                }
                Mode::View => {}
            }
            editor.marks.queue_draw();
        });
        self.marks.add_controller(drag);
    }

    fn draw_marks(self: &Rc<Self>) {
        let weak = Rc::downgrade(self);
        self.marks.set_draw_func(move |_, cairo, width, height| {
            let Some(editor) = weak.upgrade() else { return };
            let Some(fit) = editor.fit() else { return };
            let (w, h) = (fit.width * fit.scale, fit.height * fit.scale);
            cairo.set_line_cap(gtk::cairo::LineCap::Round);
            cairo.set_line_join(gtk::cairo::LineJoin::Round);
            for stroke in editor.strokes.borrow().iter() {
                let [r, g, b, a] = stroke.color.map(|channel| f64::from(channel) / 255.0);
                cairo.set_source_rgba(r, g, b, a);
                cairo.set_line_width(f64::from(stroke.width) * w.min(h));
                for (index, (x, y)) in stroke.points.iter().enumerate() {
                    let (px, py) = (fit.x + f64::from(*x) * w, fit.y + f64::from(*y) * h);
                    if index == 0 { cairo.move_to(px, py) } else { cairo.line_to(px, py) }
                }
                if stroke.points.len() == 1 {
                    cairo.rel_line_to(0.0, 0.0);
                }
                let _ = cairo.stroke();
            }
            if let Some((x, y, cw, ch)) = editor.crop.get() {
                let (cx, cy, cw, ch) = (fit.x + f64::from(x) * w, fit.y + f64::from(y) * h, f64::from(cw) * w, f64::from(ch) * h);
                cairo.set_source_rgba(0.0, 0.0, 0.0, 0.5);
                cairo.set_fill_rule(gtk::cairo::FillRule::EvenOdd);
                cairo.rectangle(0.0, 0.0, f64::from(width), f64::from(height));
                cairo.rectangle(cx, cy, cw, ch);
                let _ = cairo.fill();
                cairo.set_source_rgba(1.0, 1.0, 1.0, 1.0);
                cairo.set_line_width(2.0);
                cairo.rectangle(cx, cy, cw, ch);
                let _ = cairo.stroke();
            }
        });
    }
}

/// Turns a photo a quarter, its crop frame aside.
pub fn turned(image: &DynamicImage, _: Option<Frame>) -> DynamicImage {
    prepare::rotate(image)
}

/// Keeps the inside of the crop frame, or the whole photo without one.
pub fn cropped(image: &DynamicImage, frame: Option<Frame>) -> DynamicImage {
    match frame.filter(|frame| frame.2 > 0.02 && frame.3 > 0.02) {
        Some(frame) => prepare::crop(image, frame),
        None => image.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::fit;

    #[test]
    fn a_wide_photo_fits_by_its_width_and_centres_vertically() {
        let placed = fit((400.0, 400.0), (800, 400));
        assert_eq!((placed.scale, placed.x, placed.y), (0.5, 0.0, 100.0));
    }
}
