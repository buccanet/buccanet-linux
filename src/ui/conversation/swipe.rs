//! Replying by dragging a bubble to the right. The bubble follows the finger or the pointer up
//! to the threshold, then with resistance, and slides back on release; past the threshold on
//! release it answers the message. With a mouse, a drag that starts on the text selects it.

use std::cell::{Cell, OnceCell};
use std::rc::Rc;

use buccanet_sdk::ChatMessage;
use gtk::glib;
use gtk::prelude::*;
use gtk::subclass::prelude::*;

use super::context::{RowContext, RowEvent};

/// How far a bubble drags to the right, in pixels, to reply to it.
pub const SWIPE_TO_REPLY: f64 = 64.0;
/// Past the threshold the bubble moves this share of the drag, and no further than the cap.
const RESISTANCE: f64 = 0.3;
const SHIFT_MAX: f64 = 96.0;
/// How long the bubble takes to slide back, in milliseconds.
const SETTLE_MS: u32 = 180;

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct SwipeShift {
        pub child: OnceCell<gtk::Widget>,
        pub offset: Cell<f64>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for SwipeShift {
        const NAME: &'static str = "BuccanetSwipeShift";
        type Type = super::SwipeShift;
        type ParentType = gtk::Widget;
    }

    impl ObjectImpl for SwipeShift {
        fn dispose(&self) {
            while let Some(child) = self.obj().first_child() {
                child.unparent();
            }
        }
    }

    impl WidgetImpl for SwipeShift {
        fn request_mode(&self) -> gtk::SizeRequestMode {
            self.child.get().map_or(gtk::SizeRequestMode::ConstantSize, |child| child.request_mode())
        }

        fn measure(&self, orientation: gtk::Orientation, for_size: i32) -> (i32, i32, i32, i32) {
            self.child.get().map_or((0, 0, -1, -1), |child| child.measure(orientation, for_size))
        }

        /// The child keeps its size and moves by the offset, so the row does not reflow.
        fn size_allocate(&self, width: i32, height: i32, baseline: i32) {
            let Some(child) = self.child.get() else { return };
            let moved = gtk::gsk::Transform::new().translate(&gtk::graphene::Point::new(self.offset.get() as f32, 0.0));
            child.allocate(width, height, baseline, Some(moved));
        }
    }
}

glib::wrapper! {
    pub struct SwipeShift(ObjectSubclass<imp::SwipeShift>) @extends gtk::Widget, @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl SwipeShift {
    pub fn new(child: &impl IsA<gtk::Widget>) -> Self {
        let shift: Self = glib::Object::new();
        child.set_parent(&shift);
        let _ = shift.imp().child.set(child.clone().upcast());
        shift
    }

    fn set_offset(&self, offset: f64) {
        self.imp().offset.set(offset);
        self.queue_allocate();
    }
}

/// How far the bubble shows for a drag of `x` pixels to the right.
pub fn shown_offset(x: f64) -> f64 {
    let x = x.max(0.0);
    let past = (x - SWIPE_TO_REPLY).max(0.0);
    (x.min(SWIPE_TO_REPLY) + past * RESISTANCE).min(SHIFT_MAX)
}

/// Lets `bubble` drag to reply, moving `shift` with it. The gesture sits on `shift`, which stays
/// in place, so the drag reads the pointer's own travel while the bubble moves.
pub fn follow(bubble: &gtk::Box, shift: &SwipeShift, message: &ChatMessage, context: &Rc<RowContext>) {
    // In the capture phase, so a finger on the text swipes before the text would select.
    let drag = gtk::GestureDrag::builder().propagation_phase(gtk::PropagationPhase::Capture).build();
    let (area, target) = (shift.clone(), bubble.clone());
    drag.connect_drag_begin(move |gesture, x, y| {
        let picked = area.pick(x, y, gtk::PickFlags::DEFAULT);
        let on_bubble = picked.as_ref().is_some_and(|widget| widget == target.upcast_ref::<gtk::Widget>() || widget.is_ancestor(&target));
        // With a mouse, text keeps its own drag, which selects it.
        let touch = gesture.device().is_some_and(|device| device.source() == gtk::gdk::InputSource::Touchscreen);
        let on_text = picked.and_downcast::<gtk::Label>().is_some_and(|label| label.is_selectable());
        if !on_bubble || (on_text && !touch) {
            gesture.set_state(gtk::EventSequenceState::Denied);
        }
    });
    let moving = shift.clone();
    drag.connect_drag_update(move |gesture, x, y| {
        if x > 8.0 && y.abs() < x / 2.0 {
            gesture.set_state(gtk::EventSequenceState::Claimed);
            moving.set_offset(shown_offset(x));
        }
    });
    let (settling, sink, shown) = (shift.clone(), context.clone(), message.clone());
    drag.connect_drag_end(move |_, x, y| {
        if x > SWIPE_TO_REPLY && y.abs() < x / 2.0 {
            sink.emit(RowEvent::Reply(shown.clone()));
        }
        settle(&settling);
    });
    shift.add_controller(drag);
}

/// Slides the bubble back to its place.
fn settle(shift: &SwipeShift) {
    let from = shift.imp().offset.get();
    if from == 0.0 {
        return;
    }
    let moving = shift.clone();
    let target = adw::CallbackAnimationTarget::new(move |value| moving.set_offset(value));
    let animation = adw::TimedAnimation::new(shift, from, 0.0, SETTLE_MS, target);
    adw::prelude::AnimationExt::play(&animation);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bubble_follows_then_resists_then_stops() {
        assert_eq!(shown_offset(-20.0), 0.0);
        assert_eq!(shown_offset(40.0), 40.0);
        assert!((shown_offset(SWIPE_TO_REPLY + 30.0) - (SWIPE_TO_REPLY + 9.0)).abs() < 1e-9);
        assert_eq!(shown_offset(1000.0), SHIFT_MAX);
    }
}
