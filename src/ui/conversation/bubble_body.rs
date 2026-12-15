//! The inside of a bubble: the text, in one label or in the blocks of an opened long message
//! stacked with no gap, and the time with the ticks at its bottom end. The
//! metadata shares the last line of text when the rendered line leaves room for it, and takes a
//! line of its own otherwise, so it never covers the text and never changes the bubble's width.
//!
//! The text is measured here from copies of the label's layout instead of by the label: a
//! wrapping label works out its minimum width by breaking after every character, and Pango
//! shapes what is left of a paragraph again for each line, so a long message took seconds.

use std::cell::RefCell;
use std::rc::Rc;

use gtk::glib;
use gtk::pango;
use gtk::prelude::*;
use gtk::subclass::prelude::*;

mod imp {
    use std::cell::{OnceCell, RefCell};
    use std::rc::Rc;

    use super::*;

    #[derive(Default)]
    pub struct BubbleBody {
        pub text: OnceCell<Vec<gtk::Label>>,
        pub meta: OnceCell<gtk::Widget>,
        /// The text's layouts measured last, so a resize lays the text out once more, not at
        /// every measure. They outlive the widget: the list builds a row again as it scrolls.
        pub sizes: OnceCell<Rc<RefCell<Sizes>>>,
    }

    /// Measures of a message's text, valid while its words and its font stay the same.
    #[derive(Default)]
    pub struct Sizes {
        /// The label's font as Pango describes it, with the screen's resolution: a new text size
        /// measures again.
        font: String,
        natural: Option<Wrapped>,
        /// The last few widths, newest last: a resize measures at more than one.
        at: Vec<(i32, Wrapped)>,
    }

    /// How many widths a bubble keeps its text's layout for: a resize measures at the new width,
    /// the narrowest and a few in between, and going back and forth reuses them.
    const WIDTHS_KEPT: usize = 8;
    /// The fewest characters a line of a bubble holds, however narrow the window.
    const LINE_MIN_CHARS: i32 = 20;

    #[glib::object_subclass]
    impl ObjectSubclass for BubbleBody {
        const NAME: &'static str = "BuccanetBubbleBody";
        type Type = super::BubbleBody;
        type ParentType = gtk::Widget;
    }

    impl ObjectImpl for BubbleBody {
        fn dispose(&self) {
            while let Some(child) = self.obj().first_child() {
                child.unparent();
            }
        }
    }

    impl WidgetImpl for BubbleBody {
        fn request_mode(&self) -> gtk::SizeRequestMode {
            gtk::SizeRequestMode::HeightForWidth
        }

        fn measure(&self, orientation: gtk::Orientation, for_size: i32) -> (i32, i32, i32, i32) {
            let meta = self.meta.get().expect("meta set");
            let (meta_min, meta_nat, _, _) = meta.measure(orientation, -1);
            let natural = self.natural_width();
            if orientation == gtk::Orientation::Horizontal {
                // The text wraps between any two characters, so a bubble could go as narrow as
                // its metadata; it stops at a few words' width, where a long text still lays
                // out in a few lines' time.
                let narrowest = natural.min(chars_width(self.first_text(), LINE_MIN_CHARS));
                return (meta_min.max(narrowest), natural, -1, -1);
            }
            // A bubble is never laid out wider than its natural width, whatever its row offers.
            let width = if for_size < 0 { natural } else { for_size.min(natural) };
            let wrapped = self.wrapped_at(width);
            if wrapped.last + meta.measure(gtk::Orientation::Horizontal, -1).1 <= width {
                (wrapped.height.max(meta_min), wrapped.height.max(meta_nat), -1, -1)
            } else {
                (wrapped.height + meta_min, wrapped.height + meta_nat, -1, -1)
            }
        }

        fn size_allocate(&self, width: i32, height: i32, _baseline: i32) {
            let (texts, meta) = (self.text.get().expect("text set"), self.meta.get().expect("meta set"));
            let wrapped = self.wrapped_at(width);
            let (meta_width, meta_height) =
                (meta.measure(gtk::Orientation::Horizontal, -1).1, meta.measure(gtk::Orientation::Vertical, -1).1);
            let mut top = 0;
            for (text, block_height) in texts.iter().zip(wrapped.heights.iter()) {
                text.size_allocate(&gtk::Allocation::new(0, top, width, *block_height), -1);
                top += block_height;
            }
            let meta_box = gtk::Allocation::new(width - meta_width, height - meta_height, meta_width, meta_height);
            meta.size_allocate(&meta_box, -1);
        }
    }

    impl BubbleBody {
        /// The width the bubble asks for: one line of text keeps the metadata beside it, longer
        /// text wraps at the label's own width.
        fn natural_width(&self) -> i32 {
            let texts = self.text.get().expect("text set");
            let max = line_max_width(self.first_text());
            let wrapped = self.with_sizes(|sizes| sizes.natural.get_or_insert_with(|| Wrapped::at(texts, max)).clone());
            let meta_nat = self.meta.get().expect("meta set").measure(gtk::Orientation::Horizontal, -1).1;
            let natural = if wrapped.lines == 1 { wrapped.last + meta_nat } else { wrapped.width };
            natural.max(wrapped.width).max(meta_nat)
        }

        fn wrapped_at(&self, width: i32) -> Wrapped {
            let texts = self.text.get().expect("text set");
            self.with_sizes(|sizes| {
                if let Some((_, wrapped)) = sizes.at.iter().find(|(at, _)| *at == width) {
                    return wrapped.clone();
                }
                let wrapped = Wrapped::at(texts, width);
                if sizes.at.len() == WIDTHS_KEPT {
                    sizes.at.remove(0);
                }
                sizes.at.push((width, wrapped.clone()));
                wrapped
            })
        }

        /// The first label, whose font every block shares.
        fn first_text(&self) -> &gtk::Label {
            self.text.get().and_then(|texts| texts.first()).expect("text set")
        }

        fn with_sizes<T>(&self, measure: impl FnOnce(&mut Sizes) -> T) -> T {
            let font = font_key(self.first_text());
            let mut sizes = self.sizes.get().expect("sizes set").borrow_mut();
            if sizes.font != font {
                *sizes = Sizes { font, ..Sizes::default() };
            }
            measure(&mut sizes)
        }
    }

    fn font_key(text: &gtk::Label) -> String {
        let font = text.pango_context().font_description().map(|font| font.to_string()).unwrap_or_default();
        let dpi = gtk::Settings::default().map_or(0, |settings| settings.gtk_xft_dpi());
        format!("{font} at {dpi}")
    }

    /// The widest a line runs: the label's longest line in characters, at its font's width.
    fn line_max_width(text: &gtk::Label) -> i32 {
        chars_width(text, text.max_width_chars())
    }

    /// The width of `count` characters in the label's font, in pixels.
    fn chars_width(text: &gtk::Label, count: i32) -> i32 {
        let metrics = text.pango_context().metrics(None, None);
        pixels_ceil(metrics.approximate_char_width().max(metrics.approximate_digit_width()) * count)
    }

    /// The text laid out at a width, all its blocks together.
    #[derive(Clone)]
    struct Wrapped {
        width: i32,
        height: i32,
        lines: i32,
        /// The width of the last line, where the metadata may sit.
        last: i32,
        /// The height of each block, in order.
        heights: Vec<i32>,
    }

    impl Wrapped {
        fn at(texts: &[gtk::Label], width: i32) -> Self {
            let mut wrapped = Self { width: 0, height: 0, lines: 0, last: 0, heights: Vec::with_capacity(texts.len()) };
            for text in texts {
                // A copy of the label's own layout, with its styles: bold and code text run wider.
                let layout = text.layout().copy();
                layout.set_wrap(text.wrap_mode());
                layout.set_width(width * pango::SCALE);
                let (layout_width, layout_height) = layout.size();
                let lines = layout.line_count();
                wrapped.width = wrapped.width.max(pixels_ceil(layout_width));
                wrapped.heights.push(pixels_ceil(layout_height));
                wrapped.height += pixels_ceil(layout_height);
                wrapped.lines += lines;
                wrapped.last = layout.line_readonly(lines - 1).map_or(0, |line| line.pixel_extents().1.width());
            }
            wrapped
        }
    }

    fn pixels_ceil(units: i32) -> i32 {
        (units + pango::SCALE - 1) / pango::SCALE
    }
}

glib::wrapper! {
    pub struct BubbleBody(ObjectSubclass<imp::BubbleBody>) @extends gtk::Widget, @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

pub use imp::Sizes as TextSizes;

impl BubbleBody {
    /// `sizes` holds what was measured of the same text before, by another widget of its row.
    pub fn new(texts: Vec<gtk::Label>, meta: &impl IsA<gtk::Widget>, sizes: Rc<RefCell<TextSizes>>) -> Self {
        let body: Self = glib::Object::new();
        for text in &texts {
            text.set_parent(&body);
            // New words are measured again.
            let weak = body.downgrade();
            text.connect_label_notify(move |_| {
                if let Some(sizes) = weak.upgrade().and_then(|body| body.imp().sizes.get().cloned()) {
                    sizes.take();
                }
            });
        }
        meta.set_parent(&body);
        body.imp().text.set(texts).expect("text set once");
        body.imp().sizes.get_or_init(|| sizes);
        body.imp().meta.set(meta.clone().upcast()).expect("meta set once");
        body
    }
}
