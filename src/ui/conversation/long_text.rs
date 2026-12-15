//! A long message folds to its first stretch, as WhatsApp does: about 30 lines or 2,000
//! characters, whichever comes first, then a Read more link that opens it in place. Only an
//! opened bubble lays out its whole text, and it stays open while the app runs.

use std::rc::Rc;

use buccanet_sdk::ChatMessage;
use gtk::glib::{self, markup_escape_text};

use super::context::RowContext;
use crate::i18n::tr;
use crate::ui::links;
use crate::ui::rich_text::{self, Mention};

const PREVIEW_MAX_CHARS: usize = 2000;
const PREVIEW_MAX_LINES: usize = 30;
/// How far back from the cut a space is looked for, so the last word shows whole.
const WORD_BACKOFF_CHARS: usize = 80;
const READ_MORE_HREF: &str = "buccanet-read-more:";

/// The start of a text a folded bubble shows, or `None` when the whole text is short enough.
/// A cut inside a word moves back to the last space near it, and before a link it would split.
pub fn preview(text: &str) -> Option<&str> {
    let by_lines = text.match_indices('\n').nth(PREVIEW_MAX_LINES - 1).map(|(at, _)| at);
    let by_chars = text.char_indices().nth(PREVIEW_MAX_CHARS).map(|(at, _)| at);
    let cut = by_lines.into_iter().chain(by_chars).min()?;
    let cut = links::find(text).into_iter().find(|link| link.start < cut && cut < link.end).map_or(cut, |link| link.start);
    let head = &text[..cut];
    if text[cut..].starts_with(char::is_whitespace) {
        return Some(head.trim_end());
    }
    let word_start = head.rfind(char::is_whitespace).filter(|at| head[*at..].chars().count() <= WORD_BACKOFF_CHARS);
    Some(head[..word_start.unwrap_or(cut)].trim_end())
}

/// Puts a message's text in its label: folded with a Read more link when it is long and the
/// person has not opened it yet, whole otherwise.
pub fn fill(label: &gtk::Label, message: &ChatMessage, context: &Rc<RowContext>, mentions: Vec<Mention>) {
    let head = preview(&message.text).filter(|_| !context.expanded.borrow().contains(&message.id));
    let Some(head) = head else {
        label.set_markup(&rich_text::markup(&message.text, &mentions));
        return;
    };
    // The link's words stay together on one line.
    let words = tr("Read more").replace(' ', "\u{a0}");
    let link = format!("<a href=\"{READ_MORE_HREF}\">{}</a>", markup_escape_text(&words));
    label.set_markup(&format!("{}… {link}", rich_text::markup(head, &mentions)));
    let (context, id, text) = (context.clone(), message.id.clone(), message.text.clone());
    label.connect_activate_link(move |label, uri| {
        if uri != READ_MORE_HREF {
            return glib::Propagation::Proceed;
        }
        context.expanded.borrow_mut().insert(id.clone());
        label.set_markup(&rich_text::markup(&text, &mentions));
        glib::Propagation::Stop
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_text_folds_at_its_first_stretch() {
        assert_eq!(preview("short"), None);
        assert_eq!(preview(&"e".repeat(PREVIEW_MAX_CHARS)), None);
        let unbroken = "e".repeat(16_000);
        assert_eq!(preview(&unbroken).map(str::len), Some(PREVIEW_MAX_CHARS));
        let words = "lorem ipsum ".repeat(1_000);
        let head = preview(&words).expect("folded");
        assert!(head.len() <= PREVIEW_MAX_CHARS);
        assert!(head.ends_with("ipsum") || head.ends_with("lorem"));
        let lines = "line\n".repeat(40);
        assert_eq!(preview(&lines).map(|head| head.lines().count()), Some(PREVIEW_MAX_LINES));
        let accents = "é".repeat(3_000);
        assert_eq!(preview(&accents).map(|head| head.chars().count()), Some(PREVIEW_MAX_CHARS));
    }

    #[test]
    fn the_fold_never_splits_a_link() {
        let text = format!("{} https://example.org/{}", "a".repeat(1_990), "p".repeat(50));
        assert_eq!(preview(&text), Some("a".repeat(1_990).as_str()));
    }
}
