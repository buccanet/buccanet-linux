//! A calm banner over a direct chat with someone who is not in the person's contacts: it says so
//! and offers Add and Block, Block offering Report. It signals a risk to weigh and claims nothing
//! about the person; it goes once they are added.

use std::cell::RefCell;
use std::rc::Rc;

use buccanet_sdk::{MemberInfo, RoomInfo};
use gtk::glib;
use gtk::prelude::*;

use super::chat::Chat;
use super::{contacts, plain_toast, room_info};
use crate::i18n::{tr, tr_f};
use crate::session::on_runtime;

pub struct StrangerBar {
    pub widget: gtk::Revealer,
    add: gtk::Button,
    block: gtk::Button,
    /// The room shown and its other person, while the banner shows.
    shown: RefCell<Option<(String, MemberInfo)>>,
}

impl StrangerBar {
    pub fn new() -> Rc<Self> {
        let line = gtk::Box::builder().css_classes(["stranger-bar"]).build();
        let icon = gtk::Image::builder().icon_name("dialog-information-symbolic").css_classes(["dim-label"]).build();
        let said = gtk::Label::builder().label(tr("Not in your contacts")).hexpand(true).xalign(0.0).build();
        let bar = Rc::new(Self {
            widget: gtk::Revealer::builder().child(&line).build(),
            add: gtk::Button::builder().label(tr("Add")).valign(gtk::Align::Center).css_classes(["flat"]).build(),
            block: gtk::Button::builder().label(tr("Block")).valign(gtk::Align::Center).css_classes(["flat", "error"]).build(),
            shown: RefCell::default(),
        });
        bar.widget.set_widget_name("stranger-bar");
        line.update_property(&[gtk::accessible::Property::Label(&tr("Not in your contacts"))]);
        for widget in [icon.upcast_ref::<gtk::Widget>(), said.upcast_ref(), bar.add.upcast_ref(), bar.block.upcast_ref()] {
            line.append(widget);
        }
        bar
    }

    pub fn connect(self: &Rc<Self>, chat: &Rc<Chat>) {
        let (bar, weak_chat) = (Rc::downgrade(self), Rc::downgrade(chat));
        self.add.connect_clicked(move |_| {
            if let (Some(bar), Some(chat)) = (bar.upgrade(), weak_chat.upgrade()) {
                bar.add_contact(&chat);
            }
        });
        let (bar, weak_chat) = (Rc::downgrade(self), Rc::downgrade(chat));
        self.block.connect_clicked(move |_| {
            let (Some(bar), Some(chat)) = (bar.upgrade(), weak_chat.upgrade()) else { return };
            let shown = bar.shown.borrow().clone();
            if let Some((room_id, member)) = shown {
                room_info::report::confirm_block(&chat, None, &room_id, &member);
            }
        });
    }

    /// Shows the banner over a direct chat the core marks as with a stranger.
    pub fn show(&self, room: Option<&RoomInfo>) {
        let other = room
            .filter(|room| room.stranger && room.peer.is_some())
            .and_then(|room| room.members.iter().find(|member| !member.own).map(|member| (room.room_id.clone(), member.clone())));
        self.widget.set_reveal_child(other.is_some());
        *self.shown.borrow_mut() = other;
    }

    fn add_contact(&self, chat: &Rc<Chat>) {
        let Some((_, member)) = self.shown.borrow().clone() else { return };
        let Some(person) = member.person_id.clone() else { return };
        self.add.set_sensitive(false);
        let (chat, client, add) = (chat.clone(), chat.client.clone(), self.add.clone());
        glib::spawn_future_local(async move {
            match on_runtime(async move { client.add_contact(&person).await }).await {
                Ok(list) => {
                    contacts::updated(&chat, list);
                    chat.toasts.add_toast(plain_toast(&tr_f("{name} is now a contact.", &[("name", &member.name)])));
                    chat.refresh_rooms().await;
                }
                Err(error) => chat.toasts.add_toast(plain_toast(&super::failure_text(&error))),
            }
            add.set_sensitive(true);
        });
    }
}
