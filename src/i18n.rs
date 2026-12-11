//! Every string the person reads goes through gettext, in the `buccanet-linux` domain. The
//! English text is the message id; `po/` holds the other languages. Slots in a sentence are
//! named, as `{name}`, so a translation can move them.

use gettextrs::{LocaleCategory, bind_textdomain_codeset, bindtextdomain, gettext, ngettext, setlocale, textdomain};

const DOMAIN: &str = "buccanet-linux";

/// Where the compiled catalogues are installed; a build may point elsewhere.
const LOCALE_DIR: &str = match option_env!("BUCCANET_LOCALE_DIR") {
    Some(dir) => dir,
    None => "/usr/share/locale",
};

/// Follows the person's language settings. Called once, before any other thread exists.
pub fn init() {
    // SAFETY: `main` calls this first, before the tokio runtime or GTK start any thread.
    unsafe {
        setlocale(LocaleCategory::LcAll, "");
    }
    let bound = bindtextdomain(DOMAIN, LOCALE_DIR).and_then(|_| bind_textdomain_codeset(DOMAIN, "UTF-8")).and_then(|_| textdomain(DOMAIN));
    if let Err(error) = bound {
        eprintln!("buccanet: translations unavailable: {error}");
    }
}

/// A sentence in the person's language.
pub fn tr(text: &str) -> String {
    gettext(text)
}

/// A sentence in the person's language with its slots filled.
pub fn tr_f(text: &str, slots: &[(&str, &str)]) -> String {
    fill(gettext(text), slots)
}

/// A sentence that depends on a count, in the plural form the language asks for; `{count}`
/// holds the number.
pub fn ntr_f(one: &str, many: &str, count: u32, slots: &[(&str, &str)]) -> String {
    let count_text = count.to_string();
    let filled = fill(ngettext(one, many, count), slots);
    fill(filled, &[("count", &count_text)])
}

fn fill(mut text: String, slots: &[(&str, &str)]) -> String {
    for (name, value) in slots {
        text = text.replace(&format!("{{{name}}}"), value);
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slots_are_filled_by_name_in_any_order() {
        let text = fill("{b} then {a}".to_string(), &[("a", "first"), ("b", "second")]);
        assert_eq!(text, "second then first");
    }

    #[test]
    fn a_count_fills_its_slot() {
        const ONE: &str = "{count} member";
        const MANY: &str = "{count} members";
        assert_eq!(ntr_f(ONE, MANY, 3, &[]), "3 members");
        assert_eq!(ntr_f(ONE, MANY, 1, &[]), "1 member");
    }
}
