//! The chat view: invitations and rooms on the left, the open conversation and its composer on
//! the right, Contacts and Devices under the rooms. It draws the device's saved state at once
//! and follows the relay in the background.

use std::cell::RefCell;
use std::rc::Rc;

use buccanet_sdk::media_store::FileStore;
use buccanet_sdk::{ChatList, ChatMessage, Client, ClientEvent, Contact, DeviceInfo, PendingJoin, RoomInfo};
use gtk::prelude::*;

use super::acting::ReactionsSheet;
use super::acting::pins::PinnedBar;
use super::acting::selection_bar::SelectionBar;
use super::chat_layout::{Buttons, locked_page};
use super::composer::Composer;
use super::conversation::Conversation;
use super::media::voice::player::Player;
use super::notifications::Notifier;
use super::rooms::RoomList;
use super::rooms::filters::Chips;
use super::search::Search;
use super::search::in_room::RoomSearch;
use super::stranger::StrangerBar;
use super::waiting::WaitingList;
use super::{contacts, devices, invitations};
use crate::i18n::tr;
use crate::session::on_runtime;

pub struct Chat {
    pub client: Client,
    pub(super) buttons: Buttons,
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
    /// Over a direct chat with someone not in the contacts.
    pub stranger: Rc<StrangerBar>,
    pub(super) sidebar_stack: gtk::Stack,
    pub(super) search: Rc<Search>,
    pub(super) chips: Rc<Chips>,
    pub room_search: Rc<RoomSearch>,
    pub(super) locked_page: adw::StatusPage,
    pub(super) locked_unlock: gtk::Button,
    /// The locked room opened with the passcode, until another room opens.
    pub(super) unlocked: RefCell<Option<String>>,
    pub notifier: Notifier,
    pub player: Rc<Player>,
    pub reminders: super::gatherings::Reminders,
    /// The picture wallpaper of the open room.
    look_provider: gtk::CssProvider,
    pub lists: RefCell<Vec<ChatList>>,
    pub rooms: RefCell<Vec<RoomInfo>>,
    pub selected: RefCell<Option<String>>,
    pub pending: RefCell<Vec<PendingJoin>>,
    pub contacts: RefCell<Vec<Contact>>,
    pub devices: RefCell<Vec<DeviceInfo>>,
    pub invitations_list: gtk::ListBox,
    /// The rooms this device asked to join, while it waits.
    pub waiting: WaitingList,
    pub panels: Panels,
}

/// The dialogs that redraw while open: their lists follow the SDK's events.
#[derive(Default)]
pub struct Panels {
    pub contacts: RefCell<Option<gtk::ListBox>>,
    pub devices: RefCell<Option<gtk::ListBox>>,
    pub code: RefCell<Option<adw::AlertDialog>>,
    /// The open message info sheet: its message and the list of receipts.
    pub receipts: RefCell<Option<(ChatMessage, gtk::ListBox)>>,
    /// The open reactions sheet, which follows its message.
    pub reactions: RefCell<Option<Rc<ReactionsSheet>>>,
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
        // Photos, voice messages, files and history past what the state holds live there.
        client.set_media_store(std::sync::Arc::new(FileStore::new(media_folder())));
        // The saved state shows first; the relay catches up behind it.
        chat.refresh_rooms().await;
        chat.load_lists().await;
        contacts::load(&chat).await;
        devices::load(&chat).await;
        invitations::load(&chat).await;
        super::waiting::load(&chat).await;
        crate::session::RUNTIME.get().expect("runtime").spawn(async move { client.run().await });
        chat.follow_midnight();
        super::events::follow(chat, events, host);
    }

    fn layout(toasts: &adw::ToastOverlay, client: Client, composer: Rc<Composer>) -> Self {
        let (locked_page, locked_unlock) = locked_page();
        let conversation = Conversation::new(client.clone());
        let chat = Self {
            player: Player::new(conversation.context.voice.clone()),
            look_provider: super::wallpaper::provider(),
            reminders: super::gatherings::Reminders::default(),
            room_list: RoomList::new(client.clone()),
            sidebar_stack: crossfade_stack(),
            search: Search::new(),
            chips: Chips::new(),
            room_search: RoomSearch::new(),
            locked_page,
            locked_unlock,
            unlocked: RefCell::new(None),
            notifier: Notifier::default(),
            lists: RefCell::new(Vec::new()),
            conversation,
            client,
            buttons: Buttons::new(),
            toasts: toasts.clone(),
            // Wide enough for the filter chips in French ("Tous", "Non lus", "Groupes") and +.
            split: adw::NavigationSplitView::builder().sidebar_width_fraction(0.28).max_sidebar_width(320.0).build(),
            title: adw::WindowTitle::new("", ""),
            status: adw::WindowTitle::new("Buccanet", &tr("Connecting…")),
            composer,
            content: crossfade_stack(),
            header_stack: crossfade_stack(),
            selection_bar: SelectionBar::new(),
            pinned: PinnedBar::new(),
            stranger: StrangerBar::new(),
            rooms: RefCell::new(Vec::new()),
            selected: RefCell::new(None),
            pending: RefCell::new(Vec::new()),
            contacts: RefCell::new(Vec::new()),
            devices: RefCell::new(Vec::new()),
            invitations_list: invitations_list(),
            waiting: WaitingList::new(),
            panels: Panels::default(),
        };
        chat.split.set_sidebar(Some(&adw::NavigationPage::new(&chat.sidebar(), &tr("Rooms"))));
        chat.split.set_content(Some(&adw::NavigationPage::new(&chat.content_page(), &tr("Conversation"))));
        toasts.set_child(Some(&chat.split));
        chat
    }

    /// The open room's wallpaper and bubble colour.
    pub fn apply_look(&self) {
        let look = self.selected.borrow().as_deref().map(super::wallpaper::look_of).unwrap_or_default();
        super::wallpaper::apply(self.conversation.widget.upcast_ref(), &self.look_provider, &look);
    }

    /// Shows the search results in place of the rooms, or the rooms again.
    pub fn show_search(&self, searching: bool) {
        self.sidebar_stack.set_visible_child_name(if searching { "search" } else { "rooms" });
    }

    /// Whether the search results take the room list's place.
    pub fn searching(&self) -> bool {
        self.sidebar_stack.visible_child_name().as_deref() == Some("search")
    }

    /// The person's lists, for the chips and the rooms' menus.
    pub async fn load_lists(self: &Rc<Self>) {
        let client = self.client.clone();
        let lists = on_runtime(async move { client.lists().await }).await;
        self.set_lists(lists);
    }

    pub fn set_lists(self: &Rc<Self>, lists: Vec<ChatList>) {
        *self.lists.borrow_mut() = lists.clone();
        self.chips.set_lists(lists);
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

/// Where this computer keeps the bytes of attachments, in the person's data folder.
fn media_folder() -> std::path::PathBuf {
    gtk::glib::user_data_dir().join("buccanet").join("media")
}

fn crossfade_stack() -> gtk::Stack {
    gtk::Stack::builder().transition_type(gtk::StackTransitionType::Crossfade).build()
}

/// Invitations from people who are not contacts, above the rooms while there are any.
fn invitations_list() -> gtk::ListBox {
    gtk::ListBox::builder().css_classes(["boxed-list", "invitations"]).selection_mode(gtk::SelectionMode::None).visible(false).build()
}
