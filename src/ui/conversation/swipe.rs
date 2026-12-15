//! Replying by dragging a bubble to the right. The bubble follows the finger or the pointer up
//! to the threshold, then with resistance, and springs back to its place as the finger lifts or
//! the gesture is cancelled, as WhatsApp does; past the threshold on release it answers the
//! message. With a mouse, a drag that starts on the text selects it.

use std::cell::{Cell, OnceCell, RefCell};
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
/// The spring that brings the bubble back: settled in about 250 ms, with a hint of overshoot.
const SPRING_DAMPING: f64 = 0.8;
const SPRING_MASS: f64 = 1.0;
const SPRING_STIFFNESS: f64 = 400.0;

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct SwipeShift {
        pub child: OnceCell<gtk::Widget>,
        pub offset: Cell<f64>,
        /// The spring bringing the bubble back, which a new drag stops.
        pub settling: RefCell<Option<adw::SpringAnimation>>,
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

    /// Springs the bubble back to its place.
    fn settle(&self) {
        let from = self.imp().offset.get();
        if from == 0.0 {
            return;
        }
        let moving = self.downgrade();
        let target = adw::CallbackAnimationTarget::new(move |value| {
            if let Some(moving) = moving.upgrade() {
                moving.set_offset(value);
            }
        });
        let spring = adw::SpringParams::new(SPRING_DAMPING, SPRING_MASS, SPRING_STIFFNESS);
        let animation = adw::SpringAnimation::new(self, from, 0.0, spring, target);
        adw::prelude::AnimationExt::play(&animation);
        self.imp().settling.replace(Some(animation));
    }

    /// Stops a spring still running, so a new drag moves the bubble from where it is.
    fn hold(&self) {
        if let Some(animation) = self.imp().settling.take() {
            adw::prelude::AnimationExt::pause(&animation);
        }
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
        area.hold();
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
        // Back first, so the bubble is on its way home before the reply opens.
        settling.settle();
        if x > SWIPE_TO_REPLY && y.abs() < x / 2.0 {
            sink.emit(RowEvent::Reply(shown.clone()));
        }
    });
    let settling = shift.clone();
    drag.connect_cancel(move |_, _| settling.settle());
    // A row the list takes away or hides mid drag comes back in place.
    shift.connect_unmap(|shift| {
        shift.hold();
        shift.set_offset(0.0);
    });
    shift.add_controller(drag);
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
