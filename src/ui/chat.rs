//! The chat view: invitations and rooms on the left, the selected conversation on the right,
//! Contacts and Devices under the rooms.

use std::cell::RefCell;
use std::rc::Rc;

use adw::prelude::*;
use buccanet_sdk::{ChatMessage, Client, ClientEvent, Contact, DeviceInfo, DeviceKind, PendingJoin, RoomInfo};
use gtk::glib;

use super::{contacts, devices, dialogs, invitations, plain_toast};
use crate::session::on_runtime;

struct Buttons {
    new_room: gtk::Button,
    join: gtk::Button,
    invite: gtk::Button,
    people: gtk::Button,
    send: gtk::Button,
    contacts: gtk::Button,
    devices: gtk::Button,
}

impl Buttons {
    fn new() -> Self {
        let send = button("Send", "send");
        send.add_css_class("suggested-action");
        Self {
            new_room: button("New room", "new-room"),
            join: button("Join", "join"),
            invite: button("Invite", "invite"),
            people: button("People", "people"),
            send,
            contacts: button("Contacts", "contacts"),
            devices: button("Devices", "devices"),
        }
    }
}

pub struct Chat {
    pub client: Client,
    buttons: Buttons,
    pub toasts: adw::ToastOverlay,
    rooms_list: gtk::ListBox,
    messages: gtk::ListBox,
    scroller: gtk::ScrolledWindow,
    title: adw::WindowTitle,
    entry: gtk::Entry,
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

fn button(label: &str, name: &str) -> gtk::Button {
    let button = gtk::Button::with_label(label);
    button.set_widget_name(name);
    button
}

impl Chat {
    pub async fn start(
        toasts: &adw::ToastOverlay,
        client: Client,
        events: async_channel::Receiver<ClientEvent>,
        host: std::sync::Arc<crate::session::Host>,
    ) {
        let chat = Rc::new(Self::layout(toasts, client.clone()));
        chat.wire();
        let follower = client.clone();
        let _ = on_runtime(async move { follower.sync().await }).await;
        crate::session::RUNTIME.get().expect("runtime").spawn(async move { client.run().await });
        chat.load_pending().await;
        contacts::load(&chat).await;
        devices::load(&chat).await;
        invitations::load(&chat).await;
        chat.reload().await;
        glib::spawn_future_local(async move {
            while let Ok(event) = events.recv().await {
                // The relay forgot this device: the SDK stopped, and the window goes back to onboarding.
                if matches!(event, ClientEvent::DeviceUnknown) {
                    crate::session::forget(&host).await;
                    super::window::forgotten(&chat.toasts, host, events);
                    return;
                }
                chat.on_event(event).await;
            }
        });
    }

    fn layout(toasts: &adw::ToastOverlay, client: Client) -> Self {
        let rooms_list = gtk::ListBox::builder().css_classes(["navigation-sidebar"]).build();
        let messages = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).css_classes(["boxed-list-separate"]).build();
        let scroller = gtk::ScrolledWindow::builder().vexpand(true).child(&messages).build();
        let entry = gtk::Entry::builder().placeholder_text("Message the room").hexpand(true).build();
        entry.set_widget_name("composer");
        let title = adw::WindowTitle::new("Buccanet", "");
        let chat = Self {
            client,
            buttons: Buttons::new(),
            toasts: toasts.clone(),
            rooms_list,
            messages,
            scroller,
            title,
            entry,
            rooms: RefCell::new(Vec::new()),
            selected: RefCell::new(None),
            pending: RefCell::new(Vec::new()),
            contacts: RefCell::new(Vec::new()),
            devices: RefCell::new(Vec::new()),
            invitations_list: gtk::ListBox::builder()
                .css_classes(["boxed-list"])
                .selection_mode(gtk::SelectionMode::None)
                .visible(false)
                .build(),
            panels: Panels::default(),
        };
        toasts.set_child(Some(&chat.split_view()));
        chat
    }

    fn split_view(&self) -> adw::NavigationSplitView {
        let sidebar_header = adw::HeaderBar::new();
        sidebar_header.pack_start(&self.buttons.join);
        sidebar_header.pack_end(&self.buttons.new_room);
        self.invitations_list.set_margin_start(8);
        self.invitations_list.set_margin_end(8);
        self.invitations_list.set_margin_top(8);
        let column = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(4).build();
        column.append(&self.invitations_list);
        column.append(&self.rooms_list);
        let footer = gtk::Box::builder().spacing(8).margin_top(8).margin_bottom(8).margin_start(8).margin_end(8).homogeneous(true).build();
        footer.append(&self.buttons.contacts);
        footer.append(&self.buttons.devices);
        let sidebar = adw::ToolbarView::new();
        sidebar.add_top_bar(&sidebar_header);
        sidebar.set_content(Some(&gtk::ScrolledWindow::builder().vexpand(true).child(&column).build()));
        sidebar.add_bottom_bar(&footer);
        let content_header = adw::HeaderBar::builder().title_widget(&self.title).build();
        content_header.pack_end(&self.buttons.invite);
        content_header.pack_end(&self.buttons.people);
        let composer = gtk::Box::builder().spacing(8).margin_top(8).margin_bottom(8).margin_start(8).margin_end(8).build();
        composer.append(&self.entry);
        composer.append(&self.buttons.send);
        let content = adw::ToolbarView::new();
        content.add_top_bar(&content_header);
        content.set_content(Some(&self.scroller));
        content.add_bottom_bar(&composer);
        adw::NavigationSplitView::builder()
            .sidebar(&adw::NavigationPage::new(&sidebar, "Rooms"))
            .content(&adw::NavigationPage::new(&content, "Conversation"))
            .build()
    }

    /// Wires buttons once the chat is shared, so handlers can reach it.
    fn wire(self: &Rc<Self>) {
        let chat = self.clone();
        self.buttons.new_room.connect_clicked(move |_| dialogs::new_room(&chat));
        let chat = self.clone();
        self.buttons.join.connect_clicked(move |_| dialogs::join(&chat));
        let chat = self.clone();
        self.buttons.invite.connect_clicked(move |_| dialogs::invite(&chat));
        let chat = self.clone();
        self.buttons.people.connect_clicked(move |_| dialogs::people(&chat));
        let chat = self.clone();
        self.buttons.contacts.connect_clicked(move |_| contacts::open(&chat));
        let chat = self.clone();
        self.buttons.devices.connect_clicked(move |_| devices::open(&chat));
        let chat = self.clone();
        self.buttons.send.connect_clicked(move |_| chat.clone().send());
        let chat = self.clone();
        self.entry.connect_activate(move |_| chat.clone().send());
        self.add_shortcuts();
        let chat = self.clone();
        self.rooms_list.connect_row_activated(move |_, row| {
            let room = chat.rooms.borrow().get(row.index() as usize).map(|room| room.room_id.clone());
            *chat.selected.borrow_mut() = room;
            let chat = chat.clone();
            glib::spawn_future_local(async move { chat.show_messages().await });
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

    fn send(self: Rc<Self>) {
        let text = self.entry.text().trim().to_string();
        let Some(room) = self.selected.borrow().clone() else {
            return;
        };
        if text.is_empty() {
            return;
        }
        self.entry.set_text("");
        glib::spawn_future_local(async move {
            let client = self.client.clone();
            let room_id = room.clone();
            match on_runtime(async move { client.send_text(&room_id, &text).await }).await {
                Ok(_) => self.show_messages().await,
                Err(error) => self.toasts.add_toast(plain_toast(&super::failure_text(&error))),
            }
        });
    }

    pub async fn reload(&self) {
        let client = self.client.clone();
        let mut rooms = on_runtime(async move { client.rooms().await }).await;
        // The person's devices room carries no conversation: it stays out of the list.
        rooms.retain(|room| !room.devices);
        rooms.sort_by_key(|room| std::cmp::Reverse(room.last_seq));
        super::clear(&self.rooms_list);
        for room in &rooms {
            self.rooms_list.append(&room_row(room));
        }
        if self.selected.borrow().is_none() {
            *self.selected.borrow_mut() = rooms.first().map(|room| room.room_id.clone());
        }
        *self.rooms.borrow_mut() = rooms;
        self.show_messages().await;
        self.entry.grab_focus();
    }

    pub async fn show_messages(&self) {
        let Some(room_id) = self.selected.borrow().clone() else {
            return;
        };
        let room = self.rooms.borrow().iter().find(|room| room.room_id == room_id).cloned();
        if let Some(room) = &room {
            self.title.set_title(&room_name(room));
            self.title.set_subtitle(&room.members.iter().map(|member| member.name.clone()).collect::<Vec<_>>().join(", "));
        }
        let client = self.client.clone();
        let list = on_runtime(async move { client.messages(&room_id, 0).await }).await.unwrap_or_default();
        super::clear(&self.messages);
        for message in &list {
            self.messages.append(&bubble(message));
        }
        let adjustment = self.scroller.vadjustment();
        glib::idle_add_local_once(move || adjustment.set_value(adjustment.upper()));
    }

    async fn load_pending(&self) {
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

    async fn on_event(self: &Rc<Self>, event: ClientEvent) {
        match event {
            ClientEvent::JoinedRoom { room } => {
                if !room.devices {
                    *self.selected.borrow_mut() = Some(room.room_id);
                }
                self.reload().await;
            }
            ClientEvent::Message { .. } | ClientEvent::RoomUpdated { .. } | ClientEvent::LeftRoom { .. } => self.reload().await,
            ClientEvent::HistoryImported { count, shared_by, .. } => {
                self.toasts.add_toast(plain_toast(&format!("{shared_by} shared {count} earlier messages")));
                self.reload().await;
            }
            ClientEvent::JoinRequested { request } => {
                let place = if request.code.is_some() { "Devices to compare its code" } else { "People to let them in" };
                self.toasts.add_toast(plain_toast(&format!("{} asks to join. Open {place}.", request.name)));
                self.pending.borrow_mut().push(request);
                devices::redraw(self);
            }
            ClientEvent::JoinRejected { .. } => self.toasts.add_toast(plain_toast("Your request to join was declined.")),
            // Any admin decided, here or on another device: the request no longer waits.
            ClientEvent::JoinClosed { request_id, .. } => {
                self.pending.borrow_mut().retain(|pending| pending.request_id != request_id);
                devices::redraw(self);
            }
            ClientEvent::ContactsUpdated { contacts } => contacts::updated(self, contacts),
            ClientEvent::DevicesUpdated { devices } => devices::updated(self, devices),
            ClientEvent::Invited { invitation } => {
                self.toasts.add_toast(plain_toast(&format!("{} sent you an invitation. It waits above your rooms.", invitation.name)));
                invitations::load(self).await;
            }
            // This app shows no presence or typing yet.
            ClientEvent::Connection { .. } | ClientEvent::Activity { .. } => {}
            ClientEvent::Error { message } => eprintln!("buccanet: {message}"),
            // The event loop in `start` handles it before any other.
            ClientEvent::DeviceUnknown => {}
        }
    }
}

/// The room's title, or for a direct chat the other person's name.
fn room_name(room: &RoomInfo) -> String {
    room.name().unwrap_or_else(|| "Untitled room".into())
}

/// A room in the sidebar. Titles are set by room members, so they are shown as plain text.
fn room_row(room: &RoomInfo) -> adw::ActionRow {
    let agents = room.members.iter().filter(|member| member.kind == DeviceKind::Agent).count();
    let ai = if agents > 0 { format!(" · {agents} ai") } else { String::new() };
    adw::ActionRow::builder()
        .title(room_name(room))
        .subtitle(format!("{} members{ai}", room.members.len()))
        .use_markup(false)
        .activatable(true)
        .build()
}

fn bubble(message: &ChatMessage) -> gtk::ListBoxRow {
    let author =
        gtk::Label::builder().label(if message.own { "You" } else { &message.author_name }).xalign(0.0).css_classes(["heading"]).build();
    if message.author_kind == DeviceKind::Agent {
        author.add_css_class("monospace");
        author.add_css_class("accent");
    }
    let text = gtk::Label::builder().label(&message.text).xalign(0.0).wrap(true).selectable(true).build();
    // The SDK words a message this device could not decrypt in `text`; it reads as a notice.
    if message.unreadable {
        text.add_css_class("dim-label");
        text.set_selectable(false);
    }
    let column = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(2)
        .margin_top(8)
        .margin_bottom(8)
        .margin_start(12)
        .margin_end(12)
        .build();
    column.append(&author);
    column.append(&text);
    if message.shared {
        column.add_css_class("dim-label");
    }
    gtk::ListBoxRow::builder().child(&column).activatable(false).build()
}
