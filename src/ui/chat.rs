//! The chat view: invitations and rooms on the left, the open conversation and its composer on
//! the right, Contacts and Devices under the rooms. It draws the device's saved state at once
//! and follows the relay in the background.

use std::cell::RefCell;
use std::rc::Rc;

use adw::prelude::*;
use buccanet_sdk::{ChatMessage, Client, ClientEvent, Contact, DeviceInfo, PendingJoin, RoomInfo};
use gtk::{gio, glib};

use super::acting::pins::PinnedBar;
use super::acting::selection_bar::{self, SelectionBar};
use super::composer::Composer;
use super::conversation::Conversation;
use super::rooms::RoomList;
use super::{acting, contacts, devices, dialogs, invitations};
use crate::i18n::tr;
use crate::session::on_runtime;

struct Buttons {
    new_room: gtk::Button,
    join: gtk::Button,
    invite: gtk::Button,
    people: gtk::Button,
    contacts: gtk::Button,
    devices: gtk::Button,
}

impl Buttons {
    fn new() -> Self {
        Self {
            new_room: icon_button("list-add-symbolic", &tr("New room"), "new-room"),
            join: icon_button("insert-link-symbolic", &tr("Join from a link"), "join"),
            invite: icon_button("contact-new-symbolic", &tr("Invite"), "invite"),
            people: icon_button("system-users-symbolic", &tr("People"), "people"),
            contacts: text_button(&tr("Contacts"), "contacts"),
            devices: text_button(&tr("Devices"), "devices"),
        }
    }
}

fn icon_button(icon: &str, said: &str, name: &str) -> gtk::Button {
    let button = gtk::Button::builder().icon_name(icon).tooltip_text(said).build();
    button.update_property(&[gtk::accessible::Property::Label(said)]);
    button.set_widget_name(name);
    button
}

fn text_button(label: &str, name: &str) -> gtk::Button {
    let button = gtk::Button::with_label(label);
    button.set_widget_name(name);
    button
}

/// The sidebar's menu: what is not a room.
fn main_menu() -> gtk::MenuButton {
    let menu = gio::Menu::new();
    menu.append(Some(&tr("Starred messages")), Some("chat.starred"));
    let button = gtk::MenuButton::builder().icon_name("open-menu-symbolic").menu_model(&menu).tooltip_text(tr("Main menu")).build();
    button.set_widget_name("main-menu");
    button
}

/// Escape ends a selection; otherwise it goes on to whatever else it closes.
fn escape_ends_selection(chat: &Rc<Chat>) -> gtk::Shortcut {
    let weak = Rc::downgrade(chat);
    let callback = gtk::CallbackAction::new(move |_, _| match weak.upgrade() {
        Some(chat) if chat.conversation.selecting() => {
            selection_bar::finish(&chat);
            glib::Propagation::Stop
        }
        _ => glib::Propagation::Proceed,
    });
    gtk::Shortcut::new(gtk::ShortcutTrigger::parse_string("Escape"), Some(callback))
}

pub struct Chat {
    pub client: Client,
    buttons: Buttons,
    pub toasts: adw::ToastOverlay,
    pub(super) split: adw::NavigationSplitView,
    pub title: adw::WindowTitle,
    pub status: adw::WindowTitle,
    pub(super) room_list: Rc<RoomList>,
    pub conversation: Rc<Conversation>,
    pub composer: Rc<Composer>,
    pub(super) content: gtk::Stack,
    /// The room's header, or the selection header while selecting.
    pub header_stack: gtk::Stack,
    pub selection_bar: SelectionBar,
    pub pinned: Rc<PinnedBar>,
    pub rooms: RefCell<Vec<RoomInfo>>,
    pub selected: RefCell<Option<String>>,
    pub pending: RefCell<Vec<PendingJoin>>,
    pub contacts: RefCell<Vec<Contact>>,
    pub devices: RefCell<Vec<DeviceInfo>>,
    pub invitations_list: gtk::ListBox,
    pub panels: Panels,
}

/// What a keyboard shortcut opens.
type ChatAction = fn(&Rc<Chat>);

/// The dialogs that redraw while open: their lists follow the SDK's events.
#[derive(Default)]
pub struct Panels {
    pub contacts: RefCell<Option<gtk::ListBox>>,
    pub devices: RefCell<Option<gtk::ListBox>>,
    pub code: RefCell<Option<adw::AlertDialog>>,
    /// The open message info sheet: its message and the list of receipts.
    pub receipts: RefCell<Option<(ChatMessage, gtk::ListBox)>>,
}

impl Chat {
    pub async fn start(
        toasts: &adw::ToastOverlay,
        client: Client,
        events: async_channel::Receiver<ClientEvent>,
        host: std::sync::Arc<crate::session::Host>,
    ) {
        let (requests, served) = async_channel::unbounded();
        let chat = Rc::new(Self::layout(toasts, client.clone(), Composer::new(requests)));
        chat.wire();
        super::sending::follow(&chat, served);
        super::sending::install_actions(&chat);
        // The saved state shows first; the relay catches up behind it.
        chat.refresh_rooms().await;
        contacts::load(&chat).await;
        devices::load(&chat).await;
        invitations::load(&chat).await;
        crate::session::RUNTIME.get().expect("runtime").spawn(async move { client.run().await });
        chat.follow_midnight();
        super::events::follow(chat, events, host);
    }

    fn layout(toasts: &adw::ToastOverlay, client: Client, composer: Rc<Composer>) -> Self {
        let chat = Self {
            room_list: RoomList::new(client.clone()),
            conversation: Conversation::new(client.clone()),
            client,
            buttons: Buttons::new(),
            toasts: toasts.clone(),
            split: adw::NavigationSplitView::new(),
            title: adw::WindowTitle::new("", ""),
            status: adw::WindowTitle::new("Buccanet", &tr("Connecting…")),
            composer,
            content: gtk::Stack::builder().transition_type(gtk::StackTransitionType::Crossfade).build(),
            header_stack: gtk::Stack::builder().transition_type(gtk::StackTransitionType::Crossfade).build(),
            selection_bar: SelectionBar::new(),
            pinned: PinnedBar::new(),
            rooms: RefCell::new(Vec::new()),
            selected: RefCell::new(None),
            pending: RefCell::new(Vec::new()),
            contacts: RefCell::new(Vec::new()),
            devices: RefCell::new(Vec::new()),
            invitations_list: gtk::ListBox::builder()
                .css_classes(["boxed-list", "invitations"])
                .selection_mode(gtk::SelectionMode::None)
                .visible(false)
                .build(),
            panels: Panels::default(),
        };
        chat.split.set_sidebar(Some(&adw::NavigationPage::new(&chat.sidebar(), &tr("Rooms"))));
        chat.split.set_content(Some(&adw::NavigationPage::new(&chat.content_page(), &tr("Conversation"))));
        toasts.set_child(Some(&chat.split));
        chat
    }

    fn sidebar(&self) -> adw::ToolbarView {
        let header = adw::HeaderBar::builder().title_widget(&self.status).build();
        header.pack_start(&self.buttons.join);
        header.pack_end(&main_menu());
        header.pack_end(&self.buttons.new_room);
        let column = gtk::Box::builder().orientation(gtk::Orientation::Vertical).css_classes(["sidebar-column"]).build();
        column.append(&self.invitations_list);
        column.append(&self.room_list.widget);
        let footer = gtk::Box::builder().homogeneous(true).css_classes(["sidebar-footer"]).build();
        footer.append(&self.buttons.contacts);
        footer.append(&self.buttons.devices);
        let sidebar = adw::ToolbarView::new();
        sidebar.add_top_bar(&header);
        sidebar.set_content(Some(&gtk::ScrolledWindow::builder().vexpand(true).child(&column).build()));
        sidebar.add_bottom_bar(&footer);
        sidebar
    }

    fn content_page(&self) -> adw::ToolbarView {
        let header = adw::HeaderBar::builder().title_widget(&self.title).build();
        header.pack_end(&self.buttons.invite);
        header.pack_end(&self.buttons.people);
        let empty =
            adw::StatusPage::builder().title(tr("No room open")).description(tr("Pick a room, or make one with the + button.")).build();
        self.content.add_named(&empty, Some("empty"));
        self.content.add_named(&self.conversation.widget, Some("conversation"));
        self.header_stack.add_named(&header, Some("room"));
        self.header_stack.add_named(&self.selection_bar.widget, Some("selection"));
        let content = adw::ToolbarView::new();
        content.add_top_bar(&self.header_stack);
        content.add_top_bar(&self.pinned.widget);
        content.set_content(Some(&self.content));
        content.add_bottom_bar(&self.composer.widget);
        content
    }

    /// Wires buttons once the chat is shared, so handlers can reach it.
    fn wire(self: &Rc<Self>) {
        let actions: [(&gtk::Button, ChatAction); 6] = [
            (&self.buttons.new_room, dialogs::new_room),
            (&self.buttons.join, dialogs::join),
            (&self.buttons.invite, dialogs::invite),
            (&self.buttons.people, dialogs::people),
            (&self.buttons.contacts, contacts::open),
            (&self.buttons.devices, devices::open),
        ];
        for (button, action) in actions {
            let chat = self.clone();
            button.connect_clicked(move |_| action(&chat));
        }
        self.add_shortcuts();
        self.add_actions();
        self.follow_window_focus();
        self.selection_bar.connect(self);
        self.pinned.connect(self);
        let weak = Rc::downgrade(self);
        self.conversation.context.set_sink(Rc::new(move |event| {
            if let Some(chat) = weak.upgrade() {
                acting::on_row_event(&chat, event);
            }
        }));
        let weak = Rc::downgrade(self);
        self.room_list.connect_open(move |room_id| {
            if let Some(chat) = weak.upgrade() {
                chat.open_room(&room_id, true);
            }
        });
    }

    /// What the main menu names: `chat.starred`.
    fn add_actions(self: &Rc<Self>) {
        let group = gio::SimpleActionGroup::new();
        let entries: [(&str, ChatAction); 1] = [("starred", acting::starred::open)];
        for (name, action) in entries {
            let entry = gio::SimpleAction::new(name, None);
            let weak = Rc::downgrade(self);
            entry.connect_activate(move |_, _| {
                if let Some(chat) = weak.upgrade() {
                    action(&chat);
                }
            });
            group.add_action(&entry);
        }
        self.toasts.insert_action_group("chat", Some(&group));
    }

    /// Messages shown while the window was in the background count as read once it is back.
    fn follow_window_focus(&self) {
        let Some(window) = self.toasts.root().and_downcast::<gtk::Window>() else { return };
        let conversation = Rc::downgrade(&self.conversation);
        window.connect_is_active_notify(move |window| {
            if let (true, Some(conversation)) = (window.is_active(), conversation.upgrade()) {
                conversation.mark_read();
            }
        });
    }

    /// Keyboard first, like the terminal UI: Ctrl+N a new room, Ctrl+J join from a link, Ctrl+K
    /// contacts, Ctrl+D devices, Ctrl+I the first waiting invitation.
    fn add_shortcuts(self: &Rc<Self>) {
        let controller = gtk::ShortcutController::new();
        controller.set_scope(gtk::ShortcutScope::Global);
        let actions: [(&str, ChatAction); 5] = [
            ("<Control>n", dialogs::new_room),
            ("<Control>j", dialogs::join),
            ("<Control>k", contacts::open),
            ("<Control>d", devices::open),
            ("<Control>i", invitations::focus_first),
        ];
        for (trigger, action) in actions {
            let chat = self.clone();
            let callback = gtk::CallbackAction::new(move |_, _| {
                action(&chat);
                glib::Propagation::Stop
            });
            controller.add_shortcut(gtk::Shortcut::new(gtk::ShortcutTrigger::parse_string(trigger), Some(callback)));
        }
        controller.add_shortcut(escape_ends_selection(self));
        self.toasts.add_controller(controller);
    }

    pub async fn load_pending(&self) {
        let client = self.client.clone();
        let pending = on_runtime(async move {
            let mut all = Vec::new();
            for room in client.rooms().await.into_iter().filter(|room| room.admin) {
                all.extend(client.pending_requests(&room.room_id).await.unwrap_or_default());
            }
            all
        })
        .await;
        *self.pending.borrow_mut() = pending;
    }
}
