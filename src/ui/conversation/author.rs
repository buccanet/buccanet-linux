//! Who wrote a message in a group: the author's photo beside the first bubble of their run and
//! their name above it, both opening the member's profile, as WhatsApp does. The bubbles that
//! follow keep the photo's lane, so a run lines up.

use std::rc::Rc;

use buccanet_sdk::ChatMessage;
use gtk::glib;
use gtk::prelude::*;

use super::bubble_parts::author_color;
use super::context::{RowContext, RowEvent};
use crate::i18n::tr_f;
use crate::session::on_runtime;

/// The photo's size beside a bubble, in pixels.
const PHOTO_SIZE: i32 = 32;

/// The author's photo, a button to their profile.
pub fn photo(message: &ChatMessage, context: &Rc<RowContext>) -> gtk::Button {
    let avatar = adw::Avatar::builder().size(PHOTO_SIZE).text(&message.author_name).show_initials(true).build();
    show_photo(message, context, &avatar);
    let button = opening_profile(message, context, &avatar);
    button.add_css_class("circular");
    button.add_css_class("author-photo");
    button.set_valign(gtk::Align::Start);
    button
}

/// The room a run's later bubbles keep where the photo stands beside the first.
pub fn lane() -> gtk::Box {
    gtk::Box::builder().width_request(PHOTO_SIZE).css_classes(["author-lane"]).build()
}

/// The author's name above the first bubble of their run, in their own color, a button to their
/// profile.
pub fn name(message: &ChatMessage, context: &Rc<RowContext>) -> gtk::Button {
    let label = gtk::Label::builder().label(&message.author_name).xalign(0.0).css_classes(["caption-heading", "author"]).build();
    label.add_css_class(&format!("author-{}", author_color(&message.sender_device_id)));
    let button = opening_profile(message, context, &label);
    button.set_halign(gtk::Align::Start);
    button.add_css_class("author-name");
    button
}

fn opening_profile(message: &ChatMessage, context: &Rc<RowContext>, child: &impl IsA<gtk::Widget>) -> gtk::Button {
    let button = gtk::Button::builder().child(child).css_classes(["flat"]).build();
    let said = tr_f("Profile of {name}", &[("name", &message.author_name)]);
    button.set_tooltip_text(Some(&said));
    button.update_property(&[gtk::accessible::Property::Label(&said)]);
    let (context, device_id) = (context.clone(), message.sender_device_id.clone());
    button.connect_clicked(move |_| context.emit(RowEvent::Member(device_id.clone())));
    button
}

/// Puts the member's photo in `avatar`, read once per photo and kept for the other rows.
fn show_photo(message: &ChatMessage, context: &Rc<RowContext>, avatar: &adw::Avatar) {
    let photo =
        context.members.borrow().iter().find(|member| member.device_id == message.sender_device_id).and_then(|member| member.photo.clone());
    let Some(photo) = photo else { return };
    if let Some(texture) = context.photos.borrow().get(&photo) {
        avatar.set_custom_image(Some(texture));
        return;
    }
    let (context, avatar, client) = (context.clone(), avatar.clone(), context.client.clone());
    glib::spawn_future_local(async move {
        let id = photo.clone();
        let Some(bytes) = on_runtime(async move { client.photo(&id).await }).await else { return };
        let Ok(texture) = gtk::gdk::Texture::from_bytes(&glib::Bytes::from_owned(bytes)) else { return };
        avatar.set_custom_image(Some(&texture));
        context.photos.borrow_mut().insert(photo, texture);
    });
}
