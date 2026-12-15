//! The composer's own widgets: the field, the placeholder over it, the send button and the
//! emoji button.

use gtk::glib;
use gtk::prelude::*;

use crate::i18n::tr;

/// The field a message is written and edited in. It wraps inside a long word when it must, and
/// with no hyphen at the break, as bubbles show the text: every text put in takes a tag that
/// turns Pango's hyphens off.
pub(super) fn message_field() -> gtk::TextView {
    let field = gtk::TextView::builder().wrap_mode(gtk::WrapMode::WordChar).accepts_tab(false).build();
    let buffer = field.buffer();
    let no_hyphens = gtk::TextTag::builder().insert_hyphens(false).build();
    buffer.tag_table().add(&no_hyphens);
    buffer.connect_closure(
        "insert-text",
        true,
        glib::closure_local!(move |buffer: gtk::TextBuffer, end: gtk::TextIter, text: &str, _length: i32| {
            let mut start = end;
            start.backward_chars(text.chars().count() as i32);
            buffer.apply_tag(&no_hyphens, &start, &end);
        }),
    );
    field
}

pub(super) fn placeholder_label() -> gtk::Label {
    gtk::Label::builder()
        .halign(gtk::Align::Start)
        .valign(gtk::Align::Start)
        .can_target(false)
        .ellipsize(gtk::pango::EllipsizeMode::End)
        .css_classes(["dim-label", "composer-placeholder"])
        .build()
}

pub(super) fn send_button() -> gtk::Button {
    let send = gtk::Button::builder()
        .icon_name("buccanet-send-symbolic")
        .tooltip_text(tr("Send"))
        .valign(gtk::Align::End)
        .sensitive(false)
        .css_classes(["hit-area-filled"])
        .build();
    send.set_widget_name("send");
    send
}

pub(super) fn emoji_button() -> gtk::Button {
    let button = gtk::Button::builder()
        .icon_name("face-smile-symbolic")
        .tooltip_text(tr("Emoji"))
        .valign(gtk::Align::End)
        .css_classes(["flat", "circular", "hit-area"])
        .build();
    button.update_property(&[gtk::accessible::Property::Label(&tr("Emoji"))]);
    button.set_widget_name("emoji");
    button
}
