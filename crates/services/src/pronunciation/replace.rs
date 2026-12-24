//! Replacing with a look at what stands around, which the patterns of `regex` cannot do.

use regex::{Captures, Regex};

/// A place in a text that a pattern has found.
pub struct Found<'a> {
    captures: Captures<'a>,
    pub before: &'a str,
    pub after: &'a str,
}

impl<'a> Found<'a> {
    /// The group with this number, empty if it took no part.
    pub fn group(&self, number: usize) -> &'a str {
        self.captures.get(number).map_or("", |group| group.as_str())
    }

    /// The place is not cut out of a longer word or number.
    pub fn stands_alone(&self) -> bool {
        let number_goes_on = |mut rest: std::str::Chars| {
            matches!(rest.next(), Some('.' | ',' | ':' | '/'))
                && rest.next().is_some_and(|c| c.is_ascii_digit())
        };
        !self
            .before
            .ends_with(|c: char| c.is_alphanumeric() || c == '_')
            && !self
                .after
                .starts_with(|c: char| c.is_alphanumeric() || c == '_')
            && !number_goes_on(self.after.chars())
            && !(self.before.ends_with(['.', ',', ':', '/'])
                && self.before[..self.before.len() - 1].ends_with(|c: char| c.is_ascii_digit()))
    }

    /// The word before the place, in small letters.
    pub fn word_before(&self) -> String {
        let word = self.before.split_whitespace().last().unwrap_or_default();
        if self.before.ends_with(char::is_whitespace) {
            word.to_lowercase()
        } else {
            String::new()
        }
    }

    /// The word after the place.
    pub fn word_after(&self) -> &'a str {
        let word = self.after.split_whitespace().next().unwrap_or_default();
        if self.after.starts_with(char::is_whitespace) {
            word
        } else {
            ""
        }
    }

    /// Nothing or the end of a sentence stands before the place.
    pub fn starts_a_sentence(&self) -> bool {
        self.before.trim_end().is_empty() || self.before.trim_end().ends_with(['.', '!', '?', ':'])
    }
}

/// The text with everything `pattern` finds replaced by what `spoken` makes of it; where that is none, it stays.
pub fn replaced(text: &str, pattern: &Regex, spoken: impl Fn(&Found) -> Option<String>) -> String {
    let mut result = String::new();
    let (mut done, mut from) = (0, 0);
    while let Some(captures) = pattern.captures_at(text, from) {
        let place = captures.get(0).unwrap().range();
        if place.is_empty() {
            break;
        }
        let found = Found {
            captures,
            before: &text[..place.start],
            after: &text[place.end..],
        };
        match spoken(&found) {
            Some(words) => {
                result.push_str(&text[done..place.start]);
                result.push_str(&words);
                done = place.end;
                from = place.end;
            }
            // Something shorter may still be found inside.
            None => from = place.start + text[place.start..].chars().next().unwrap().len_utf8(),
        }
    }
    result + &text[done..]
}
