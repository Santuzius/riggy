//! Comparing a page with the Markdown version that the site offers of its own.

use std::sync::LazyLock;

use regex::Regex;

/// Share of the shown text the own version may lack.
const MAX_MISSING: f64 = 0.1;

static LINK_OR_ENTITY: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\]\([^)]*\)|&\w+;").unwrap());
static NON_WORD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[\W_]+").unwrap());
static LINK_AND_MARKS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\]\([^)]*\)|[\[*`]").unwrap());

/// The lines of the page that the website's own version lacks; none if they are too many to use it. Headings do not count, since pages add texts of links to them, nor do short lines such as "Copy".
pub fn missing_lines(own: &str, shown: &str) -> Option<Vec<String>> {
    let own_letters = letters(own);
    let mut total = 0;
    let mut missing: Vec<(usize, String)> = Vec::new();
    for line in shown.split('\n') {
        let line_letters = letters(line);
        let length = line_letters.chars().count();
        if length < 20 || line_letters.starts_with("rpnav") || line.starts_with('#') {
            continue;
        }
        total += length;
        if !own_letters.contains(&line_letters)
            && !own_letters.contains(first_chars(&line_letters, 40))
            && !own_letters.contains(last_chars(&line_letters, 40))
        {
            let cleaned = LINK_AND_MARKS.replace_all(line, "").trim().to_owned();
            missing.push((length, cleaned));
        }
    }
    if total == 0 {
        return None;
    }
    let missing_size: usize = missing.iter().map(|(size, _)| *size).sum();
    if missing_size as f64 > MAX_MISSING * total as f64 {
        return None;
    }
    Some(missing.into_iter().map(|(_, line)| line).collect())
}

/// Only letters and digits, without link targets and entities, so that the same sentence is equal in both versions whatever its markup.
pub(super) fn letters(text: &str) -> String {
    let without_links = LINK_OR_ENTITY.replace_all(text, "");
    let without_signs = NON_WORD.replace_all(&without_links, "");
    without_signs.to_lowercase()
}

fn first_chars(text: &str, limit: usize) -> &str {
    match text.char_indices().nth(limit) {
        Some((index, _)) => &text[..index],
        None => text,
    }
}

fn last_chars(text: &str, limit: usize) -> &str {
    let count = text.chars().count();
    if count <= limit {
        return text;
    }
    match text.char_indices().nth(count - limit) {
        Some((index, _)) => &text[index..],
        None => text,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_keeps_letters_and_digits_without_markup() {
        assert_eq!(
            letters("Größe &amp; [Link](https://example.org) Ünïcode 42!"),
            "größelinkünïcode42"
        );
        assert_eq!(letters("a_b*c"), "abc");
        assert_eq!(
            letters("The quick brown fox jumps over the lazy dog"),
            "thequickbrownfoxjumpsoverthelazydog"
        );
    }

    #[test]
    fn a_sentence_with_other_markup_is_not_missing() {
        let own = "The [quick](https://example.org/old) brown fox &amp; jumps over the lazy dog";
        let shown = "The quick brown *fox* jumps over the lazy dog";
        assert_eq!(missing_lines(own, shown), Some(Vec::new()));
    }

    #[test]
    fn a_line_that_is_missing_is_reported_without_link_targets() {
        let present = "The quick brown fox jumps over the lazy dog";
        let missing_line = "A completely different line that is not there at all";
        let own = present;
        let shown = format!("{present}\n").repeat(20) + missing_line;
        let missing = missing_lines(own, &shown).unwrap();
        assert_eq!(missing, vec![missing_line]);
    }

    #[test]
    fn headings_short_lines_and_tokens_are_not_counted() {
        let own = "The quick brown fox jumps over the lazy dog";
        let shown = "# A heading that is long enough to count\n\
RPNAV token with a very long number here\n\
too short\n\
The quick brown fox jumps over the lazy dog";
        assert_eq!(missing_lines(own, shown), Some(Vec::new()));
        assert_eq!(missing_lines(own, "# Heading only\nshort"), None);
        assert_eq!(missing_lines(own, ""), None);
    }

    #[test]
    fn too_much_missing_returns_none() {
        let line_a = "The quick brown fox jumps over the lazy dog";
        let line_b = "Another line that is quite long and not in the own text";
        let line_c = "A third line that is missing from the site version";
        let own = line_a;
        let shown = format!("{line_a}\n{line_b}\n{line_c}");
        assert_eq!(missing_lines(own, &shown), None);
    }

    #[test]
    fn forty_letters_at_an_end_are_enough_to_match() {
        let line = "The quick brown fox jumps over the lazy dog and runs into the forest";
        let all: String = letters(line);
        let own_prefix = &all[..40];
        let own_suffix = &all[all.len() - 40..];
        assert_eq!(missing_lines(own_prefix, line), Some(Vec::new()));
        assert_eq!(missing_lines(own_suffix, line), Some(Vec::new()));
        assert_eq!(missing_lines("nothing like it", line), None);
    }
}
