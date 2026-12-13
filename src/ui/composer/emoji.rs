//! The composer's emoji button: a row of the emoji the person uses most lately, with the full
//! chooser behind All emoji. A pick goes in at the cursor; the field keeps its focus and text.

use std::rc::Rc;

use gtk::prelude::*;

use super::{Composer, emoji_use};
use crate::i18n::tr;

impl Composer {
    pub(super) fn wire_emoji(self: &Rc<Self>) {
        let weak = Rc::downgrade(self);
        self.emoji.connect_clicked(move |button| {
            if let Some(composer) = weak.upgrade() {
                composer.open_emoji(button);
            }
        });
    }

    fn open_emoji(&self, button: &gtk::Button) {
        let frequent = emoji_use::ranked(&emoji_use::load(), crate::ui::format::now_ms());
        self.field.grab_focus();
        if frequent.is_empty() {
            self.field.emit_insert_emoji();
            return;
        }
        let popover = gtk::Popover::builder().css_classes(["frequent-emoji"]).build();
        popover.set_widget_name("frequent-emoji");
        let column = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(6).build();
        column
            .append(&gtk::Label::builder().label(tr("Frequently used")).xalign(0.0).css_classes(["caption-heading", "dim-label"]).build());
        let grid =
            gtk::FlowBox::builder().max_children_per_line(8).min_children_per_line(8).selection_mode(gtk::SelectionMode::None).build();
        for emoji in frequent {
            let pick = gtk::Button::builder().label(&emoji).css_classes(["flat", "react-choice"]).build();
            let (field, shown) = (self.field.clone(), popover.clone());
            pick.connect_clicked(move |_| {
                shown.popdown();
                field.buffer().insert_at_cursor(&emoji);
                field.grab_focus();
            });
            grid.append(&pick);
        }
        column.append(&grid);
        let all = gtk::Button::builder().label(tr("All emoji…")).css_classes(["flat"]).build();
        let (field, shown) = (self.field.clone(), popover.clone());
        all.connect_clicked(move |_| {
            shown.popdown();
            field.grab_focus();
            field.emit_insert_emoji();
        });
        column.append(&all);
        popover.set_child(Some(&column));
        popover.set_parent(button);
        popover.connect_closed(|popover| {
            let popover = popover.clone();
            gtk::glib::idle_add_local_once(move || popover.unparent());
        });
        popover.popup();
    }
}
