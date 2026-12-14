//! The actions of one message, in a popover on the bubble: a bar of quick emoji with a full
//! picker behind "more", then Reply, Copy, Forward, Star, Pin, Edit, Info, Select and Delete, each
//! offered only when `message_actions` allows it. While it is open the other messages dim;
//! Escape or a click outside closes it.

use std::rc::Rc;

use buccanet_sdk::{ChatMessage, MessageActions};
use gtk::prelude::*;
use gtk::{gio, glib};

use super::Act;
use crate::i18n::tr;
use crate::ui::chat::Chat;

/// The emoji of the react bar, the first also sent by a double tap.
pub const QUICK_EMOJI: [&str; 6] = ["👍", "❤️", "😂", "😮", "😢", "🙏"];

/// Readies the classes the menu is made of while the app starts, so the first menu opens within
/// the local feedback budget instead of paying for them then.
pub fn prepare() {
    gtk::PopoverMenu::ensure_type();
    gtk::EmojiChooser::ensure_type();
}

/// Opens the menu of `message` on `anchor`, its bubble.
pub fn open(chat: &Rc<Chat>, anchor: &gtk::Widget, message: &ChatMessage, allowed: MessageActions) {
    let menu = gio::Menu::new();
    if allowed.react {
        let bar = gio::MenuItem::new(None, None);
        bar.set_attribute_value("custom", Some(&"reactions".to_variant()));
        menu.append_item(&bar);
    }
    let actions = gio::SimpleActionGroup::new();
    let section = gio::Menu::new();
    for (act, label) in entries(message, allowed) {
        let name = act.name();
        section.append(Some(&label), Some(&format!("message.{name}")));
        let action = gio::SimpleAction::new(name, None);
        let (chat, message) = (chat.clone(), message.clone());
        action.connect_activate(move |_, _| super::perform(&chat, act, &message));
        actions.add_action(&action);
    }
    menu.append_section(None, &section);
    let popover = gtk::PopoverMenu::from_model(Some(&menu));
    popover.insert_action_group("message", Some(&actions));
    popover.set_widget_name("message-menu");
    if allowed.react {
        popover.add_child(&react_bar(chat, &popover, anchor, message), "reactions");
    }
    show(chat, &popover, anchor);
}

/// The actions in the order every platform shows them.
fn entries(message: &ChatMessage, allowed: MessageActions) -> Vec<(Act, String)> {
    let own_sent = message.own && message.seq > 0;
    let candidates = [
        (allowed.reply, Act::Reply, tr("Reply")),
        (allowed.reply_privately, Act::ReplyPrivately, tr("Reply privately")),
        (allowed.copy, Act::Copy, tr("Copy")),
        (allowed.forward, Act::Forward, tr("Forward")),
        (allowed.forward_needs_download, Act::ForwardNotHeld, tr("Forward")),
        (message.seq > 0 && !message.deleted, Act::Star, if message.starred { tr("Unstar") } else { tr("Star") }),
        (allowed.pin, Act::Pin, if message.pinned { tr("Unpin") } else { tr("Pin") }),
        (allowed.edit, Act::Edit, tr("Edit")),
        (own_sent && !message.deleted, Act::Info, tr("Info")),
        (message.seq > 0, Act::Select, tr("Select")),
        (message.seq > 0, Act::Delete, tr("Delete")),
    ];
    candidates.into_iter().filter(|(shown, _, _)| *shown).map(|(_, act, label)| (act, label)).collect()
}

/// Six quick emoji and the full picker; the person's current emoji is marked, and a tap on it
/// takes it back.
fn react_bar(chat: &Rc<Chat>, popover: &gtk::PopoverMenu, anchor: &gtk::Widget, message: &ChatMessage) -> gtk::Box {
    let bar = gtk::Box::builder().css_classes(["react-bar"]).build();
    let mine = message.reactions.iter().find(|reaction| reaction.mine).map(|reaction| reaction.emoji.clone());
    for emoji in QUICK_EMOJI {
        let button = gtk::Button::builder().label(emoji).css_classes(["flat", "circular", "react-choice"]).build();
        if mine.as_deref() == Some(emoji) {
            button.add_css_class("mine");
        }
        let (chat, popover, message) = (chat.clone(), popover.clone(), message.clone());
        button.connect_clicked(move |_| {
            popover.popdown();
            super::react(&chat, &message, emoji);
        });
        bar.append(&button);
    }
    let more =
        gtk::Button::builder().icon_name("list-add-symbolic").tooltip_text(tr("More reactions")).css_classes(["flat", "circular"]).build();
    let (chat, popover, anchor, message) = (chat.clone(), popover.clone(), anchor.clone(), message.clone());
    more.connect_clicked(move |_| {
        popover.popdown();
        picker(&chat, &anchor, &message);
    });
    bar.append(&more);
    bar
}

/// The full emoji picker, with search and categories.
fn picker(chat: &Rc<Chat>, anchor: &gtk::Widget, message: &ChatMessage) {
    let chooser = gtk::EmojiChooser::new();
    let (picked_chat, message) = (chat.clone(), message.clone());
    chooser.connect_emoji_picked(move |_, emoji| super::react(&picked_chat, &message, emoji));
    show(chat, &chooser, anchor);
}

/// Shows a popover on the bubble with the rest of the conversation dimmed, and cleans up when
/// it closes.
fn show(chat: &Rc<Chat>, popover: &impl IsA<gtk::Popover>, anchor: &gtk::Widget) {
    let popover = popover.upcast_ref::<gtk::Popover>();
    popover.set_parent(anchor);
    anchor.add_css_class("focused");
    chat.conversation.widget.add_css_class("acting");
    let (anchor, conversation) = (anchor.clone(), chat.conversation.widget.clone());
    popover.connect_closed(move |popover| {
        anchor.remove_css_class("focused");
        conversation.remove_css_class("acting");
        let popover = popover.clone();
        // Unparented once the activated action has run.
        glib::idle_add_local_once(move || popover.unparent());
    });
    popover.popup();
}
