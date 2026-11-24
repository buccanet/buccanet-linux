//! The chat view: rooms on the left, the selected conversation on the right.

use std::cell::RefCell;
use std::rc::Rc;

use adw::prelude::*;
use buccanet_sdk::{ChatMessage, Client, ClientEvent, DeviceKind, PendingJoin, RoomInfo};
use gtk::glib;

use super::dialogs;
use crate::session::on_runtime;

struct Buttons {
    new_room: gtk::Button,
    join: gtk::Button,
    invite: gtk::Button,
    people: gtk::Button,
    send: gtk::Button,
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
    ) {
        let chat = Rc::new(Self::layout(toasts, client.clone()));
        chat.wire();
        let follower = client.clone();
        let _ = on_runtime(async move { follower.sync().await }).await;
        crate::session::RUNTIME
            .get()
            .expect("runtime")
            .spawn(async move { client.run().await });
        chat.load_pending().await;
        chat.reload().await;
        glib::spawn_future_local(async move {
            while let Ok(event) = events.recv().await {
                chat.on_event(event).await;
            }
        });
    }

    fn layout(toasts: &adw::ToastOverlay, client: Client) -> Self {
        let rooms_list = gtk::ListBox::builder()
            .css_classes(["navigation-sidebar"])
            .build();
        let messages = gtk::ListBox::builder()
            .selection_mode(gtk::SelectionMode::None)
            .css_classes(["boxed-list-separate"])
            .build();
        let scroller = gtk::ScrolledWindow::builder()
            .vexpand(true)
            .child(&messages)
            .build();
        let entry = gtk::Entry::builder()
            .placeholder_text("Message the room")
            .hexpand(true)
            .build();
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
        };
        toasts.set_child(Some(&chat.split_view()));
        chat
    }

    fn split_view(&self) -> adw::NavigationSplitView {
        let sidebar_header = adw::HeaderBar::new();
        sidebar_header.pack_start(&self.buttons.join);
        sidebar_header.pack_end(&self.buttons.new_room);
        let sidebar = adw::ToolbarView::new();
        sidebar.add_top_bar(&sidebar_header);
        sidebar.set_content(Some(
            &gtk::ScrolledWindow::builder()
                .child(&self.rooms_list)
                .build(),
        ));
        let content_header = adw::HeaderBar::builder().title_widget(&self.title).build();
        content_header.pack_end(&self.buttons.invite);
        content_header.pack_end(&self.buttons.people);
        let composer = gtk::Box::builder()
            .spacing(8)
            .margin_top(8)
            .margin_bottom(8)
            .margin_start(8)
            .margin_end(8)
            .build();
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
        self.buttons
            .new_room
            .connect_clicked(move |_| dialogs::new_room(&chat));
        let chat = self.clone();
        self.buttons
            .join
            .connect_clicked(move |_| dialogs::join(&chat));
        let chat = self.clone();
        self.buttons
            .invite
            .connect_clicked(move |_| dialogs::invite(&chat));
        let chat = self.clone();
        self.buttons
            .people
            .connect_clicked(move |_| dialogs::people(&chat));
        let chat = self.clone();
        self.buttons
            .send
            .connect_clicked(move |_| chat.clone().send());
        let chat = self.clone();
        self.entry.connect_activate(move |_| chat.clone().send());
        self.add_shortcuts();
        let chat = self.clone();
        self.rooms_list.connect_row_activated(move |_, row| {
            let room = chat
                .rooms
                .borrow()
                .get(row.index() as usize)
                .map(|room| room.room_id.clone());
            *chat.selected.borrow_mut() = room;
            let chat = chat.clone();
            glib::spawn_future_local(async move { chat.show_messages().await });
        });
    }

    /// Ctrl+N opens a new room, Ctrl+J joins from a link: keyboard first, like the terminal UI.
    fn add_shortcuts(self: &Rc<Self>) {
        let controller = gtk::ShortcutController::new();
        controller.set_scope(gtk::ShortcutScope::Global);
        let chat = self.clone();
        let new_room = gtk::CallbackAction::new(move |_, _| {
            dialogs::new_room(&chat);
            glib::Propagation::Stop
        });
        controller.add_shortcut(gtk::Shortcut::new(
            gtk::ShortcutTrigger::parse_string("<Control>n"),
            Some(new_room),
        ));
        let chat = self.clone();
        let join = gtk::CallbackAction::new(move |_, _| {
            dialogs::join(&chat);
            glib::Propagation::Stop
        });
        controller.add_shortcut(gtk::Shortcut::new(
            gtk::ShortcutTrigger::parse_string("<Control>j"),
            Some(join),
        ));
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
                Err(error) => self.toasts.add_toast(adw::Toast::new(&error.to_string())),
            }
        });
    }

    pub async fn reload(&self) {
        let client = self.client.clone();
        let mut rooms = on_runtime(async move { client.rooms().await }).await;
        rooms.sort_by(|a, b| b.last_seq.cmp(&a.last_seq));
        while let Some(row) = self.rooms_list.row_at_index(0) {
            self.rooms_list.remove(&row);
        }
        for room in &rooms {
            let agents = room
                .members
                .iter()
                .filter(|member| member.kind == DeviceKind::Agent)
                .count();
            let subtitle = format!(
                "{} members{}",
                room.members.len(),
                if agents > 0 {
                    format!(" · {agents} ai")
                } else {
                    String::new()
                }
            );
            let row = adw::ActionRow::builder()
                .title(room.title.clone().unwrap_or_else(|| "Untitled room".into()))
                .subtitle(subtitle)
                .activatable(true)
                .build();
            self.rooms_list.append(&row);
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
        let room = self
            .rooms
            .borrow()
            .iter()
            .find(|room| room.room_id == room_id)
            .cloned();
        if let Some(room) = &room {
            self.title
                .set_title(room.title.as_deref().unwrap_or("Untitled room"));
            self.title.set_subtitle(
                &room
                    .members
                    .iter()
                    .map(|member| member.name.clone())
                    .collect::<Vec<_>>()
                    .join(", "),
            );
        }
        let client = self.client.clone();
        let list = on_runtime(async move { client.messages(&room_id, 0).await })
            .await
            .unwrap_or_default();
        while let Some(row) = self.messages.row_at_index(0) {
            self.messages.remove(&row);
        }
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
                all.extend(
                    client
                        .pending_requests(&room.room_id)
                        .await
                        .unwrap_or_default(),
                );
            }
            all
        })
        .await;
        *self.pending.borrow_mut() = pending;
    }

    async fn on_event(&self, event: ClientEvent) {
        match event {
            ClientEvent::JoinedRoom { room } => {
                *self.selected.borrow_mut() = Some(room.room_id);
                self.reload().await;
            }
            ClientEvent::Message { .. }
            | ClientEvent::RoomUpdated { .. }
            | ClientEvent::LeftRoom { .. } => self.reload().await,
            ClientEvent::HistoryImported {
                count, shared_by, ..
            } => {
                self.toasts.add_toast(adw::Toast::new(&format!(
                    "{shared_by} shared {count} earlier messages"
                )));
                self.reload().await;
            }
            ClientEvent::JoinRequested { request } => {
                self.toasts.add_toast(adw::Toast::new(&format!(
                    "{} asks to join. Open People to let them in.",
                    request.name
                )));
                self.pending.borrow_mut().push(request);
            }
            ClientEvent::JoinRejected { .. } => self
                .toasts
                .add_toast(adw::Toast::new("Your request to join was declined.")),
            ClientEvent::Connection { .. } => {}
            ClientEvent::Error { message } => eprintln!("buccanet: {message}"),
        }
    }
}

fn bubble(message: &ChatMessage) -> gtk::ListBoxRow {
    let author = gtk::Label::builder()
        .label(if message.own {
            "You"
        } else {
            &message.author_name
        })
        .xalign(0.0)
        .css_classes(["heading"])
        .build();
    if message.author_kind == DeviceKind::Agent {
        author.add_css_class("monospace");
        author.add_css_class("accent");
    }
    let text = gtk::Label::builder()
        .label(&message.text)
        .xalign(0.0)
        .wrap(true)
        .selectable(true)
        .build();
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
    gtk::ListBoxRow::builder()
        .child(&column)
        .activatable(false)
        .build()
}
