//! Message text as Pango markup, written the same way on every platform: `*bold*`, `_italic_`,
//! `~strike~` and `` `code` ``, mentions as names that open the member, and links. A marker
//! formats only when it hugs a word on both ends of one line, so `2 * 3 * 4` stays as typed.

use gtk::glib::markup_escape_text;

use super::links;

/// A name to highlight in the text, written `@name`, and where a tap on it leads.
pub struct Mention {
    pub name: String,
    pub href: String,
}

/// Where a tap on `@all` or `@everyone` leads: the room's people.
pub const EVERYONE_HREF: &str = "buccanet-everyone:";
/// The prefix of a link that opens a member: the device id follows.
pub const MEMBER_HREF: &str = "buccanet-member:";

/// A span drawn as one piece, which no style marker cuts through.
#[derive(Debug)]
struct Atom {
    start: usize,
    end: usize,
    kind: AtomKind,
}

#[derive(Debug)]
enum AtomKind {
    /// The text between the backticks, which are left out.
    Code,
    Link(String),
    Mention(String),
}

/// A pair of style markers, by the byte offset of each marker.
#[derive(Debug, Clone, Copy)]
struct Style {
    open: usize,
    close: usize,
    tag: &'static str,
}

pub fn markup(text: &str, mentions: &[Mention]) -> String {
    let atoms = atoms(text, mentions);
    let styles = styles(text, &atoms);
    render(text, &atoms, &styles)
}

/// The text as it reads without its markers, for previews, quotes and notifications.
pub fn plain(text: &str) -> String {
    let atoms = code_spans(text);
    let styles = styles(text, &atoms);
    let dropped = |at: usize| {
        styles.iter().any(|style| style.open == at || style.close == at) || atoms.iter().any(|atom| atom.start == at || atom.end == at + 1)
    };
    text.char_indices().filter(|(at, _)| !dropped(*at)).map(|(_, c)| c).collect()
}

/// Code first, then links and mentions where no code is.
fn atoms(text: &str, mentions: &[Mention]) -> Vec<Atom> {
    let mut atoms = code_spans(text);
    let found = links::find(text).into_iter().map(|link| Atom { start: link.start, end: link.end, kind: AtomKind::Link(link.href) });
    for atom in found.chain(mention_spans(text, mentions)) {
        if !atoms.iter().any(|taken| atom.start < taken.end && taken.start < atom.end) {
            atoms.push(atom);
        }
    }
    atoms.sort_by_key(|atom| atom.start);
    atoms
}

fn code_spans(text: &str) -> Vec<Atom> {
    let mut spans = Vec::new();
    let mut from = 0;
    while let Some(open) = text[from..].find('`').map(|at| at + from) {
        let line_end = text[open + 1..].find('\n').map_or(text.len(), |at| at + open + 1);
        match text[open + 1..line_end].find('`').map(|at| at + open + 1) {
            Some(close) if close > open + 1 => {
                spans.push(Atom { start: open, end: close + 1, kind: AtomKind::Code });
                from = close + 1;
            }
            _ => from = open + 1,
        }
    }
    spans
}

fn mention_spans(text: &str, mentions: &[Mention]) -> Vec<Atom> {
    let mut spans = Vec::new();
    for mention in mentions {
        let needle: Vec<char> = format!("@{}", mention.name).to_lowercase().chars().collect();
        for (start, _) in text.match_indices('@') {
            if let Some(end) = matched_at(text, start, &needle) {
                spans.push(Atom { start, end, kind: AtomKind::Mention(mention.href.clone()) });
            }
        }
    }
    spans
}

/// Where `needle`, already lowercase, ends when the text holds it at `start`, as a whole word.
fn matched_at(text: &str, start: usize, needle: &[char]) -> Option<usize> {
    let mut chars = text[start..].char_indices();
    for expected in needle {
        let (_, actual) = chars.next()?;
        if actual.to_lowercase().next() != Some(*expected) {
            return None;
        }
    }
    let end = chars.next().map_or(text.len(), |(offset, next)| if next.is_alphanumeric() { usize::MAX } else { start + offset });
    (end != usize::MAX).then_some(end)
}

fn inside(atoms: &[Atom], at: usize) -> Option<&Atom> {
    atoms.iter().find(|atom| atom.start <= at && at < atom.end)
}

fn tag_of(marker: char) -> Option<&'static str> {
    match marker {
        '*' => Some("b"),
        '_' => Some("i"),
        '~' => Some("s"),
        _ => None,
    }
}

/// Marker pairs that hug words on one line, never crossing each other or an atom.
fn styles(text: &str, atoms: &[Atom]) -> Vec<Style> {
    let mut accepted: Vec<Style> = Vec::new();
    for (open, marker) in text.char_indices() {
        let Some(tag) = tag_of(marker) else { continue };
        let used = accepted.iter().any(|style| style.open == open || style.close == open);
        if used || inside(atoms, open).is_some() || !opens(text, open, marker) {
            continue;
        }
        let Some(close) = closing(text, atoms, open, marker) else { continue };
        if !accepted.iter().any(|style| crosses(style, open, close)) {
            accepted.push(Style { open, close, tag });
        }
    }
    accepted
}

/// Two pairs cross when one holds exactly one marker of the other.
fn crosses(style: &Style, open: usize, close: usize) -> bool {
    let contains_open = style.open < open && open < style.close;
    let contains_close = style.open < close && close < style.close;
    contains_open != contains_close
}

fn opens(text: &str, at: usize, marker: char) -> bool {
    let before = text[..at].chars().next_back();
    let after = text[at + 1..].chars().next();
    before.is_none_or(|c| c.is_whitespace() || (c.is_ascii_punctuation() && c != marker))
        && after.is_some_and(|c| !c.is_whitespace() && c != marker)
}

fn closing(text: &str, atoms: &[Atom], open: usize, marker: char) -> Option<usize> {
    let mut at = open + 1;
    while at < text.len() {
        if let Some(atom) = inside(atoms, at) {
            at = atom.end;
            continue;
        }
        let current = text[at..].chars().next()?;
        if current == '\n' {
            return None;
        }
        if current == marker && at > open + 1 && closes(text, at) {
            return Some(at);
        }
        at += current.len_utf8();
    }
    None
}

fn closes(text: &str, at: usize) -> bool {
    let before = text[..at].chars().next_back();
    let after = text[at + 1..].chars().next();
    before.is_some_and(|c| !c.is_whitespace()) && after.is_none_or(|c| !c.is_alphanumeric())
}

fn render(text: &str, atoms: &[Atom], styles: &[Style]) -> String {
    let mut out = String::with_capacity(text.len() + 32);
    let mut at = 0;
    while at < text.len() {
        if let Some(atom) = atoms.iter().find(|atom| atom.start == at) {
            out.push_str(&atom_markup(text, atom));
            at = atom.end;
        } else if let Some(style) = styles.iter().find(|style| style.open == at) {
            out.push_str(&format!("<{}>", style.tag));
            at += 1;
        } else if let Some(style) = styles.iter().find(|style| style.close == at) {
            out.push_str(&format!("</{}>", style.tag));
            at += 1;
        } else {
            let next = next_stop(text, atoms, styles, at);
            out.push_str(&markup_escape_text(&text[at..next]));
            at = next;
        }
    }
    out
}

fn next_stop(text: &str, atoms: &[Atom], styles: &[Style], at: usize) -> usize {
    let starts = atoms.iter().map(|atom| atom.start);
    let markers = styles.iter().flat_map(|style| [style.open, style.close]);
    starts.chain(markers).filter(|stop| *stop > at).min().unwrap_or(text.len())
}

fn atom_markup(text: &str, atom: &Atom) -> String {
    let shown = |range: std::ops::Range<usize>| markup_escape_text(&text[range]).to_string();
    match &atom.kind {
        AtomKind::Code => format!("<tt>{}</tt>", shown(atom.start + 1..atom.end - 1)),
        AtomKind::Link(href) => format!("<a href=\"{}\">{}</a>", markup_escape_text(href), shown(atom.start..atom.end)),
        AtomKind::Mention(href) => format!("<a href=\"{}\"><b>{}</b></a>", markup_escape_text(href), shown(atom.start..atom.end)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn marked(text: &str) -> String {
        markup(text, &[])
    }

    #[test]
    fn markers_that_hug_words_format() {
        assert_eq!(marked("a *bold* _it_ ~gone~ `x*y*`"), "a <b>bold</b> <i>it</i> <s>gone</s> <tt>x*y*</tt>");
    }

    #[test]
    fn styles_nest_and_wrap_links() {
        assert_eq!(marked("*see _this_*"), "<b>see <i>this</i></b>");
        assert_eq!(marked("*read https://a.io/docs today*"), "<b>read <a href=\"https://a.io/docs\">https://a.io/docs</a> today</b>");
    }

    #[test]
    fn loose_markers_stay_as_typed() {
        for text in ["2 * 3 * 4", "snake_case_name", "*open", "* not *", "**", "a*b*c"] {
            assert_eq!(plain(text), markup_escape_text(text).to_string(), "{text}");
        }
    }

    #[test]
    fn plain_text_drops_only_the_markers_that_format() {
        assert_eq!(plain("~old~ *new* `x` 2 * 3"), "old new x 2 * 3");
    }

    #[test]
    fn a_style_never_spans_two_lines() {
        assert_eq!(marked("*one\ntwo*"), "*one\ntwo*");
    }

    #[test]
    fn mentions_link_to_the_member_whatever_the_case() {
        let mentions = [Mention { name: "Ada Lovelace".into(), href: format!("{MEMBER_HREF}d1") }];
        assert_eq!(markup("hi @ada lovelace!", &mentions), "hi <a href=\"buccanet-member:d1\"><b>@ada lovelace</b></a>!");
        assert_eq!(markup("@Ada Lovelacex", &mentions), "@Ada Lovelacex");
    }

    #[test]
    fn web_addresses_and_text_are_escaped() {
        assert_eq!(marked("See https://buccanet.chat/join."), "See <a href=\"https://buccanet.chat/join\">https://buccanet.chat/join</a>.");
        assert_eq!(marked("<b>&</b>"), "&lt;b&gt;&amp;&lt;/b&gt;");
    }
}
