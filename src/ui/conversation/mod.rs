//! The open conversation: a virtualised list of rows read a page at a time. Rows change in
//! place by message id; older pages come in above the viewport without moving it; a message
//! that arrives while the person reads older ones waits behind the jump to latest button.
//! `jumping` goes to one message and back, `selection` holds the messages the person selects.

mod bubble;
mod bubble_body;
mod bubble_parts;
pub mod context;
mod jumping;
mod selection;
mod timeline;

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::rc::Rc;

use buccanet_sdk::{ChatMessage, Client, RoomInfo};
use gtk::glib;
use gtk::prelude::*;

use super::list_model::{ListMirror, value_of};
use crate::session::on_runtime;
use context::RowContext;
use timeline::{Row, Shape};

/// Messages read per page, and messages shown above the first unread one.
const PAGE: u32 = 50;
const UNREAD_CONTEXT: u32 = 10;
/// The most one page holds, as the SDK caps it.
const PAGE_MAX: u32 = 200;
/// How close to an edge, in pixels, counts as at that edge.
const NEAR_EDGE: f64 = 48.0;

/// What the conversation shows and where the reader is.
#[derive(Default)]
struct State {
    room: Option<String>,
    direct: bool,
    messages: Vec<ChatMessage>,
    more_before: bool,
    unread_after: Option<u64>,
    loading_older: bool,
    /// The first position is set: from then on, nearing the top reads the page before.
    settled: bool,
    at_bottom: bool,
    new_below: u32,
    read_up_to: u64,
    /// The shown messages stop before the newest: the list came from a jump.
    more_after: bool,
    loading_newer: bool,
    /// The message a jump landed on, highlighted for a moment.
    highlight: Option<String>,
    /// The messages selected, while the person selects.
    selection: Option<BTreeSet<String>>,
}

pub struct Conversation {
    pub widget: gtk::Overlay,
    client: Client,
    view: gtk::ListView,
    scroller: gtk::ScrolledWindow,
    rows: ListMirror<Row>,
    jump: gtk::Revealer,
    jump_count: gtk::Label,
    state: RefCell<State>,
    pub context: Rc<RowContext>,
}

impl Conversation {
    pub fn new(client: Client) -> Rc<Self> {
        let rows = ListMirror::new();
        let context = RowContext::new();
        let view = gtk::ListView::builder()
            .model(&gtk::NoSelection::new(Some(rows.model().clone())))
            .factory(&factory(&context))
            .css_classes(["timeline"])
            .build();
        let scroller = gtk::ScrolledWindow::builder().vexpand(true).hscrollbar_policy(gtk::PolicyType::Never).child(&view).build();
        let (jump, jump_button, jump_count) = jump_button();
        let widget = gtk::Overlay::builder().child(&scroller).build();
        widget.add_overlay(&jump);
        let conversation = Rc::new(Self { widget, client, view, scroller, rows, jump, jump_count, state: RefCell::default(), context });
        conversation.follow_scrolling(&jump_button);
        conversation
    }

    fn follow_scrolling(self: &Rc<Self>, jump_button: &gtk::Button) {
        let weak = Rc::downgrade(self);
        self.scroller.vadjustment().connect_value_changed(move |_| {
            if let Some(conversation) = weak.upgrade() {
                conversation.scrolled();
            }
        });
        // A reader at the bottom stays there while rows come in or settle to their real height.
        let weak = Rc::downgrade(self);
        self.scroller.vadjustment().connect_changed(move |adjustment| {
            let Some(conversation) = weak.upgrade() else { return };
            let pinned = {
                let state = conversation.state.borrow();
                state.settled && state.at_bottom
            };
            if pinned {
                adjustment.set_value(adjustment.upper() - adjustment.page_size());
            }
        });
        let weak = Rc::downgrade(self);
        jump_button.connect_clicked(move |_| {
            if let Some(conversation) = weak.upgrade() {
                conversation.go_to_latest();
            }
        });
    }

    pub fn room(&self) -> Option<String> {
        self.state.borrow().room.clone()
    }

    /// Shows a room: its newest page, from the first unread message when some wait.
    pub fn open(self: &Rc<Self>, room: &RoomInfo) {
        let unread_after = (room.unread > 0).then_some(room.read_seq);
        *self.state.borrow_mut() =
            State { room: Some(room.room_id.clone()), direct: room.peer.is_some(), unread_after, ..State::default() };
        self.set_members(room);
        self.rows.apply(Vec::new());
        self.jump.set_reveal_child(false);
        self.load_newest((room.unread + UNREAD_CONTEXT).clamp(PAGE, PAGE_MAX), None);
    }

    /// Who is in the room, for the names of mentions.
    pub fn set_members(&self, room: &RoomInfo) {
        if self.room().as_deref() == Some(room.room_id.as_str()) {
            *self.context.members.borrow_mut() = room.members.clone();
        }
    }

    /// Reads the newest page with the outbox, then goes to the unread separator or the end, or
    /// to `then` once it shows.
    fn load_newest(self: &Rc<Self>, limit: u32, then: Option<String>) {
        let Some(room_id) = self.room() else { return };
        let (this, client) = (self.clone(), self.client.clone());
        glib::spawn_future_local(async move {
            let id = room_id.clone();
            let loaded = on_runtime(async move {
                Ok::<_, buccanet_sdk::SdkError>((client.messages_page(&id, None, limit).await?, client.outbox(&id).await?))
            })
            .await;
            let Ok((page, outbox)) = loaded else { return };
            if this.room().as_deref() != Some(room_id.as_str()) {
                return;
            }
            {
                let mut state = this.state.borrow_mut();
                (state.more_before, state.more_after) = (page.more_before, false);
                state.messages.clear();
                for message in page.messages.into_iter().chain(outbox) {
                    timeline::merge(&mut state.messages, message);
                }
            }
            this.redraw();
            match then {
                Some(id) => this.jump_to(&id),
                None => this.settle(),
            }
        });
    }

    /// No room open.
    pub fn close(&self) {
        *self.state.borrow_mut() = State::default();
        self.rows.apply(Vec::new());
        self.jump.set_reveal_child(false);
    }

    /// Applies the rows again. A reader at the bottom stays there: replacing the last row moves
    /// the list's anchor to the row before it.
    fn redraw(self: &Rc<Self>) {
        let (rows, stick) = {
            let state = self.state.borrow();
            let shape = Shape {
                unread_after: state.unread_after,
                direct: state.direct,
                highlight: state.highlight.as_deref(),
                selection: state.selection.as_ref(),
            };
            (timeline::rows(&state.messages, &shape), state.settled && state.at_bottom && !state.more_after)
        };
        self.rows.apply(rows);
        if stick {
            let this = self.clone();
            glib::idle_add_local_once(move || this.scroll_to_end());
        }
    }

    /// Takes the first position once the rows are laid out: the unread separator at the top
    /// when there is one, the newest message otherwise.
    fn settle(self: &Rc<Self>) {
        let this = self.clone();
        glib::idle_add_local_once(move || {
            let separator = this.rows.items().iter().position(|row| *row == Row::Unread);
            this.scroll_to_end();
            if let Some(index) = separator {
                this.view.scroll_to(index as u32, gtk::ListScrollFlags::NONE, None);
            }
            this.state.borrow_mut().settled = true;
            this.scrolled();
        });
    }

    /// Goes to the newest message and stays with it as rows settle.
    pub fn scroll_to_end(&self) {
        self.state.borrow_mut().at_bottom = true;
        let count = self.rows.model().n_items();
        if count > 0 {
            self.view.scroll_to(count - 1, gtk::ListScrollFlags::NONE, None);
        }
        // A message taller than the view shows its end, where its time and ticks are.
        let adjustment = self.scroller.vadjustment();
        adjustment.set_value(adjustment.upper() - adjustment.page_size());
    }

    /// A message in this room: a new one from someone, or one of the person's.
    pub fn add(self: &Rc<Self>, message: ChatMessage) {
        if self.room().as_deref() != Some(message.room_id.as_str()) {
            return;
        }
        if self.state.borrow().more_after {
            // The list shows older messages after a jump: the new one waits behind the button.
            if !message.own {
                self.state.borrow_mut().new_below += 1;
            }
            self.show_jump();
            return;
        }
        let (follow, arrived) = {
            let mut state = self.state.borrow_mut();
            let arrived = !state.messages.iter().any(|shown| shown.id == message.id);
            let own = message.own;
            if own {
                // The person answered: what came before counts as read.
                state.unread_after = None;
            }
            timeline::merge(&mut state.messages, message);
            (state.at_bottom || own, arrived && !own)
        };
        self.redraw();
        if follow {
            let this = self.clone();
            glib::idle_add_local_once(move || this.scroll_to_end());
        } else if arrived {
            self.state.borrow_mut().new_below += 1;
            self.show_jump();
        }
        self.mark_read();
    }

    /// The outbox moved a message of the person: it changes in place.
    pub fn replace(self: &Rc<Self>, message: ChatMessage) {
        if self.room().as_deref() != Some(message.room_id.as_str()) {
            return;
        }
        timeline::merge(&mut self.state.borrow_mut().messages, message);
        self.redraw();
    }

    /// Messages that left the room's list: discarded, deleted for the person, or expired. The
    /// reader stays where they are.
    pub fn remove(self: &Rc<Self>, room_id: &str, ids: &[String]) {
        if self.room().as_deref() != Some(room_id) {
            return;
        }
        let mut state = self.state.borrow_mut();
        timeline::remove(&mut state.messages, ids);
        if let Some(selection) = state.selection.as_mut() {
            selection.retain(|id| !ids.contains(id));
        }
        drop(state);
        self.redraw();
    }

    /// A message shown now, by id.
    pub fn message(&self, message_id: &str) -> Option<ChatMessage> {
        self.state.borrow().messages.iter().find(|message| message.id == message_id).cloned()
    }

    /// The others received and read up to these seqs.
    pub fn delivered(self: &Rc<Self>, room_id: &str, delivered_seq: u64, read_seq: u64) {
        if self.room().as_deref() != Some(room_id) {
            return;
        }
        timeline::raise(&mut self.state.borrow_mut().messages, delivered_seq, read_seq);
        self.redraw();
    }

    /// Binds every row again, as day names change at midnight.
    pub fn refresh_days(&self) {
        self.rows.refresh_all();
    }

    /// Follows the reader: the page before near the top, read and no jump button at the bottom.
    fn scrolled(self: &Rc<Self>) {
        let adjustment = self.scroller.vadjustment();
        let from_bottom = adjustment.upper() - adjustment.page_size() - adjustment.value();
        let near_top = adjustment.value() < adjustment.page_size().max(NEAR_EDGE);
        let (older, newer) = {
            let mut state = self.state.borrow_mut();
            state.at_bottom = from_bottom <= NEAR_EDGE;
            if state.at_bottom && !state.more_after {
                state.new_below = 0;
            }
            let older = state.settled && near_top && state.more_before && !state.loading_older;
            (older, state.settled && state.at_bottom && state.more_after && !state.loading_newer)
        };
        self.show_jump();
        if older {
            self.load_older();
        }
        if newer {
            self.load_newer();
        }
        self.mark_read();
    }

    fn show_jump(&self) {
        let state = self.state.borrow();
        self.jump.set_reveal_child(state.settled && (!state.at_bottom || state.more_after));
        self.jump_count.set_visible(state.new_below > 0);
        self.jump_count.set_label(&state.new_below.to_string());
    }

    fn load_older(self: &Rc<Self>) {
        let (room_id, oldest) = {
            let mut state = self.state.borrow_mut();
            state.loading_older = true;
            (state.room.clone(), state.messages.iter().map(|message| message.seq).find(|seq| *seq > 0))
        };
        let (Some(room_id), Some(oldest)) = (room_id, oldest) else { return };
        let (this, client) = (self.clone(), self.client.clone());
        glib::spawn_future_local(async move {
            let id = room_id.clone();
            let page = on_runtime(async move { client.messages_page(&id, Some(oldest), PAGE).await }).await;
            if this.room().as_deref() != Some(room_id.as_str()) {
                return;
            }
            let mut state = this.state.borrow_mut();
            state.loading_older = false;
            if let Ok(page) = page {
                state.more_before = page.more_before;
                timeline::prepend(&mut state.messages, page.messages);
                drop(state);
                this.redraw();
            }
        });
    }

    /// Reads the room up to its newest message once the person sees it in the active window.
    pub fn mark_read(&self) {
        let window_active = self.widget.root().and_downcast::<gtk::Window>().is_some_and(|window| window.is_active());
        let (room_id, newest) = {
            let state = self.state.borrow();
            let newest = timeline::newest_seq(&state.messages).filter(|seq| *seq > state.read_up_to);
            let visible = state.at_bottom && state.settled && !state.more_after && window_active;
            (state.room.clone(), newest.filter(|_| visible))
        };
        let (Some(room_id), Some(seq)) = (room_id, newest) else { return };
        self.state.borrow_mut().read_up_to = seq;
        let client = self.client.clone();
        glib::spawn_future_local(async move {
            if let Err(error) = on_runtime(async move { client.mark_read(&room_id, seq).await }).await {
                eprintln!("buccanet: read position not kept: {error}");
            }
        });
    }
}

/// Each row's slot is emptied and filled on bind, so recycled rows hold nothing stale.
fn factory(context: &Rc<RowContext>) -> gtk::SignalListItemFactory {
    let factory = gtk::SignalListItemFactory::new();
    factory.connect_setup(|_, item| {
        let Some(item) = item.downcast_ref::<gtk::ListItem>() else { return };
        item.set_activatable(false);
        item.set_focusable(false);
        item.set_child(Some(&gtk::Box::new(gtk::Orientation::Vertical, 0)));
    });
    let context = context.clone();
    factory.connect_bind(move |_, item| {
        let Some(item) = item.downcast_ref::<gtk::ListItem>() else { return };
        let (Some(slot), Some(row)) = (item.child().and_downcast::<gtk::Box>(), item.item().and_then(|object| value_of::<Row>(&object)))
        else {
            return;
        };
        bubble::fill(&slot, &row, &context);
    });
    factory
}

/// The floating button that goes back to the newest message, with the count of new ones.
fn jump_button() -> (gtk::Revealer, gtk::Button, gtk::Label) {
    let count = gtk::Label::builder().css_classes(["caption-heading", "numeric", "jump-count"]).visible(false).build();
    let content = gtk::Box::builder().halign(gtk::Align::Center).build();
    content.append(&gtk::Image::from_icon_name("buccanet-jump-symbolic"));
    content.append(&count);
    let button =
        gtk::Button::builder().child(&content).tooltip_text(crate::i18n::tr("Jump to the latest message")).css_classes(["osd"]).build();
    let revealer = gtk::Revealer::builder()
        .transition_type(gtk::RevealerTransitionType::Crossfade)
        .transition_duration(150)
        .halign(gtk::Align::End)
        .valign(gtk::Align::End)
        .css_classes(["jump-button"])
        .child(&button)
        .build();
    (revealer, button, count)
}
