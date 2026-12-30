use std::collections::HashMap;
use std::sync::LazyLock;

// Embed the menu, progress, and error translations in the DLL at build time.
macro_rules! language_packs {
    ($($language:literal),+ $(,)?) => {
        [$(($language, include_str!(concat!("../../src-explorer-extension/Locales/", $language, ".json")))),+]
    };
}

const PACKS: [(&str, &str); 11] = language_packs!(
    "en", "de", "es", "fr", "it", "ja", "pl", "ru", "uk", "vi", "zh-CN",
);

type Pack = HashMap<String, String>;
static LANGUAGES: LazyLock<HashMap<&str, Pack>> = LazyLock::new(|| {
    PACKS
        .into_iter()
        .map(|(language, json)| {
            (
                language,
                serde_json::from_str(json).expect("valid embedded locale"),
            )
        })
        .collect()
});

#[derive(Clone, Copy)]
pub(crate) struct Strings(&'static Pack);

impl Strings {
    pub(crate) fn for_language(language: Option<&str>) -> Self {
        let pack = language.and_then(|language| {
            PACKS
                .iter()
                .find(|(code, _)| code.eq_ignore_ascii_case(language))
        });
        Self(&LANGUAGES[pack.map_or("en", |(code, _)| *code)])
    }

    pub(crate) fn get(&self, key: &str) -> &'static str {
        self.0.get(key).unwrap_or_else(|| &LANGUAGES["en"][key])
    }

    pub(crate) fn format(&self, key: &str, values: &[&str]) -> String {
        // Numbered placeholders let translations reorder the rule name and
        // counts. Substituted values stay literal, even if a rule name has braces.
        let mut result = String::new();
        let mut remainder = self.get(key);
        while let Some((before, after)) = remainder.split_once('{') {
            result.push_str(before);
            if let Some((index, rest)) = after.split_once('}')
                && let Some(value) = index
                    .parse::<usize>()
                    .ok()
                    .and_then(|index| values.get(index))
            {
                result.push_str(value);
                remainder = rest;
            } else {
                result.push('{');
                remainder = after;
            }
        }
        result.push_str(remainder);
        result
    }
}
