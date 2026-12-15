//! The inside of a bubble: the text, and the time with the ticks at its bottom end. The
//! metadata shares the last line of text when the rendered line leaves room for it, and takes a
//! line of its own otherwise, so it never covers the text and never changes the bubble's width.
//!
//! The text is measured here from copies of the label's layout instead of by the label: a
//! wrapping label works out its minimum width by breaking after every character, and Pango
//! shapes what is left of a paragraph again for each line, so a long message took seconds.

use gtk::glib;
use gtk::pango;
use gtk::prelude::*;
use gtk::subclass::prelude::*;

mod imp {
    use std::cell::{OnceCell, RefCell};

    use super::*;

    #[derive(Default)]
    pub struct BubbleBody {
        pub text: OnceCell<gtk::Label>,
        pub meta: OnceCell<gtk::Widget>,
        /// The text's layouts measured last, so a resize lays the text out once more, not at
        /// every measure.
        pub sizes: RefCell<Sizes>,
    }

    /// Measures of the text, valid while its words and its font stay the same.
    #[derive(Default)]
    pub struct Sizes {
        /// The serial of the label's Pango context, which changes with the font.
        font: u32,
        natural: Option<Wrapped>,
        /// The last few widths, newest last: a resize measures at more than one.
        at: Vec<(i32, Wrapped)>,
    }

    /// How many widths a bubble keeps its text's layout for.
    const WIDTHS_KEPT: usize = 4;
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
                let narrowest = natural.min(chars_width(self.text.get().expect("text set"), LINE_MIN_CHARS));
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
            let (text, meta) = (self.text.get().expect("text set"), self.meta.get().expect("meta set"));
            let text_height = self.wrapped_at(width).height;
            let (meta_width, meta_height) =
                (meta.measure(gtk::Orientation::Horizontal, -1).1, meta.measure(gtk::Orientation::Vertical, -1).1);
            text.size_allocate(&gtk::Allocation::new(0, 0, width, text_height), -1);
            let meta_box = gtk::Allocation::new(width - meta_width, height - meta_height, meta_width, meta_height);
            meta.size_allocate(&meta_box, -1);
        }
    }

    impl BubbleBody {
        /// The width the bubble asks for: one line of text keeps the metadata beside it, longer
        /// text wraps at the label's own width.
        fn natural_width(&self) -> i32 {
            let text = self.text.get().expect("text set");
            let wrapped = self.with_sizes(|sizes| *sizes.natural.get_or_insert_with(|| Wrapped::at(text, line_max_width(text))));
            let meta_nat = self.meta.get().expect("meta set").measure(gtk::Orientation::Horizontal, -1).1;
            let natural = if wrapped.lines == 1 { wrapped.last + meta_nat } else { wrapped.width };
            natural.max(wrapped.width).max(meta_nat)
        }

        fn wrapped_at(&self, width: i32) -> Wrapped {
            let text = self.text.get().expect("text set");
            self.with_sizes(|sizes| {
                if let Some((_, wrapped)) = sizes.at.iter().find(|(at, _)| *at == width) {
                    return *wrapped;
                }
                let wrapped = Wrapped::at(text, width);
                if sizes.at.len() == WIDTHS_KEPT {
                    sizes.at.remove(0);
                }
                sizes.at.push((width, wrapped));
                wrapped
            })
        }

        fn with_sizes<T>(&self, measure: impl FnOnce(&mut Sizes) -> T) -> T {
            let font = self.text.get().expect("text set").pango_context().serial();
            let mut sizes = self.sizes.borrow_mut();
            if sizes.font != font {
                *sizes = Sizes { font, ..Sizes::default() };
            }
            measure(&mut sizes)
        }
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

    /// The text laid out at a width.
    #[derive(Clone, Copy)]
    struct Wrapped {
        width: i32,
        height: i32,
        lines: i32,
        /// The width of the last line, where the metadata may sit.
        last: i32,
    }

    impl Wrapped {
        fn at(text: &gtk::Label, width: i32) -> Self {
            // A copy of the label's own layout, with its styles: bold and code text run wider.
            let layout = text.layout().copy();
            layout.set_wrap(text.wrap_mode());
            layout.set_width(width * pango::SCALE);
            let (layout_width, layout_height) = layout.size();
            let lines = layout.line_count();
            let last = layout.line_readonly(lines - 1).map_or(0, |line| line.pixel_extents().1.width());
            Self { width: pixels_ceil(layout_width), height: pixels_ceil(layout_height), lines, last }
        }
    }

    fn pixels_ceil(units: i32) -> i32 {
        (units + pango::SCALE - 1) / pango::SCALE
    }
}

glib::wrapper! {
    pub struct BubbleBody(ObjectSubclass<imp::BubbleBody>) @extends gtk::Widget, @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl BubbleBody {
    pub fn new(text: &gtk::Label, meta: &impl IsA<gtk::Widget>) -> Self {
        let body: Self = glib::Object::new();
        text.set_parent(&body);
        meta.set_parent(&body);
        body.imp().text.set(text.clone()).expect("text set once");
        body.imp().meta.set(meta.clone().upcast()).expect("meta set once");
        // New words, as when Read more opens the whole text, are measured again.
        let weak = body.downgrade();
        text.connect_label_notify(move |_| {
            if let Some(body) = weak.upgrade() {
                body.imp().sizes.take();
            }
        });
        body
    }
}
