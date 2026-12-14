//! How the chat view is laid out: the sidebar with its header, search field, filter chips,
//! rooms and footer; the content with the room's header, the search bar, the pinned bar, the
//! conversation and the composer.

use adw::prelude::*;
use gtk::gio;

use super::chat::Chat;
use super::keys;
use crate::i18n::tr;

pub struct Buttons {
    pub new_room: gtk::Button,
    pub join: gtk::Button,
    pub invite: gtk::Button,
    pub people: gtk::Button,
    /// Holds People in the header; a narrow window hides it, leaving the room's name room to
    /// show, as the details list the members too.
    pub wide_only: gtk::Box,
    pub contacts: gtk::Button,
    pub devices: gtk::Button,
    pub details: gtk::Button,
    /// Shown while the room's messages disappear.
    pub timer: gtk::Image,
    /// The room's name and status line, one target that opens its details.
    pub title: gtk::Button,
}

impl Buttons {
    pub fn new() -> Self {
        Self {
            new_room: icon_button("list-add-symbolic", &keys::with_keys(&tr("New group"), "<Control>n"), "new-room"),
            join: icon_button("insert-link-symbolic", &keys::with_keys(&tr("Join from a link"), "<Control>j"), "join"),
            invite: icon_button("contact-new-symbolic", &tr("Invite"), "invite"),
            people: icon_button("system-users-symbolic", &tr("People"), "people"),
            wide_only: gtk::Box::new(gtk::Orientation::Horizontal, 0),
            contacts: icon_button("avatar-default-symbolic", &tr("Contacts"), "contacts"),
            devices: icon_button("computer-symbolic", &keys::with_keys(&tr("Devices"), "<Control>d"), "devices"),
            details: icon_button("view-more-horizontal-symbolic", &tr("Room details"), "room-details"),
            timer: gtk::Image::builder().icon_name("buccanet-timer-symbolic").visible(false).build(),
            title: title_button(),
        }
    }
}

fn icon_button(icon: &str, said: &str, name: &str) -> gtk::Button {
    let button = gtk::Button::builder().icon_name(icon).tooltip_text(said).build();
    button.update_property(&[gtk::accessible::Property::Label(said)]);
    button.set_widget_name(name);
    button
}

/// The header's title: flat, so the name and status line read as text, and one target.
fn title_button() -> gtk::Button {
    let button = gtk::Button::builder().css_classes(["flat", "room-title"]).sensitive(false).build();
    button.set_tooltip_text(Some(&tr("Room details")));
    // The name and status line inside are what a screen reader reads; this says what it does.
    button.update_property(&[gtk::accessible::Property::Description(&tr("Opens the room's details"))]);
    button.set_widget_name("room-title");
    button
}

/// The sidebar's menu: what is not a room.
fn main_menu() -> gtk::MenuButton {
    let menu = gio::Menu::new();
    menu.append(Some(&tr("Starred messages")), Some("chat.starred"));
    // The menus show each entry's keys, set on the application in `keys`.
    menu.append(Some(&tr("Preferences")), Some("chat.preferences"));
    menu.append(Some(&tr("Keyboard shortcuts")), Some("chat.shortcuts"));
    let button = gtk::MenuButton::builder().icon_name("open-menu-symbolic").menu_model(&menu).tooltip_text(tr("Main menu")).build();
    button.set_widget_name("main-menu");
    button
}

impl Chat {
    pub(super) fn sidebar(&self) -> adw::ToolbarView {
        let header = adw::HeaderBar::builder().title_widget(&self.status).build();
        header.pack_start(&self.buttons.join);
        header.pack_end(&main_menu());
        header.pack_end(&self.buttons.new_room);
        let filters = gtk::Box::builder().orientation(gtk::Orientation::Vertical).css_classes(["sidebar-filters"]).build();
        filters.append(&self.search.entry);
        filters.append(&self.chips.widget);
        let column = gtk::Box::builder().orientation(gtk::Orientation::Vertical).css_classes(["sidebar-column"]).build();
        column.append(&self.invitations_list);
        column.append(&self.waiting.widget);
        column.append(&self.room_list.archived_entry);
        column.append(&self.room_list.archived_header);
        column.append(&self.room_list.widget);
        self.sidebar_stack.add_named(&gtk::ScrolledWindow::builder().vexpand(true).child(&column).build(), Some("rooms"));
        self.sidebar_stack.add_named(&self.search.results, Some("search"));
        let footer = gtk::Box::builder().halign(gtk::Align::Center).css_classes(["sidebar-footer"]).build();
        for button in [&self.buttons.contacts, &self.buttons.devices] {
            button.add_css_class("flat");
            button.add_css_class("hit-area");
        }
        footer.append(&self.buttons.contacts);
        footer.append(&self.buttons.devices);
        let sidebar = adw::ToolbarView::new();
        sidebar.add_top_bar(&header);
        sidebar.add_top_bar(&filters);
        sidebar.set_content(Some(&self.sidebar_stack));
        sidebar.add_bottom_bar(&footer);
        sidebar
    }

    pub(super) fn content_page(&self) -> adw::ToolbarView {
        self.buttons.title.set_child(Some(&self.title));
        let header = adw::HeaderBar::builder().title_widget(&self.buttons.title).build();
        header.pack_start(&self.buttons.timer);
        header.pack_end(&self.buttons.details);
        header.pack_end(&self.buttons.invite);
        self.buttons.wide_only.append(&self.buttons.people);
        header.pack_end(&self.buttons.wide_only);
        header.pack_end(&self.room_search.toggle);
        let empty =
            adw::StatusPage::builder().title(tr("No room open")).description(tr("Pick a room, or make one with the + button.")).build();
        self.content.add_named(&empty, Some("empty"));
        self.content.add_named(&self.conversation.widget, Some("conversation"));
        self.content.add_named(&self.locked_page, Some("locked"));
        self.header_stack.add_named(&header, Some("room"));
        self.header_stack.add_named(&self.selection_bar.widget, Some("selection"));
        let content = adw::ToolbarView::new();
        content.add_top_bar(&self.header_stack);
        content.add_top_bar(&self.room_search.bar);
        content.add_top_bar(&self.stranger.widget);
        content.add_top_bar(&self.pinned.widget);
        content.add_top_bar(&self.player.bar);
        content.set_content(Some(&self.content));
        content.add_bottom_bar(&self.composer.widget);
        content
    }
}

/// What a locked room shows until the passcode opens it.
pub fn locked_page() -> (adw::StatusPage, gtk::Button) {
    let unlock = gtk::Button::builder().label(tr("Unlock")).css_classes(["suggested-action", "pill"]).halign(gtk::Align::Center).build();
    unlock.set_widget_name("unlock");
    let page = adw::StatusPage::builder()
        .icon_name("system-lock-screen-symbolic")
        .title(tr("This room is locked"))
        .description(tr("Its messages show after your passcode."))
        .child(&unlock)
        .build();
    (page, unlock)
}
