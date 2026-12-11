//! The inside of a bubble: the text, and the time with the ticks at its bottom end. The
//! metadata shares the last line of text when the rendered line leaves room for it, and takes a
//! line of its own otherwise, so it never covers the text and never changes the bubble's width.

use gtk::glib;
use gtk::pango;
use gtk::prelude::*;
use gtk::subclass::prelude::*;

mod imp {
    use std::cell::OnceCell;

    use super::*;

    #[derive(Default)]
    pub struct BubbleBody {
        pub text: OnceCell<gtk::Label>,
        pub meta: OnceCell<gtk::Widget>,
    }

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
            let (text, meta) = (self.text.get().expect("text set"), self.meta.get().expect("meta set"));
            let (meta_min, meta_nat, _, _) = meta.measure(orientation, -1);
            let (text_min, text_nat) = (text.measure(gtk::Orientation::Horizontal, -1).0, natural_width(text, meta));
            if orientation == gtk::Orientation::Horizontal {
                return (text_min.max(meta_min), text_nat, -1, -1);
            }
            // A bubble is never laid out wider than its natural width, whatever its row offers.
            let width = if for_size < 0 { text_nat } else { for_size.min(text_nat) };
            let (line_min, line_nat, _, _) = text.measure(orientation, width);
            if meta_fits(text, meta, width) {
                (line_min.max(meta_min), line_nat.max(meta_nat), -1, -1)
            } else {
                (line_min + meta_min, line_nat + meta_nat, -1, -1)
            }
        }

        fn size_allocate(&self, width: i32, height: i32, _baseline: i32) {
            let (text, meta) = (self.text.get().expect("text set"), self.meta.get().expect("meta set"));
            let text_height = text.measure(gtk::Orientation::Vertical, width).1;
            let (meta_width, meta_height) =
                (meta.measure(gtk::Orientation::Horizontal, -1).1, meta.measure(gtk::Orientation::Vertical, -1).1);
            text.size_allocate(&gtk::Allocation::new(0, 0, width, text_height), -1);
            let meta_box = gtk::Allocation::new(width - meta_width, height - meta_height, meta_width, meta_height);
            meta.size_allocate(&meta_box, -1);
        }
    }

    /// The width the bubble asks for: one line of text keeps the metadata beside it, longer
    /// text wraps at the label's own width.
    fn natural_width(text: &gtk::Label, meta: &gtk::Widget) -> i32 {
        let text_nat = text.measure(gtk::Orientation::Horizontal, -1).1;
        let meta_nat = meta.measure(gtk::Orientation::Horizontal, -1).1;
        let (lines, last) = lines_at(text, text_nat);
        let natural = if lines == 1 { last + meta_nat } else { text_nat };
        natural.max(text_nat).max(meta_nat)
    }

    /// How many lines the text renders in when wrapped at `width`, and the width of the last.
    fn lines_at(text: &gtk::Label, width: i32) -> (i32, i32) {
        // The text without its markup: links change no metrics, and Pango has no `<a>` tag.
        let layout = text.create_pango_layout(Some(&text.text()));
        layout.set_wrap(text.wrap_mode());
        layout.set_width(width * pango::SCALE);
        let lines = layout.line_count();
        (lines, layout.line_readonly(lines - 1).map_or(0, |line| line.pixel_extents().1.width()))
    }

    fn meta_fits(text: &gtk::Label, meta: &gtk::Widget, width: i32) -> bool {
        lines_at(text, width).1 + meta.measure(gtk::Orientation::Horizontal, -1).1 <= width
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
        body
    }
}
