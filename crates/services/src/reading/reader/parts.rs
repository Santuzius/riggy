//! A page in parts, and the lines of it that someone looks for.

use crate::reading::page::Page;
use crate::reading::parts::{matching_lines, parts};

/// How long a part of a text is, in characters.
const PART: usize = 20_000;

/// A part of something, counted from 1.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Part<T> {
    pub content: T,
    pub number: usize,
    pub all: usize,
}

impl Page {
    /// A part of the text; the last one if there are not so many.
    pub fn part(&self, number: usize) -> Part<&str> {
        let parts = parts(&self.body, PART);
        let number = number.clamp(1, parts.len());
        Part {
            content: &self.body[parts[number - 1].clone()],
            number,
            all: parts.len(),
        }
    }

    /// The lines with these words, or with what fits them as a pattern, from everything on the page. None if there is no such line.
    pub fn lines(&self, words: &str) -> Option<String> {
        let everything = self.whole.as_ref().unwrap_or(&self.body);
        let pattern = matching_lines(everything, words, 0);
        // Words such as "C++" are no pattern.
        let lines = pattern.or_else(|_| matching_lines(everything, &regex::escape(words), 0));
        lines.ok().filter(|lines| !lines.is_empty())
    }
}
