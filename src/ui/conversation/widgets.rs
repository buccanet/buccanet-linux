//! The widgets of the conversation's list: the factory that fills each row, and the floating
//! button that goes back to the newest message.

use std::rc::Rc;

use gtk::prelude::*;

use super::bubble;
use super::context::RowContext;
use super::timeline::Row;
use crate::ui::list_model::value_of;

/// Each row's slot is emptied and filled on bind, so recycled rows hold nothing stale.
pub fn factory(context: &Rc<RowContext>) -> gtk::SignalListItemFactory {
    let factory = gtk::SignalListItemFactory::new();
    factory.connect_setup(|_, item| {
        let Some(item) = item.downcast_ref::<gtk::ListItem>() else { return };
        item.set_activatable(false);
        item.set_child(Some(&gtk::Box::new(gtk::Orientation::Vertical, 0)));
    });
    let context = context.clone();
    factory.connect_bind(move |_, item| {
        let Some(item) = item.downcast_ref::<gtk::ListItem>() else { return };
        let (Some(slot), Some(row)) = (item.child().and_downcast::<gtk::Box>(), item.item().and_then(|object| value_of::<Row>(&object)))
        else {
            return;
        };
        bubble::fill(&slot, &row, &context);
        // Messages take focus and read as one sentence; separators and notes read as they are.
        match &row {
            Row::Message(entry) => {
                item.set_focusable(true);
                item.set_accessible_label(&super::spoken::spoken(&entry.message, super::long_text::folded(&entry.message, &context)));
                slot.set_widget_name(&entry.message.id);
            }
            other => {
                item.set_focusable(false);
                item.set_accessible_label(&bubble::spoken_row(other, &context));
                slot.set_widget_name("");
            }
        }
    });
    factory
}

/// The floating button that goes back to the newest message, with the count of new ones.
pub fn jump_button() -> (gtk::Revealer, gtk::Button, gtk::Label) {
    let count = gtk::Label::builder().css_classes(["caption-heading", "numeric", "jump-count"]).visible(false).build();
    let content = gtk::Box::builder().halign(gtk::Align::Center).build();
    content.append(&gtk::Image::from_icon_name("buccanet-jump-symbolic"));
    content.append(&count);
    let button =
        gtk::Button::builder().child(&content).tooltip_text(crate::i18n::tr("Jump to the latest message")).css_classes(["osd"]).build();
    let revealer = gtk::Revealer::builder()
        .transition_type(gtk::RevealerTransitionType::Crossfade)
        .transition_duration(150)
        .halign(gtk::Align::End)
        .valign(gtk::Align::End)
        .css_classes(["jump-button"])
        .child(&button)
        .build();
    (revealer, button, count)
}
