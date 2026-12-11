//! A search hit's text as Pango markup with the matching words in bold. The SDK gives the
//! matches in UTF-16 code units; a long text starts a little before its first match.

use gtk::glib::markup_escape_text;

use buccanet_sdk::TextRange;

/// Characters kept before the first match when the text is cut.
const LEAD_CHARS: usize = 24;

/// Byte offsets of each UTF-16 offset of `text`, with one past the end.
fn byte_offsets(text: &str) -> Vec<(u32, usize)> {
    let mut offsets = Vec::with_capacity(text.len() + 1);
    let mut units = 0u32;
    for (byte, c) in text.char_indices() {
        offsets.push((units, byte));
        units += c.len_utf16() as u32;
    }
    offsets.push((units, text.len()));
    offsets
}

fn byte_at(offsets: &[(u32, usize)], unit: u32) -> usize {
    offsets.iter().find(|(at, _)| *at >= unit).map_or_else(|| offsets.last().map_or(0, |(_, byte)| *byte), |(_, byte)| *byte)
}

/// The text on one line with its matches in bold, from shortly before the first match.
pub fn markup(text: &str, ranges: &[TextRange]) -> String {
    let offsets = byte_offsets(text);
    let mut spans: Vec<(usize, usize)> =
        ranges.iter().map(|range| (byte_at(&offsets, range.start), byte_at(&offsets, range.end))).collect();
    spans.sort();
    let start = spans.first().map_or(0, |(first, _)| lead_start(text, *first));
    let mut out = String::new();
    if start > 0 {
        out.push('…');
    }
    let mut at = start;
    for (from, to) in spans.into_iter().filter(|(from, _)| *from >= start) {
        if from < at {
            continue;
        }
        out.push_str(&markup_escape_text(&text[at..from]));
        out.push_str(&format!("<b>{}</b>", markup_escape_text(&text[from..to])));
        at = to;
    }
    out.push_str(&markup_escape_text(&text[at..]));
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Where a cut text starts: `LEAD_CHARS` before the first match, at a word when one is near.
fn lead_start(text: &str, first: usize) -> usize {
    let before: Vec<(usize, char)> = text[..first].char_indices().collect();
    if before.len() <= LEAD_CHARS {
        return 0;
    }
    let cut = before[before.len() - LEAD_CHARS].0;
    text[cut..first].find(' ').map_or(cut, |space| cut + space + 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn range(start: u32, end: u32) -> TextRange {
        TextRange { start, end }
    }

    #[test]
    fn matches_are_bold_and_text_is_escaped() {
        assert_eq!(markup("Fuel & oxygen", &[range(0, 4)]), "<b>Fuel</b> &amp; oxygen");
    }

    #[test]
    fn utf16_offsets_land_on_the_right_characters() {
        // The emoji takes two UTF-16 units and four bytes.
        assert_eq!(markup("🚀 café crème", &[range(3, 7)]), "🚀 <b>café</b> crème");
    }

    #[test]
    fn a_long_text_starts_near_its_first_match() {
        let text = "one two three four five six seven eight nine ten launch";
        let start = text.find("launch").expect("the word") as u32;
        let shown = markup(text, &[range(start, start + 6)]);
        assert!(shown.starts_with('…') && shown.ends_with("<b>launch</b>"), "{shown}");
    }
}
