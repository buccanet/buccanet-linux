//! The composer's own widgets: the placeholder over the field, the send button and the emoji
//! button.

use gtk::prelude::*;

use crate::i18n::tr;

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
        .css_classes(["suggested-action", "circular"])
        .build();
    send.set_widget_name("send");
    send
}

pub(super) fn emoji_button() -> gtk::Button {
    let button = gtk::Button::builder()
        .icon_name("face-smile-symbolic")
        .tooltip_text(tr("Emoji"))
        .valign(gtk::Align::End)
        .css_classes(["flat", "circular"])
        .build();
    button.update_property(&[gtk::accessible::Property::Label(&tr("Emoji"))]);
    button.set_widget_name("emoji");
    button
}
