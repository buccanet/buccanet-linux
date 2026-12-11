//! Web addresses, email addresses and phone numbers in a message's text, as spans that link
//! somewhere. Punctuation that closes a sentence stays outside the link.

use linkify::{LinkFinder, LinkKind};

/// A span of the text that links somewhere, in byte offsets.
#[derive(Debug, PartialEq)]
pub struct Link {
    pub start: usize,
    pub end: usize,
    pub href: String,
}

/// The fewest and most digits a phone number holds, as E.164 counts them.
const PHONE_DIGITS: std::ops::RangeInclusive<usize> = 8..=15;

/// Every link in the text, in order.
pub fn find(text: &str) -> Vec<Link> {
    let mut found: Vec<Link> = LinkFinder::new()
        .links(text)
        .map(|link| {
            let href = match link.kind() {
                LinkKind::Email => format!("mailto:{}", link.as_str()),
                _ => link.as_str().to_string(),
            };
            Link { start: link.start(), end: link.end(), href }
        })
        .collect();
    let phones: Vec<Link> =
        phones(text).into_iter().filter(|phone| !found.iter().any(|link| phone.start < link.end && link.start < phone.end)).collect();
    found.extend(phones);
    found.sort_by_key(|link| link.start);
    found
}

/// Phone numbers: an international `+` or a national `0`, then digits in groups split by one
/// space, dot or hyphen, standing alone in the text.
fn phones(text: &str) -> Vec<Link> {
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let mut found = Vec::new();
    let mut index = 0;
    while index < chars.len() {
        match phone_at(text, &chars, index) {
            Some((link, next)) => {
                found.push(link);
                index = next;
            }
            None => index += 1,
        }
    }
    found
}

/// The phone number starting at `index`, and where scanning goes on after it.
fn phone_at(text: &str, chars: &[(usize, char)], index: usize) -> Option<(Link, usize)> {
    let (start, first) = chars[index];
    let glued = index > 0 && chars[index - 1].1.is_alphanumeric();
    let opens = first == '+' || first == '0';
    if glued || !opens || (index > 0 && matches!(chars[index - 1].1, '+' | '.' | '-')) {
        return None;
    }
    let mut cursor = index + usize::from(first == '+');
    let (mut digits, mut last_digit) = (0, None);
    while cursor < chars.len() {
        let current = chars[cursor].1;
        let separator_then_digit =
            matches!(current, ' ' | '.' | '-') && chars.get(cursor + 1).is_some_and(|(_, next)| next.is_ascii_digit());
        if current.is_ascii_digit() {
            digits += 1;
            last_digit = Some(cursor);
        } else if !(separator_then_digit && last_digit == Some(cursor - 1)) {
            break;
        }
        cursor += 1;
    }
    let last = last_digit?;
    let after = chars.get(last + 1).map(|(_, next)| *next);
    if !PHONE_DIGITS.contains(&digits) || after.is_some_and(char::is_alphanumeric) {
        return None;
    }
    let end = chars.get(last + 1).map_or(text.len(), |(offset, _)| *offset);
    let dialled: String = text[start..end].chars().filter(|c| c.is_ascii_digit() || *c == '+').collect();
    Some((Link { start, end, href: format!("tel:{dialled}") }, last + 1))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn linked(text: &str) -> Vec<(&str, String)> {
        find(text).into_iter().map(|link| (&text[link.start..link.end], link.href)).collect()
    }

    #[test]
    fn a_web_address_links_without_the_closing_punctuation() {
        assert_eq!(linked("See https://buccanet.chat/join."), [("https://buccanet.chat/join", "https://buccanet.chat/join".into())]);
    }

    #[test]
    fn an_address_in_parentheses_keeps_its_own_parentheses_only() {
        let text = "(https://en.wikipedia.org/wiki/Rust_(language))";
        assert_eq!(linked(text)[0].0, "https://en.wikipedia.org/wiki/Rust_(language)");
    }

    #[test]
    fn an_email_address_opens_the_mail_app() {
        assert_eq!(linked("Write to ilan@example.org!"), [("ilan@example.org", "mailto:ilan@example.org".into())]);
    }

    #[test]
    fn phone_numbers_link_with_their_separators_and_dial_digits() {
        assert_eq!(linked("Call 06 12 34 56 78, thanks"), [("06 12 34 56 78", "tel:0612345678".into())]);
        assert_eq!(linked("+33 6.12.34.56.78."), [("+33 6.12.34.56.78", "tel:+33612345678".into())]);
    }

    #[test]
    fn dates_versions_and_short_numbers_stay_text() {
        for text in ["On 2026-12-11", "version 0.2.0", "code 0612", "id a0612345678"] {
            assert!(find(text).is_empty(), "{text}");
        }
    }
}
