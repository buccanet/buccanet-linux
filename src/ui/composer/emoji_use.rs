//! The emoji the person uses, ranked by how often and how lately: each use adds one to a score
//! that halves every week without use. Kept on this computer, each emoji with the skin tone
//! chosen, since the whole grapheme is the key.

use std::collections::HashMap;
use std::path::PathBuf;

use gtk::glib;
use serde::{Deserialize, Serialize};
use unicode_segmentation::UnicodeSegmentation;

/// A score loses half its weight in this many milliseconds without use: a week.
const HALF_LIFE_MS: f64 = 7.0 * 24.0 * 3_600_000.0;
/// How many emoji the frequent row offers.
pub const SHOWN: usize = 16;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Use {
    score: f64,
    last_ms: u64,
}

/// A score as it stands at `now_ms`.
fn decayed(using: Use, now_ms: u64) -> f64 {
    let age = now_ms.saturating_sub(using.last_ms) as f64;
    using.score * 0.5_f64.powf(age / HALF_LIFE_MS)
}

/// Counts one use of `emoji` at `now_ms`.
pub fn record(uses: &mut HashMap<String, Use>, emoji: &str, now_ms: u64) {
    let held = uses.get(emoji).map_or(0.0, |using| decayed(*using, now_ms));
    uses.insert(emoji.to_string(), Use { score: held + 1.0, last_ms: now_ms });
}

/// The emoji most used lately, first the highest score, then the latest used.
pub fn ranked(uses: &HashMap<String, Use>, now_ms: u64) -> Vec<String> {
    let mut all: Vec<(&String, f64, u64)> = uses.iter().map(|(emoji, using)| (emoji, decayed(*using, now_ms), using.last_ms)).collect();
    all.sort_by(|a, b| b.1.total_cmp(&a.1).then(b.2.cmp(&a.2)));
    all.into_iter().take(SHOWN).map(|(emoji, _, _)| emoji.clone()).collect()
}

/// The emoji of a text, whole graphemes: flags, families and skin tones stay one.
pub fn emoji_in(text: &str) -> Vec<&str> {
    text.graphemes(true).filter(|grapheme| is_emoji(grapheme)).collect()
}

fn is_emoji(grapheme: &str) -> bool {
    let Some(first) = grapheme.chars().next() else { return false };
    let code = u32::from(first);
    code >= 0x1F000 || (0x2600..=0x27BF).contains(&code) || (0x2B00..=0x2BFF).contains(&code) || grapheme.contains('\u{FE0F}')
}

fn path() -> PathBuf {
    glib::user_config_dir().join("buccanet").join("emoji.json")
}

pub fn load() -> HashMap<String, Use> {
    std::fs::read(path()).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default()
}

/// Counts the emoji of a text sent, or of a reaction.
pub fn note(text: &str) {
    let found = emoji_in(text);
    if found.is_empty() {
        return;
    }
    let now = crate::ui::format::now_ms();
    let mut uses = load();
    for emoji in found {
        record(&mut uses, emoji, now);
    }
    let path = path();
    if let (Some(folder), Ok(bytes)) = (path.parent(), serde_json::to_vec(&uses))
        && std::fs::create_dir_all(folder).is_ok()
    {
        let _ = std::fs::write(path, bytes);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: u64 = 24 * 3_600_000;

    #[test]
    fn often_and_lately_used_come_first() {
        let mut uses = HashMap::new();
        for day in 0..5 {
            record(&mut uses, "👍", day * DAY);
        }
        record(&mut uses, "🎉", 30 * DAY);
        record(&mut uses, "🎉", 30 * DAY);
        record(&mut uses, "❤️", 30 * DAY);
        let now = 30 * DAY;
        assert_eq!(ranked(&uses, now), ["🎉", "❤️", "👍"]);
        assert_eq!(ranked(&uses, 4 * DAY)[0], "👍");
    }

    #[test]
    fn whole_graphemes_count_with_their_skin_tone() {
        assert_eq!(emoji_in("Hi 👍🏽 and 👨‍👩‍👧 in 🇫🇷!"), ["👍🏽", "👨‍👩‍👧", "🇫🇷"]);
        assert!(emoji_in("plain text").is_empty());
    }
}
