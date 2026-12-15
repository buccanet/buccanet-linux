//! The pieces of a bubble: author, Forwarded label, quote, text, metadata with time and ticks,
//! reaction pills and the failed state. Names and texts come from other devices: plain text,
//! or markup built from escaped text.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use adw::prelude::*;
use buccanet_sdk::{ChatMessage, Delivery, Quote, ReactionCount};
use gtk::glib;

use super::context::{RowContext, RowEvent};
use crate::i18n::{ntr_f, tr, tr_f};
use crate::ui::format;
use crate::ui::rich_text::{self, EVERYONE_HREF, MEMBER_HREF, Mention};

/// The widest a line of text runs in a bubble, in characters, for comfortable reading.
const LINE_MAX_CHARS: i32 = 56;
/// The longest a quote's excerpt shows, in characters, before it ends with an ellipsis.
const EXCERPT_MAX_CHARS: i32 = 48;
/// How many author colors the stylesheet holds.
const AUTHOR_COLORS: u32 = 8;
/// The most emoji a message's pills show; past that, the most given ones show with a pill for
/// the rest.
const PILLS_MAX: usize = 6;

thread_local! {
    /// The emoji each message's pills showed last, so only a new one animates in.
    static PILLS_SHOWN: RefCell<HashMap<String, Vec<String>>> = RefCell::new(HashMap::new());
}

/// The author's name in a group, in the author's own color.
pub fn author(message: &ChatMessage) -> gtk::Label {
    let label = gtk::Label::builder().label(&message.author_name).xalign(0.0).css_classes(["caption-heading", "author"]).build();
    label.add_css_class(&format!("author-{}", author_color(&message.sender_device_id)));
    label
}

/// One of the eight author colors, from the device id, so it stays as members come and go.
pub fn author_color(device_id: &str) -> u32 {
    // FNV-1a: small, stable across runs and platforms.
    let hash = device_id.bytes().fold(0x811c_9dc5_u32, |hash, byte| (hash ^ u32::from(byte)).wrapping_mul(0x0100_0193));
    hash % AUTHOR_COLORS
}

pub fn forwarded() -> gtk::Box {
    let line = gtk::Box::builder().css_classes(["forwarded", "dim-label"]).build();
    line.append(&gtk::Image::from_icon_name("mail-forward-symbolic"));
    line.append(&gtk::Label::builder().label(tr("Forwarded")).css_classes(["caption"]).build());
    line
}

/// The quoted message: author and excerpt; a tap goes to it when it can be shown.
pub fn quote(quoted: &Quote, context: &Rc<RowContext>) -> gtk::Button {
    let card = gtk::Box::builder().orientation(gtk::Orientation::Vertical).css_classes(["quote"]).build();
    let author = if quoted.own { tr("You") } else { quoted.author_name.clone() };
    // A private reply names the room the message was posted in.
    let heading = match quoted.origin.as_ref().and_then(|origin| origin.room_title.as_deref()) {
        Some(room) => tr_f("{name} · {room}", &[("name", &author), ("room", room)]),
        None => author,
    };
    card.append(&gtk::Label::builder().label(heading).xalign(0.0).css_classes(["caption-heading", "accent"]).build());
    let excerpt = if quoted.deleted { tr("This message was deleted") } else { rich_text::plain(&quoted.excerpt) };
    let excerpt = gtk::Label::builder()
        .label(excerpt)
        .xalign(0.0)
        .ellipsize(gtk::pango::EllipsizeMode::End)
        .max_width_chars(EXCERPT_MAX_CHARS)
        .single_line_mode(true)
        .css_classes(["caption"])
        .build();
    if quoted.deleted {
        excerpt.add_css_class("dim-label");
    }
    card.append(&excerpt);
    let button = gtk::Button::builder().child(&card).css_classes(["flat", "quote-button"]).sensitive(quoted.available).build();
    let (context, id, origin) = (context.clone(), quoted.id.clone(), quoted.origin.as_ref().map(|origin| origin.room_id.clone()));
    button.connect_clicked(move |_| {
        context.emit(match &origin {
            Some(room_id) => RowEvent::QuoteElsewhere { room_id: room_id.clone(), id: id.clone() },
            None => RowEvent::Quote(id.clone()),
        })
    });
    button
}

/// The text with its styles, mentions and links, in one label or, once a long message is
/// opened, in consecutive blocks. Text this device could not decrypt, a deleted message and a
/// type this version does not know read as notices.
pub fn text(message: &ChatMessage, context: &Rc<RowContext>) -> Vec<gtk::Label> {
    if message.deleted || message.unreadable {
        let label = text_label();
        label.set_selectable(false);
        if message.deleted {
            label.set_label(&tr("This message was deleted"));
            label.add_css_class("deleted-note");
        } else {
            label.set_label(&message.text);
            label.add_css_class("dim-label");
        }
        return vec![label];
    }
    let labels = super::long_text::labels(message, context, &mentions(message, context));
    for label in &labels {
        follow_links(label, context);
        if (1..=3).contains(&message.large_emoji) {
            label.add_css_class(&format!("large-emoji-{}", message.large_emoji));
        }
    }
    labels
}

/// A label for a bubble's text, wrapping inside a long word when it must, with no hyphen at
/// the break, which would read as a character the writer never typed.
pub fn text_label() -> gtk::Label {
    let no_hyphens = gtk::pango::AttrList::new();
    no_hyphens.insert(gtk::pango::AttrInt::new_insert_hyphens(false));
    gtk::Label::builder()
        .xalign(0.0)
        .wrap(true)
        .wrap_mode(gtk::pango::WrapMode::WordChar)
        .max_width_chars(LINE_MAX_CHARS)
        .selectable(true)
        .attributes(&no_hyphens)
        .css_classes(["body"])
        .build()
}

fn mentions(message: &ChatMessage, context: &RowContext) -> Vec<Mention> {
    let mut found = Vec::new();
    for device_id in &message.mentions {
        if let Some(name) = context.member_name(device_id) {
            found.push(Mention { name, href: format!("{MEMBER_HREF}{device_id}") });
        }
    }
    if message.mentions_all {
        found.push(Mention { name: "all".into(), href: EVERYONE_HREF.into() });
        found.push(Mention { name: "everyone".into(), href: EVERYONE_HREF.into() });
    }
    found
}

/// A mention opens the member or the room's people; other links open as usual.
fn follow_links(label: &gtk::Label, context: &Rc<RowContext>) {
    let context = context.clone();
    label.connect_activate_link(move |_, uri| {
        if let Some(device_id) = uri.strip_prefix(MEMBER_HREF) {
            context.emit(RowEvent::Member(device_id.to_string()));
            glib::Propagation::Stop
        } else if uri == EVERYONE_HREF {
            context.emit(RowEvent::Everyone);
            glib::Propagation::Stop
        } else {
            glib::Propagation::Proceed
        }
    });
}

/// The preview the sender's device made of the message's first link: a tap opens it.
pub fn link_preview(preview: &buccanet_sdk::LinkPreview) -> gtk::Button {
    let card = gtk::Box::builder().orientation(gtk::Orientation::Vertical).css_classes(["link-preview"]).build();
    if !preview.thumbnail.is_empty()
        && let Ok(texture) = gtk::gdk::Texture::from_bytes(&glib::Bytes::from(&preview.thumbnail))
    {
        card.append(
            &gtk::Picture::builder()
                .paintable(&texture)
                .content_fit(gtk::ContentFit::Cover)
                .height_request(120)
                .can_shrink(true)
                .css_classes(["link-picture"])
                .build(),
        );
    }
    let lines = gtk::Box::builder().orientation(gtk::Orientation::Vertical).css_classes(["link-lines"]).build();
    for (text, class) in [(&preview.title, "heading"), (&preview.description, "caption")] {
        if let Some(text) = text {
            lines.append(&link_line(text, class));
        }
    }
    let site = preview.url.split('/').nth(2).unwrap_or(&preview.url).to_string();
    lines.append(&gtk::Label::builder().label(site).xalign(0.0).css_classes(["caption", "dim-label"]).build());
    card.append(&lines);
    let button = gtk::Button::builder().child(&card).overflow(gtk::Overflow::Hidden).css_classes(["flat", "link-preview-button"]).build();
    let url = preview.url.clone();
    button.connect_clicked(move |button| {
        let parent = button.root().and_downcast::<gtk::Window>();
        gtk::UriLauncher::new(&url).launch(parent.as_ref(), None::<&gtk::gio::Cancellable>, |_| {});
    });
    button
}

/// A line of a link preview: two lines at most, then an ellipsis.
fn link_line(text: &str, class: &str) -> gtk::Label {
    gtk::Label::builder().label(text).xalign(0.0).wrap(true).lines(2).ellipsize(gtk::pango::EllipsizeMode::End).css_classes([class]).build()
}

/// Under a message of a type this version cannot show.
pub fn unsupported_note() -> gtk::Label {
    gtk::Label::builder()
        .label(tr("Update Buccanet to see this message"))
        .xalign(0.0)
        .wrap(true)
        .css_classes(["caption", "dim-label", "unsupported-note"])
        .build()
}

/// The time with what changed: Edited, a timer when it disappears, a star, and the tick.
pub fn meta(message: &ChatMessage) -> gtk::Box {
    let meta = gtk::Box::builder().valign(gtk::Align::End).css_classes(["meta"]).build();
    if message.starred {
        meta.append(&icon("starred-symbolic", &tr("Starred")));
    }
    if message.expires_at_ms.is_some() {
        meta.append(&icon("buccanet-timer-symbolic", &tr("Disappears")));
    }
    if message.edited_at.is_some() && !message.deleted {
        meta.append(&gtk::Label::builder().label(tr("Edited")).css_classes(["caption"]).build());
    }
    let time = format::local_of_iso(&message.at).map(|moment| format::clock(&moment)).unwrap_or_default();
    meta.append(&gtk::Label::builder().label(time).css_classes(["caption", "numeric"]).build());
    if let Some(delivery) = message.delivery {
        meta.append(&tick(delivery));
    }
    meta
}

fn icon(name: &str, said: &str) -> gtk::Image {
    let image = gtk::Image::builder().icon_name(name).css_classes(["meta-icon"]).tooltip_text(said).build();
    image.update_property(&[gtk::accessible::Property::Label(said)]);
    image
}

fn tick(delivery: Delivery) -> gtk::Image {
    let (icon, state, said) = match delivery {
        Delivery::Pending => ("buccanet-pending-symbolic", "pending", tr("Sending")),
        Delivery::Sent => ("buccanet-sent-symbolic", "sent", tr("Sent")),
        Delivery::Delivered => ("buccanet-delivered-symbolic", "delivered", tr("Delivered")),
        Delivery::Read => ("buccanet-delivered-symbolic", "read", tr("Read")),
        Delivery::Failed => ("buccanet-failed-symbolic", "failed", tr("Not sent")),
    };
    let image = gtk::Image::builder().icon_name(icon).css_classes(["tick", state]).tooltip_text(&said).build();
    image.update_property(&[gtk::accessible::Property::Label(&said)]);
    image
}

/// Pills under the bubble: each emoji with its count in tabular figures, the person's own
/// highlighted, and past `PILLS_MAX` emoji a last pill counting the reactions left out. A pill
/// that was not there before grows in. Each opens who reacted.
pub fn reactions(message: &ChatMessage, context: &Rc<RowContext>) -> gtk::Box {
    let line = gtk::Box::builder().css_classes(["reactions"]).halign(if message.own { gtk::Align::End } else { gtk::Align::Start }).build();
    let shown_before = PILLS_SHOWN.with(|shown| shown.borrow().get(&message.id).cloned());
    let (shown, left_out) = pills_of(&message.reactions);
    for reaction in shown {
        let pill = reaction_pill(&format!("{} {}", reaction.emoji, reaction.count), message, context);
        if reaction.mine {
            pill.add_css_class("mine");
        }
        if shown_before.as_ref().is_some_and(|before| !before.contains(&reaction.emoji)) {
            pill.add_css_class("appearing");
        }
        line.append(&pill);
    }
    if left_out > 0 {
        let more = reaction_pill(&format!("+{left_out}"), message, context);
        more.set_tooltip_text(Some(&ntr_f("{count} more reaction", "{count} more reactions", left_out, &[])));
        line.append(&more);
    }
    let emoji = message.reactions.iter().map(|reaction| reaction.emoji.clone()).collect();
    PILLS_SHOWN.with(|shown| shown.borrow_mut().insert(message.id.clone(), emoji));
    line
}

fn reaction_pill(label: &str, message: &ChatMessage, context: &Rc<RowContext>) -> gtk::Button {
    let pill = gtk::Button::builder().label(label).css_classes(["reaction-pill", "caption", "numeric"]).build();
    let (context, message) = (context.clone(), message.clone());
    pill.connect_clicked(move |_| context.emit(RowEvent::Reactions(message.clone())));
    pill
}

/// The pills that show, in the message's order, and how many reactions the others hold. Past
/// `PILLS_MAX` emoji, the most given ones keep a pill and the person's own stays in view.
fn pills_of(reactions: &[ReactionCount]) -> (Vec<&ReactionCount>, u32) {
    if reactions.len() <= PILLS_MAX {
        return (reactions.iter().collect(), 0);
    }
    let mut ranked: Vec<usize> = (0..reactions.len()).collect();
    ranked.sort_by_key(|&index| (std::cmp::Reverse(reactions[index].mine), std::cmp::Reverse(reactions[index].count)));
    let mut kept: Vec<usize> = ranked[..PILLS_MAX - 1].to_vec();
    kept.sort_unstable();
    let left_out = (0..reactions.len()).filter(|index| !kept.contains(index)).map(|index| reactions[index].count).sum();
    (kept.into_iter().map(|index| &reactions[index]).collect(), left_out)
}

/// Under a message the relay refused: what happened, Retry and Discard. The text stays.
pub fn failed_actions(message: &ChatMessage) -> gtk::Box {
    let row = gtk::Box::builder().css_classes(["failed-actions"]).build();
    let note = gtk::Label::builder().label(tr("Not sent")).hexpand(true).xalign(0.0).css_classes(["caption", "failure-note"]).build();
    note.set_tooltip_text(message.failure.as_deref());
    row.append(&note);
    let target = glib::Variant::from(message.id.as_str());
    for (label, action) in [(tr("Retry"), "conversation.retry"), (tr("Discard"), "conversation.discard")] {
        let button =
            gtk::Button::builder().label(label).action_name(action).action_target(&target).css_classes(["flat", "caption"]).build();
        row.append(&button);
    }
    row
}

#[cfg(test)]
mod tests {
    use super::*;

    fn counts(list: &[(&str, u32, bool)]) -> Vec<ReactionCount> {
        list.iter().map(|&(emoji, count, mine)| ReactionCount { emoji: emoji.into(), count, mine }).collect()
    }

    #[test]
    fn an_author_keeps_one_of_the_colors() {
        assert_eq!(author_color("device-a"), author_color("device-a"));
        assert!(author_color("device-b") < AUTHOR_COLORS);
    }

    #[test]
    fn a_few_emoji_all_show() {
        let reactions = counts(&[("👍", 3, false), ("❤️", 1, true)]);
        assert_eq!(pills_of(&reactions), (reactions.iter().collect(), 0));
    }

    #[test]
    fn past_the_cap_the_most_given_and_the_own_show_in_order() {
        let reactions =
            counts(&[("a", 1, false), ("b", 9, false), ("c", 2, true), ("d", 1, false), ("e", 7, false), ("f", 5, false), ("g", 4, false)]);
        let (shown, left_out) = pills_of(&reactions);
        let emoji: Vec<&str> = shown.iter().map(|reaction| reaction.emoji.as_str()).collect();
        assert_eq!(emoji, ["b", "c", "e", "f", "g"]);
        assert_eq!(left_out, 2);
    }
}
