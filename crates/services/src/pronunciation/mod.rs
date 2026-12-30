//! What the speech server gets to read: the text of an agent, written out so that the voice cannot stumble over it. Each stage is a pure function from text to text.
//!
//! The stages for technical terms and numbers know English and German. In other languages the voice reads the numbers itself.

mod check;
mod numbers;
mod plain;
mod replace;
mod terms;
mod tongue;
mod words;

use std::collections::BTreeMap;

use riggy_domain::language::Language;

pub use words::with_defaults;

use tongue::Tongue;

/// `text` as it is spoken; empty if nothing in it can be spoken. `words` is the word list in this language.
pub fn spoken_text(text: &str, language: Language, words: &BTreeMap<String, String>) -> String {
    let text = plain::plain_text(text);
    let text = words::with_words(&text, words);
    let text = match Tongue::of(language) {
        Some(tongue) => numbers::with_numbers(&terms::with_terms(&text, tongue), tongue),
        None => text,
    };
    check::checked(&text, language)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Sentences as agents write them, through all stages.
    #[test]
    fn whole_sentences() {
        let words = BTreeMap::from([("nginx".to_string(), "engine X".to_string())]);
        let table = [
            (
                Language::English,
                "**Done!** ✅ `riggy-mcp` v1.0 is in [the docs](https://example.org/a).",
                "Done! riggy-mcp version one point zero is in the docs.",
            ),
            (
                Language::English,
                "Nginx answers with HTTP 404 after 30 ms 🚀",
                "engine X answers with HTTP four zero four after thirty milliseconds.",
            ),
            (
                Language::German,
                "Schritt 4.2 ist fertig: 1.260 MB in `src/main.rs`, 2x schneller.",
                "Schritt vier Punkt zwei ist fertig: eintausend zweihundertsechzig Megabyte in main Punkt R S, zweimal schneller.",
            ),
            (
                Language::German,
                "Es gibt 1 Fehler und 3 Warnungen.",
                "Es gibt ein Fehler und drei Warnungen.",
            ),
            (
                Language::French,
                "Il y a 3 erreurs 你好 🙂",
                "Il y a 3 erreurs.",
            ),
            (Language::English, "```\ncargo test\n```", ""),
        ];
        for (language, written, spoken) in table {
            assert_eq!(spoken_text(written, language, &words), spoken, "{written}");
        }
    }
}
