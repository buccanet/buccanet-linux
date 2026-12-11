//! What the conversation knows of its attachments: transfers moving, the photos and videos for
//! the viewer, and the voice message that plays next.

use std::rc::Rc;

use buccanet_sdk::{AttachmentKind, ChatMessage};

use super::Conversation;

impl Conversation {
    /// A transfer moved: the attachment's ring follows.
    pub fn transfer(self: &Rc<Self>, room_id: &str, message_id: &str, attachment_id: &str, done: u32, total: u32) {
        if self.room().as_deref() != Some(room_id) {
            return;
        }
        let changed = {
            let mut state = self.state.borrow_mut();
            let attachment = state
                .messages
                .iter_mut()
                .find(|message| message.id == message_id)
                .and_then(|message| message.attachments.iter_mut().find(|attachment| attachment.id == attachment_id));
            attachment.map(|attachment| (attachment.done, attachment.total) = (done, total)).is_some()
        };
        if changed {
            self.redraw();
        }
    }

    /// The photos and videos shown, oldest first, for the viewer.
    pub fn media_items(&self) -> Vec<(ChatMessage, usize)> {
        let state = self.state.borrow();
        let visual = |kind: buccanet_sdk::AttachmentKind| matches!(kind, AttachmentKind::Image | AttachmentKind::Video);
        state
            .messages
            .iter()
            .flat_map(|message| {
                message
                    .attachments
                    .iter()
                    .enumerate()
                    .filter(|(_, attachment)| visual(attachment.kind))
                    .map(move |(index, _)| (message.clone(), index))
            })
            .collect()
    }

    /// The voice message after this one, to play next.
    pub fn voice_after(&self, message_id: &str, index: usize) -> Option<(ChatMessage, usize)> {
        let state = self.state.borrow();
        let voices = state.messages.iter().flat_map(|message| {
            message
                .attachments
                .iter()
                .enumerate()
                .filter(|(_, attachment)| attachment.kind == AttachmentKind::Voice)
                .map(move |(place, _)| (message, place))
        });
        let mut seen = false;
        for (message, place) in voices {
            if seen {
                return Some((message.clone(), place));
            }
            seen = message.id == message_id && place == index;
        }
        None
    }
}
