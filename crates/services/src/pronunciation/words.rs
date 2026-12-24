//! Stage 2: the user's word list.

use std::collections::BTreeMap;

use regex::Regex;

/// Replaces every whole word of the list by its spoken form. An entry in small letters counts in any case, another one only as it is written.
pub fn with_words(text: &str, words: &BTreeMap<String, String>) -> String {
    let mut written: Vec<&String> = words.keys().filter(|word| !word.is_empty()).collect();
    if written.is_empty() {
        return text.into();
    }
    // The longest first, so "GPT-5" wins over "GPT".
    written.sort_by_key(|word| std::cmp::Reverse(word.len()));
    let alternatives: Vec<String> = written
        .iter()
        .map(|word| format!("({})", entry_pattern(word)))
        .collect();
    let Ok(pattern) = Regex::new(&alternatives.join("|")) else {
        return text.into();
    };

    let mut result = String::new();
    let mut done = 0;
    let mut from = 0;
    while let Some(found) = pattern.captures_at(text, from) {
        let place = found.get(0).unwrap();
        let entry = (1..found.len()).find(|&i| found.get(i).is_some()).unwrap();
        let part_of_a_word = text[..place.start()].ends_with(char::is_alphanumeric)
            || text[place.end()..].starts_with(char::is_alphanumeric);
        if part_of_a_word {
            from = place.start() + text[place.start()..].chars().next().unwrap().len_utf8();
            continue;
        }
        result.push_str(&text[done..place.start()]);
        result.push_str(&words[written[entry - 1]]);
        done = place.end();
        from = done;
    }
    result + &text[done..]
}

fn entry_pattern(word: &str) -> String {
    let any_case = if word.chars().any(char::is_uppercase) {
        ""
    } else {
        "(?i)"
    };
    format!("{any_case}{}", regex::escape(word))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whole_words_get_their_spoken_form() {
        let list = [
            ("nginx", "engine X"),
            ("GIF", "jiff"),
            ("GPT", "G P T"),
            ("GPT-5", "G P T five"),
            ("c++", "C plus plus"),
        ];
        let words = list
            .into_iter()
            .map(|(a, b)| (a.to_string(), b.to_string()))
            .collect();
        let table = [
            ("Nginx and nginx-module", "engine X and engine X-module"),
            ("A GIF is a gif", "A jiff is a gif"),
            ("GPT-5, GPT and ChatGPT", "G P T five, G P T and ChatGPT"),
            ("C++!", "C plus plus!"),
            ("GIFs stay, a GIF goes", "GIFs stay, a jiff goes"),
        ];
        for (written, spoken) in table {
            assert_eq!(with_words(written, &words), spoken, "{written}");
        }
        assert_eq!(with_words("GIF", &BTreeMap::new()), "GIF");
    }
}
