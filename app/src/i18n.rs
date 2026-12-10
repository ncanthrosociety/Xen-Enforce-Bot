//! The translations, built into the program from the `.ql` files in `app/languages`.
//!
//! A file starts with `CODE`, `AUTHOR` and `VERSION` lines (tab separated), up to a line
//! starting `*`. After it each `key|text` line is one text, with `\n` for a new line and
//! `{0}`, `{1}` … for what is filled in.

use std::collections::BTreeMap;
use std::sync::LazyLock;

const FILES: [&str; 6] = [
    include_str!("../languages/de-de.ql"),
    include_str!("../languages/en-us.ql"),
    include_str!("../languages/fr-fr.ql"),
    include_str!("../languages/fu-rry.ql"),
    include_str!("../languages/ru-ru.ql"),
    include_str!("../languages/uk-ua.ql"),
];
const ENGLISH: &str = "en";

static BUILT_IN: LazyLock<Translations> = LazyLock::new(|| {
    let languages: BTreeMap<String, Language> = FILES
        .iter()
        .map(|file| Language::read(file))
        .map(|language| (language.code.clone(), language))
        .collect();
    let english = languages.get(ENGLISH).cloned().unwrap_or_default();
    Translations { languages, english }
});

#[derive(Debug, Clone, Default)]
pub struct Language {
    pub code: String,
    pub authors: String,
    pub version: String,
    texts: BTreeMap<String, String>,
}

impl Language {
    fn read(file: &str) -> Self {
        let mut language = Language::default();
        let mut lines = file.lines();
        for line in lines.by_ref() {
            if line.starts_with('*') {
                break;
            }
            match line.split_once('\t') {
                Some(("CODE", value)) => language.code = value.to_string(),
                Some(("AUTHOR", value)) => language.authors = value.to_string(),
                Some(("VERSION", value)) => language.version = value.to_string(),
                _ => {}
            }
        }
        language.texts = lines
            .filter_map(|line| line.split_once('|'))
            .map(|(key, text)| (key.to_string(), text.replace("\\n", "\n")))
            .collect();
        language
    }

    /// The text as written, with its placeholders.
    pub fn get(&self, key: &str) -> Option<&str> {
        self.texts.get(key).map(String::as_str)
    }

    pub fn entries(&self) -> impl Iterator<Item = (&str, &str)> {
        self.texts.iter().map(|(k, v)| (k.as_str(), v.as_str()))
    }
}

pub struct Translations {
    languages: BTreeMap<String, Language>,
    english: Language,
}

impl Translations {
    pub fn built_in() -> &'static Translations {
        &BUILT_IN
    }

    /// The codes a group can choose, in order.
    pub fn codes(&self) -> Vec<&str> {
        self.languages.keys().map(String::as_str).collect()
    }

    pub fn supports(&self, code: &str) -> bool {
        self.languages.contains_key(code)
    }

    /// The language for a code; English for one there is none for.
    pub fn language(&self, code: &str) -> &Language {
        self.languages.get(code).unwrap_or(&self.english)
    }

    /// The text for `key` in the language, else in English, with `{n}` replaced by
    /// `args[n]`.
    pub fn text(&self, code: &str, key: &str, args: &[&str]) -> String {
        match self
            .language(code)
            .get(key)
            .or_else(|| self.english.get(key))
        {
            Some(template) => fill(template, args),
            None => format!(
                "[!] {key} not found in language [{code}] or in [en]. Please notify the developer!"
            ),
        }
    }
}

/// One pass over the template, so text filled in is not itself filled in. A placeholder
/// with no value stays as written.
fn fill(template: &str, args: &[&str]) -> String {
    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        rest = &rest[open..];
        let value = rest[1..].find('}').and_then(|close| {
            let index: usize = rest[1..=close].parse().ok()?;
            Some((args.get(index)?, close + 2))
        });
        match value {
            Some((value, used)) => {
                out.push_str(value);
                rest = &rest[used..];
            }
            None => {
                out.push('{');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}
