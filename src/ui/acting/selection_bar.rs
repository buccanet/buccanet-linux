//! The header while messages are selected: how many, Copy, Forward, Star and Delete, each on
//! the selected messages that allow it, and Cancel. Escape ends the selection too.

use std::rc::Rc;

use adw::prelude::*;

use crate::i18n::ntr_f;
use crate::i18n::tr;
use crate::ui::chat::Chat;

/// What a button of the bar does to the selection.
type SelectionAction = fn(&Rc<Chat>);

pub struct SelectionBar {
    pub widget: adw::HeaderBar,
    title: adw::WindowTitle,
    actions: [gtk::Button; 4],
    cancel: gtk::Button,
}

fn button(icon: &str, said: &str, name: &str) -> gtk::Button {
    let button = gtk::Button::builder().icon_name(icon).tooltip_text(said).build();
    button.update_property(&[gtk::accessible::Property::Label(said)]);
    button.set_widget_name(name);
    button
}

impl SelectionBar {
    pub fn new() -> Self {
        let title = adw::WindowTitle::new("", "");
        let cancel = gtk::Button::builder().label(tr("Cancel")).build();
        cancel.set_widget_name("selection-cancel");
        let actions = [
            button("edit-copy-symbolic", &tr("Copy"), "selection-copy"),
            button("mail-forward-symbolic", &tr("Forward"), "selection-forward"),
            button("starred-symbolic", &tr("Star"), "selection-star"),
            button("user-trash-symbolic", &tr("Delete"), "selection-delete"),
        ];
        let widget = adw::HeaderBar::builder().title_widget(&title).show_end_title_buttons(false).css_classes(["selection-mode"]).build();
        widget.pack_start(&cancel);
        for action in actions.iter().rev() {
            widget.pack_end(action);
        }
        Self { widget, title, actions, cancel }
    }

    pub fn connect(&self, chat: &Rc<Chat>) {
        let weak = Rc::downgrade(chat);
        self.cancel.connect_clicked(move |_| {
            if let Some(chat) = weak.upgrade() {
                finish(&chat);
            }
        });
        let [copy, forward, star, delete] = &self.actions;
        let handlers: [(&gtk::Button, SelectionAction); 4] =
            [(copy, copy_selected), (forward, forward_selected), (star, star_selected), (delete, delete_selected)];
        for (button, act) in handlers {
            let weak = Rc::downgrade(chat);
            button.connect_clicked(move |_| {
                if let Some(chat) = weak.upgrade() {
                    act(&chat);
                }
            });
        }
    }

    fn show_count(&self, count: usize) {
        self.title.set_title(&ntr_f("{count} selected", "{count} selected", count as u32, &[]));
        for action in &self.actions {
            action.set_sensitive(count > 0);
        }
    }
}

/// Shows the selection header while selecting, the room's header otherwise.
pub fn changed(chat: &Rc<Chat>) {
    let selecting = chat.conversation.selecting();
    chat.selection_bar.show_count(chat.conversation.selected().len());
    chat.header_stack.set_visible_child_name(if selecting { "selection" } else { "room" });
}

pub fn finish(chat: &Rc<Chat>) {
    chat.conversation.end_selection();
    changed(chat);
}

fn copy_selected(chat: &Rc<Chat>) {
    super::copy(chat, &chat.conversation.selected());
    finish(chat);
}

fn forward_selected(chat: &Rc<Chat>) {
    super::forward::open(chat, chat.conversation.selected());
}

fn star_selected(chat: &Rc<Chat>) {
    let selected = chat.conversation.selected();
    // Star them all, unless every one is starred already.
    let starred = !selected.iter().all(|message| message.starred);
    super::star(chat, selected, starred);
    finish(chat);
}

fn delete_selected(chat: &Rc<Chat>) {
    super::delete::ask(chat, chat.conversation.selected());
}
