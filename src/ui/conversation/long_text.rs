//! A long message folds to its first stretch, as WhatsApp does: about 30 lines or 2,000
//! characters, whichever comes first, then a Read more link that opens it in place. An opened
//! message lays out in consecutive blocks of up to 1,000 characters, one label each, as Pango
//! shapes the rest of a paragraph again for every line it breaks: a paragraph of 16,000
//! characters with no space took half a second at each resize.

use std::rc::Rc;

use buccanet_sdk::ChatMessage;
use gtk::glib::{self, markup_escape_text};
use unicode_segmentation::UnicodeSegmentation;

use super::bubble_parts::text_label;
use super::context::{RowContext, RowEvent};
use crate::i18n::tr;
use crate::ui::links;
use crate::ui::rich_text::{self, Mention};

const PREVIEW_MAX_CHARS: usize = 2000;
const PREVIEW_MAX_LINES: usize = 30;
/// How far back from the cut a space is looked for, so the last word shows whole.
const WORD_BACKOFF_CHARS: usize = 80;
/// The most characters one block of an opened message holds.
const BLOCK_MAX_CHARS: usize = 1000;
/// The most characters a block holds when its text runs with no space.
const RUN_MAX_CHARS: usize = 500;
const READ_MORE_HREF: &str = "buccanet-read-more:";

/// The start of a text a folded bubble shows, or `None` when the whole text is short enough.
/// A cut inside a word moves back to the last space near it, and before a link it would split.
pub fn preview(text: &str) -> Option<&str> {
    let by_lines = text.match_indices('\n').nth(PREVIEW_MAX_LINES - 1).map(|(at, _)| at);
    let by_chars = text.char_indices().nth(PREVIEW_MAX_CHARS).map(|(at, _)| at);
    let cut = by_lines.into_iter().chain(by_chars).min()?;
    let cut = outside_links(text, cut);
    let head = &text[..cut];
    if text[cut..].starts_with(char::is_whitespace) {
        return Some(head.trim_end());
    }
    let word_start = head.rfind(char::is_whitespace).filter(|at| head[*at..].chars().count() <= WORD_BACKOFF_CHARS);
    Some(head[..word_start.unwrap_or(cut)].trim_end())
}

/// The cut, moved to the start of a link it would split.
fn outside_links(text: &str, cut: usize) -> usize {
    links::find(text).into_iter().find(|link| link.start < cut && cut < link.end).map_or(cut, |link| link.start)
}

/// The text in consecutive blocks that read as the whole text once stacked.
pub fn blocks(text: &str) -> Vec<&str> {
    let mut blocks = Vec::new();
    let mut rest = text;
    while let Some((end, next)) = block_end(rest) {
        blocks.push(&rest[..end]);
        rest = &rest[next..];
    }
    blocks.push(rest);
    blocks
}

/// Where the first block of `rest` ends and the next one starts, or `None` when `rest` is one
/// block. A block of words holds up to `BLOCK_MAX_CHARS` and ends at a line break, which the
/// next block's start stands for, else after a space outside a link. A run with no space, the
/// hardest for Pango, ends between two graphemes after `RUN_MAX_CHARS`.
fn block_end(rest: &str) -> Option<(usize, usize)> {
    let words_limit = rest.char_indices().nth(BLOCK_MAX_CHARS).map(|(at, _)| at);
    let window = &rest[..words_limit.unwrap_or(rest.len())];
    if words_limit.is_some() {
        if let Some(line_end) = window.rfind('\n').filter(|at| *at > 0) {
            return Some((line_end, line_end + 1));
        }
        let after_space = window.rfind(char::is_whitespace).map(|at| at + 1).filter(|at| outside_links(rest, *at) == *at);
        if let Some(cut) = after_space {
            return Some((cut, cut));
        }
    } else if window.contains(char::is_whitespace) {
        return None;
    }
    let run_limit = rest.char_indices().nth(RUN_MAX_CHARS)?.0;
    // The last grapheme boundary within the run's limit, which may be the limit itself.
    let starts = rest.grapheme_indices(true).map(|(at, _)| at).chain([rest.len()]);
    let cut = starts.take_while(|at| *at <= run_limit).filter(|at| *at > 0).last().unwrap_or(run_limit);
    Some((cut, cut))
}

/// What a folded bubble shows of its message, or `None` when the bubble shows it whole.
pub fn folded<'a>(message: &'a ChatMessage, context: &RowContext) -> Option<&'a str> {
    if message.deleted || message.unreadable || context.expanded.borrow().contains(&message.id) {
        return None;
    }
    preview(&message.text)
}

/// What a screen reader says for a folded message: what the bubble shows, then its link.
pub fn spoken_fold(head: &str) -> String {
    format!("{}… {}", rich_text::plain(head), tr("Read more"))
}

/// The labels of a message's text: one folded label with a Read more link when it is long and
/// the person has not opened it yet, the blocks of the whole text otherwise.
pub fn labels(message: &ChatMessage, context: &Rc<RowContext>, mentions: &[Mention]) -> Vec<gtk::Label> {
    let Some(head) = folded(message, context) else {
        return blocks(&message.text)
            .into_iter()
            .map(|block| {
                let label = text_label();
                label.set_markup(&rich_text::markup(block, mentions));
                label
            })
            .collect();
    };
    // The link's words stay together on one line.
    let words = tr("Read more").replace(' ', "\u{a0}");
    let link = format!("<a href=\"{READ_MORE_HREF}\">{}</a>", markup_escape_text(&words));
    let label = text_label();
    label.set_markup(&format!("{}… {link}", rich_text::markup(head, mentions)));
    let (context, id) = (context.clone(), message.id.clone());
    label.connect_activate_link(move |_, uri| {
        if uri != READ_MORE_HREF {
            return glib::Propagation::Proceed;
        }
        context.expanded.borrow_mut().insert(id.clone());
        context.emit(RowEvent::Unfold(id.clone()));
        glib::Propagation::Stop
    });
    vec![label]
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

    #[test]
    fn blocks_stack_back_into_the_whole_text() {
        let unbroken = "e".repeat(16_000);
        let pieces = blocks(&unbroken);
        assert_eq!(pieces.len(), 32);
        assert!(pieces.iter().all(|piece| piece.chars().count() <= RUN_MAX_CHARS));
        assert_eq!(pieces.concat(), unbroken);
        let words = "lorem ipsum ".repeat(1_400);
        let pieces = blocks(&words);
        assert!(pieces.iter().all(|piece| piece.chars().count() <= BLOCK_MAX_CHARS && piece.ends_with(' ')));
        assert_eq!(pieces.concat(), words);
        let lines = "a line of text\n".repeat(200);
        assert_eq!(blocks(&lines).join("\n"), lines);
        assert_eq!(blocks("short"), vec!["short"]);
        let spaced = format!("{} end", "w".repeat(900));
        assert_eq!(blocks(&spaced), vec![spaced.as_str()]);
    }

    #[test]
    fn a_block_keeps_a_grapheme_whole() {
        // A family emoji is one grapheme of seven characters.
        let family = "👨‍👩‍👧‍👦";
        let text = family.repeat(400);
        let pieces = blocks(&text);
        assert!(pieces.iter().all(|piece| piece.chars().count() % family.chars().count() == 0));
        assert_eq!(pieces.concat(), text);
    }
}
