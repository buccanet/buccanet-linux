//! What the rows of a conversation share: who is in the room, for mentions, and where the
//! person's gestures on a row go. Rows are built by the list's factory, far from the chat, so
//! they report what the person did as a `RowEvent` and the chat acts on it.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use buccanet_sdk::{ChatMessage, Client, MemberInfo, RsvpAnswer};

use super::bubble_body::TextSizes;
use crate::ui::media::cache::MediaCache;

/// What the person did on a row.
pub enum RowEvent {
    /// Right click, long press or the hover button: the message's actions.
    Menu {
        anchor: gtk::Widget,
        message: ChatMessage,
    },
    /// A double tap reacts with the first quick emoji.
    React {
        message: ChatMessage,
        emoji: String,
    },
    /// A tap on a reaction pill: who reacted.
    Reactions(ChatMessage),
    /// A swipe to the right on a bubble.
    Reply(ChatMessage),
    /// A tap on a quote: the message it quotes.
    Quote(String),
    /// A tap on the quote of a private reply: the message it answers, in its room.
    QuoteElsewhere {
        room_id: String,
        id: String,
    },
    /// A tap on a message while selecting.
    Toggle(String),
    /// A tap on a mentioned name: the member's sheet, by device id.
    Member(String),
    /// A tap on `@all`: the room's people.
    Everyone,
    /// A tap on a photo or video: the viewer at that attachment.
    Media {
        message: ChatMessage,
        index: usize,
    },
    /// Save a file attachment.
    File {
        message: ChatMessage,
        index: usize,
    },
    /// Stop sending an attachment; the chunks sent stay sent.
    CancelUpload {
        message: ChatMessage,
        attachment_id: String,
    },
    /// Send a stopped or failed attachment again, from where it stopped.
    ResumeUpload {
        message: ChatMessage,
        attachment_id: String,
    },
    /// Play or pause a voice message.
    Voice {
        message: ChatMessage,
        index: usize,
    },
    /// Move a voice message to a share of its length.
    Seek {
        message: ChatMessage,
        index: usize,
        fraction: f64,
    },
    /// The next playback speed for voice messages.
    Speed,
    Vote {
        message: ChatMessage,
        choices: Vec<u32>,
    },
    ClosePoll(ChatMessage),
    PollVoters(ChatMessage),
    Rsvp {
        message: ChatMessage,
        answer: RsvpAnswer,
    },
    EditEvent(ChatMessage),
    CancelEvent(ChatMessage),
    /// Add the person a message shares to the contacts; its button says how it went.
    AddSharedContact {
        message: ChatMessage,
        button: gtk::Button,
    },
    /// Open the direct chat with a person, by person id.
    MessagePerson(String),
    /// Read more on a folded long message, by id: its row shows the whole text.
    Unfold(String),
}

pub type Sink = Rc<dyn Fn(RowEvent)>;

/// Shared by every row of the open room.
pub struct RowContext {
    sink: RefCell<Option<Sink>>,
    pub members: RefCell<Vec<MemberInfo>>,
    /// Messages that just came in, which grow in once when their row first shows.
    pub arriving: RefCell<HashSet<String>>,
    /// The person ids of this person's contacts, for shared contact cards.
    pub contacts: RefCell<HashSet<String>>,
    /// The long messages the person opened with Read more, by id.
    pub expanded: RefCell<HashSet<String>>,
    /// What was measured of each message's text, by `sizes_key`, kept while the list builds
    /// rows again.
    pub text_sizes: RefCell<HashMap<String, Rc<RefCell<TextSizes>>>>,
    /// Members' photos read so far, by photo id.
    pub photos: RefCell<HashMap<String, gtk::gdk::Texture>>,
    pub client: Client,
    pub media: Rc<MediaCache>,
    pub voice: Rc<crate::ui::media::voice::VoiceState>,
}

impl RowContext {
    pub fn new(client: Client) -> Rc<Self> {
        Rc::new(Self {
            sink: RefCell::new(None),
            members: RefCell::new(Vec::new()),
            arriving: RefCell::default(),
            contacts: RefCell::default(),
            expanded: RefCell::default(),
            text_sizes: RefCell::default(),
            photos: RefCell::default(),
            client,
            media: Rc::default(),
            voice: Rc::default(),
        })
    }

    pub fn set_sink(&self, sink: Sink) {
        *self.sink.borrow_mut() = Some(sink);
    }

    /// Hands an event to the chat; the sink is cloned out first, so the chat may redraw rows.
    pub fn emit(&self, event: RowEvent) {
        let sink = self.sink.borrow().clone();
        if let Some(sink) = sink {
            sink(event);
        }
    }

    /// The measures of a message's text as shown now: a new text, a deletion or an unfolding
    /// starts afresh.
    pub fn text_sizes(&self, message: &ChatMessage, folded: bool) -> Rc<RefCell<TextSizes>> {
        let edited = message.edited_at.as_deref().unwrap_or_default();
        let key = format!("{}/{edited}/{}/{folded}", message.id, message.deleted);
        self.text_sizes.borrow_mut().entry(key).or_default().clone()
    }

    pub fn member_name(&self, device_id: &str) -> Option<String> {
        self.members.borrow().iter().find(|member| member.device_id == device_id).map(|member| member.name.clone())
    }
}
