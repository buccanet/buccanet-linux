//! A shared contact inside its bubble: the person's name with Add when it is not a contact of
//! this person yet, and Message.

use std::rc::Rc;

use adw::prelude::*;
use buccanet_sdk::{ChatMessage, SharedContact};

use super::context::{RowContext, RowEvent};
use crate::i18n::tr;

const CARD_WIDTH: i32 = 260;

pub fn contact_card(message: &ChatMessage, shared: &SharedContact, context: &Rc<RowContext>) -> gtk::Box {
    let card = gtk::Box::builder().orientation(gtk::Orientation::Vertical).width_request(CARD_WIDTH).css_classes(["gathering"]).build();
    let who = gtk::Box::builder().css_classes(["contact-card"]).build();
    who.append(&adw::Avatar::builder().size(40).text(&shared.name).show_initials(true).build());
    let lines = gtk::Box::builder().orientation(gtk::Orientation::Vertical).valign(gtk::Align::Center).build();
    lines.append(&gtk::Label::builder().label(&shared.name).xalign(0.0).css_classes(["heading"]).build());
    lines.append(&gtk::Label::builder().label(tr("Contact")).xalign(0.0).css_classes(["caption", "dim-label"]).build());
    who.append(&lines);
    card.append(&who);
    let actions = gtk::Box::builder().homogeneous(true).css_classes(["gathering-footer", "linked"]).build();
    if !message.own && !context.contacts.borrow().contains(&shared.person_id) {
        let add = gtk::Button::builder().label(tr("Add")).build();
        add.set_widget_name("shared-contact-add");
        let (sink, shown) = (context.clone(), message.clone());
        add.connect_clicked(move |button| sink.emit(RowEvent::AddSharedContact { message: shown.clone(), button: button.clone() }));
        actions.append(&add);
    }
    let write = gtk::Button::builder().label(tr("Message")).build();
    let (sink, person) = (context.clone(), shared.person_id.clone());
    write.connect_clicked(move |_| sink.emit(RowEvent::MessagePerson(person.clone())));
    actions.append(&write);
    card.append(&actions);
    card
}
