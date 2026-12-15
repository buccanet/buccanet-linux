//! A long message folds to its first stretch, as WhatsApp does: about 30 lines or 2,000
//! characters, whichever comes first, then a Read more link that opens it in place. An opened
//! message lays out in consecutive blocks, one label each, cut at its own line breaks and inside
//! runs with no line break opportunity: Pango shapes the rest of such a run again for every
//! line it breaks, and 16,000 characters with no space took half a second at each resize.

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
/// The most characters the lines joined in one block of an opened message hold.
const BLOCK_MAX_CHARS: usize = 1000;
/// The longest run with no line break opportunity a block holds.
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

/// The text in consecutive blocks that read as the whole text once stacked. Lines join into
/// blocks of up to `BLOCK_MAX_CHARS`, which end only at the text's own line breaks, the next
/// block's start standing for the break; a longer line is a block of its own. A run with no
/// line break opportunity longer than `RUN_MAX_CHARS`, where Pango works hardest, is cut between
/// two graphemes every `RUN_MAX_CHARS`.
pub fn blocks(text: &str) -> Vec<&str> {
    if text.chars().nth(RUN_MAX_CHARS).is_none() {
        return vec![text];
    }
    let mut blocks = Vec::new();
    let (mut start, mut held) = (0, 0);
    let mut line_start = 0;
    for line in text.split('\n') {
        let length = line.chars().count();
        if held > 0 && held + length > BLOCK_MAX_CHARS {
            blocks.push(&text[start..line_start - 1]);
            (start, held) = (line_start, 0);
        }
        held += length + 1;
        for cut in run_cuts(line) {
            blocks.push(&text[start..line_start + cut]);
            (start, held) = (line_start + cut, line[cut..].chars().count() + 1);
        }
        line_start += line.len() + 1;
    }
    blocks.push(&text[start..]);
    blocks
}

/// Where a line is cut inside its runs with no line break opportunity, by byte offset.
fn run_cuts(line: &str) -> Vec<usize> {
    let mut cuts = Vec::new();
    let mut run_start = 0;
    for (at, _) in unicode_linebreak::linebreaks(line) {
        let run = &line[run_start..at];
        if run.chars().nth(RUN_MAX_CHARS).is_some() {
            let mut since = 0;
            for (offset, grapheme) in run.grapheme_indices(true) {
                let count = grapheme.chars().count();
                if since > 0 && since + count > RUN_MAX_CHARS {
                    cuts.push(run_start + offset);
                    since = 0;
                }
                since += count;
            }
        }
        run_start = at;
    }
    cuts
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

    /// The blocks put back together: each follows the one before directly, after a cut in a
    /// run, or after a line break of the text.
    fn rebuilt(text: &str, pieces: &[&str]) -> String {
        let mut out = String::new();
        let mut end = 0;
        for piece in pieces {
            let at = piece.as_ptr() as usize - text.as_ptr() as usize;
            out.push_str(&text[end..at]);
            assert!(text[end..at].is_empty() || &text[end..at] == "\n", "only a line break between blocks");
            out.push_str(piece);
            end = at + piece.len();
        }
        out
    }

    #[test]
    fn blocks_stack_back_into_the_whole_text() {
        let unbroken = "e".repeat(16_000);
        let pieces = blocks(&unbroken);
        assert_eq!(pieces.len(), 32);
        assert_eq!(rebuilt(&unbroken, &pieces), unbroken);
        let words = "lorem ipsum ".repeat(1_400);
        assert_eq!(blocks(&words), vec![words.as_str()]);
        let lines = "a line of text\n".repeat(200);
        let pieces = blocks(&lines);
        assert!(pieces.len() > 1 && pieces.iter().all(|piece| piece.chars().count() <= BLOCK_MAX_CHARS));
        assert_eq!(rebuilt(&lines, &pieces), lines);
        assert_eq!(blocks("short"), vec!["short"]);
        let mixed = format!("see {} then words", "f".repeat(1_200));
        let pieces = blocks(&mixed);
        assert_eq!(pieces.len(), 3);
        assert_eq!(rebuilt(&mixed, &pieces), mixed);
    }

    #[test]
    fn a_block_keeps_a_grapheme_whole() {
        // A letter with a combining accent is one grapheme of two characters, with no line
        // break opportunity between two of them.
        let accented = "e\u{301}";
        let text = accented.repeat(1_400);
        let pieces = blocks(&text);
        assert!(pieces.len() > 1 && pieces.iter().all(|piece| piece.chars().count().is_multiple_of(2)));
        assert_eq!(rebuilt(&text, &pieces), text);
        // Emoji may break between any two, so they need no cut.
        assert_eq!(blocks(&"👨‍👩‍👧‍👦".repeat(400)).len(), 1);
    }
}
