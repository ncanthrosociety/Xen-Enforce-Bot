//! The six translation files and how texts are looked up.

use std::collections::BTreeSet;

use xeb::i18n::{Language, Translations};

const CODES: [&str; 6] = ["de", "en", "fr", "fu", "ru", "uk"];

fn placeholders(text: &str) -> BTreeSet<String> {
    (0..10)
        .map(|n| format!("{{{n}}}"))
        .filter(|p| text.contains(p.as_str()))
        .collect()
}

#[test]
fn all_six_languages_are_built_in() {
    let all = Translations::built_in();
    assert_eq!(all.codes(), CODES);
    for code in CODES {
        assert!(all.supports(code));
    }
    assert!(!all.supports("xx"));
    assert!(!all.supports("EN"));
    assert_eq!(all.language("de").authors, "@Ninoeri");
    assert_eq!(all.language("en").version, "1.1");
    assert_eq!(all.language("xx").code, "en");
}

#[test]
fn no_file_has_damaged_characters() {
    let all = Translations::built_in();
    for code in CODES {
        for (key, text) in all.language(code).entries() {
            assert!(!text.contains('\u{fffd}'), "{code} {key}: {text}");
        }
    }
}

/// A translation that drops a placeholder loses a name, a time or the verification link.
#[test]
fn every_translated_text_has_the_same_placeholders_as_english() {
    let all = Translations::built_in();
    let english: &Language = all.language("en");
    let mut wrong = Vec::new();
    for code in CODES {
        for (key, text) in all.language(code).entries() {
            if let Some(original) = english.get(key)
                && placeholders(original) != placeholders(text)
            {
                wrong.push(format!("{code} {key}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:?}");
}

#[test]
fn the_default_welcome_carries_name_minutes_and_link_in_every_language() {
    let all = Translations::built_in();
    for code in CODES {
        let welcome = all.text(
            code,
            "captcha/userWelcome",
            &["@alice", "17", "https://x.test/?actid=abc"],
        );
        for part in ["@alice", "17", "https://x.test/?actid=abc"] {
            assert!(welcome.contains(part), "{code}: {welcome}");
        }
    }
}

#[test]
fn text_is_taken_from_the_language_with_new_lines() {
    let all = Translations::built_in();
    assert_eq!(
        all.text("en", "config/kicktimeChanged", &["5"]),
        "Successfully changed the verification time to 5 minutes."
    );
    assert_eq!(all.text("de", "basic/words/manual", &[]), "Anleitung");
    let welcome = all.text("en", "captcha/userWelcome", &["a", "1", "u"]);
    assert!(welcome.contains("chat!\n\nPlease"), "{welcome}");
    assert!(!welcome.contains("\\n"), "{welcome}");
}

#[test]
fn a_missing_key_or_language_falls_back_to_english() {
    let all = Translations::built_in();
    let english = all.text("en", "config/featureEnabled", &["x"]);
    // German has no such text.
    assert!(all.language("de").get("config/featureEnabled").is_none());
    assert_eq!(all.text("de", "config/featureEnabled", &["x"]), english);
    assert_eq!(all.text("xx", "config/featureEnabled", &["x"]), english);
    assert_eq!(all.text("", "config/featureEnabled", &["x"]), english);
}

#[test]
fn a_key_missing_everywhere_says_so_as_today() {
    let all = Translations::built_in();
    assert_eq!(
        all.text("fr", "no/such/key", &["x"]),
        "[!] no/such/key not found in language [fr] or in [en]. Please notify the developer!"
    );
}

#[test]
fn what_is_filled_in_is_never_filled_again() {
    let all = Translations::built_in();
    let welcome = all.text("en", "captcha/userWelcome", &["{2} {1}", "5", "LINK"]);
    assert!(welcome.starts_with("Welcome {2} {1}, to"), "{welcome}");
    // A placeholder with nothing to fill it stays as it is.
    let short = all.text("en", "config/success", &["only"]);
    assert_eq!(short, "Successfully changed only to {1}");
}
