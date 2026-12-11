//! The chat view: invitations and rooms on the left, the open conversation and its composer on
//! the right, Contacts and Devices under the rooms. It draws the device's saved state at once
//! and follows the relay in the background.

use std::cell::RefCell;
use std::rc::Rc;

use adw::prelude::*;
use buccanet_sdk::{Client, ClientEvent, Contact, DeviceInfo, PendingJoin, RoomInfo};
use gtk::glib;

use super::composer::Composer;
use super::conversation::Conversation;
use super::rooms::{RoomList, room_name};
use super::{contacts, devices, dialogs, invitations};
use crate::i18n::{tr, tr_f};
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

/// Where the composer's text goes: the person in a direct chat, the room otherwise.
fn placeholder(room: &RoomInfo) -> String {
    let name = room_name(room);
    if room.peer.is_some() { tr_f("Message {name}", &[("name", &name)]) } else { tr_f("Message {room}", &[("room", &name)]) }
}

fn text_button(label: &str, name: &str) -> gtk::Button {
    let button = gtk::Button::with_label(label);
    button.set_widget_name(name);
    button
}

pub struct Chat {
    pub client: Client,
    buttons: Buttons,
    pub toasts: adw::ToastOverlay,
    split: adw::NavigationSplitView,
    pub title: adw::WindowTitle,
    pub status: adw::WindowTitle,
    room_list: Rc<RoomList>,
    pub conversation: Rc<Conversation>,
    pub composer: Rc<Composer>,
    content: gtk::Stack,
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
        let content = adw::ToolbarView::new();
        content.add_top_bar(&header);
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
        self.follow_window_focus();
        let weak = Rc::downgrade(self);
        self.room_list.connect_open(move |room_id| {
            if let Some(chat) = weak.upgrade() {
                chat.open_room(&room_id, true);
            }
        });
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
        self.toasts.add_controller(controller);
    }

    /// Opens a room: its conversation, its draft and its header. `focus` puts the keyboard in
    /// the composer, when the person asked for the room.
    pub fn open_room(self: &Rc<Self>, room_id: &str, focus: bool) {
        let Some(room) = self.rooms.borrow().iter().find(|room| room.room_id == room_id).cloned() else { return };
        *self.selected.borrow_mut() = Some(room_id.to_string());
        self.room_list.select(Some(room_id));
        self.composer.switch_to(Some(room_id), room.draft.as_deref());
        if self.conversation.room().as_deref() != Some(room_id) {
            self.conversation.open(&room);
        }
        self.content.set_visible_child_name("conversation");
        self.update_header();
        if focus {
            self.split.set_show_content(true);
            self.composer.focus();
        }
    }

    /// Reads the rooms again, in the SDK's order, and redraws what changed.
    pub async fn refresh_rooms(self: &Rc<Self>) {
        let client = self.client.clone();
        let mut rooms = on_runtime(async move { client.rooms().await }).await;
        // The person's devices room carries no conversation: it stays out of the list.
        rooms.retain(|room| !room.devices);
        *self.rooms.borrow_mut() = rooms.clone();
        let selected = self.selected.borrow().clone().filter(|id| rooms.iter().any(|room| &room.room_id == id));
        self.room_list.set(rooms.clone(), selected.as_deref());
        match (selected, rooms.first()) {
            (Some(_), _) => self.update_header(),
            (None, Some(first)) => self.open_room(&first.room_id, false),
            (None, None) => self.close_room(),
        }
    }

    fn close_room(&self) {
        *self.selected.borrow_mut() = None;
        self.conversation.close();
        self.composer.switch_to(None, None);
        self.content.set_visible_child_name("empty");
        self.title.set_title("");
        self.title.set_subtitle("");
    }

    /// The room's name over who is in it, or over who types now.
    pub fn update_header(&self) {
        let Some(room_id) = self.selected.borrow().clone() else { return };
        let Some(room) = self.rooms.borrow().iter().find(|room| room.room_id == room_id).cloned() else { return };
        self.title.set_title(&room_name(&room));
        self.composer.set_placeholder(&placeholder(&room));
        let typing = super::events::typing_line(&room, &self.client.activity(&room_id));
        let members = room.members.iter().map(|member| member.name.clone()).collect::<Vec<_>>().join(", ");
        self.title.set_subtitle(&typing.unwrap_or(members));
    }

    /// At each local midnight, "Today" becomes "Yesterday" in every list.
    fn follow_midnight(self: &Rc<Self>) {
        let weak = Rc::downgrade(self);
        let wait = super::format::seconds_to_midnight(&super::format::now());
        glib::timeout_add_seconds_local_once(wait, move || {
            let Some(chat) = weak.upgrade() else { return };
            chat.room_list.refresh_times(chat.selected.borrow().as_deref());
            chat.conversation.refresh_days();
            chat.follow_midnight();
        });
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
