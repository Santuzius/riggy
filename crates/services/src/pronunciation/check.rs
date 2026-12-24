//! Stage 5: nothing the voice stumbles over reaches the speech server.

use std::sync::LazyLock;

use regex::{Captures, Regex};
use riggy_domain::language::Language;

use super::numbers::digits;
use super::tongue::Tongue;

/// The text without characters that are not spoken, and with every digit left over as a word.
pub fn checked(text: &str, language: Language) -> String {
    static DIGITS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[0-9]+").unwrap());
    static EAST_ASIAN: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r"[\p{Han}\p{Hiragana}\p{Katakana}\p{Hangul}\u{3000}-\u{303F}\u{FF00}-\u{FFEF}]+",
        )
        .unwrap()
    });
    static SIGNS: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"[*_#|<>{}\[\]\\^~`=•·\p{Cc}\p{Co}\p{So}]+").unwrap());
    static SPACE_BEFORE_MARK: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\s+([.,;:!?…])").unwrap());

    let east_asian = matches!(
        language,
        Language::Chinese | Language::Japanese | Language::Korean
    );
    let mut text = text.to_owned();
    if !east_asian {
        text = EAST_ASIAN.replace_all(&text, " ").into();
    }
    if let Some(tongue) = Tongue::of(language) {
        text = DIGITS
            .replace_all(&text, |found: &Captures| {
                format!(" {} ", digits(&found[0], tongue))
            })
            .into();
    }
    text = SIGNS.replace_all(&text, " ").into();
    text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    text = SPACE_BEFORE_MARK.replace_all(&text, "$1").into();
    if text.chars().any(char::is_alphanumeric) {
        text
    } else {
        String::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_digit_and_no_foreign_character_is_left() {
        let table = [
            (Language::English, "Room 42b", "Room four two b"),
            (Language::German, "Raum 42 .", "Raum vier zwei."),
            (Language::English, "Hello 世界 [there]", "Hello there"),
            (Language::Chinese, "你好 3", "你好 3"),
            (Language::English, "…!", ""),
        ];
        for (language, written, spoken) in table {
            assert_eq!(checked(written, language), spoken, "{written}");
        }
    }
}
