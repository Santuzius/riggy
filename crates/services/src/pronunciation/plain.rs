//! Stage 1: only the words of the text, without Markdown, addresses and emoji.

use std::sync::LazyLock;

use pulldown_cmark::{CodeBlockKind, Event, Options, Parser, Tag, TagEnd};
use regex::Regex;

/// An apostrophe inside or at the end of a word, as Codex writes it. With it, the voice leaves out the end of some sentences, and some whole ones.
static CURLY: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(\p{L})’").unwrap());

/// The text a reader of the rendered Markdown sees, except code blocks. Every paragraph, heading and list item ends like a sentence.
pub fn plain_text(text: &str) -> String {
    static ADDRESS: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\bhttps?://(?:www\.)?([^/\s:?#]+)[^\s)>]*").unwrap());
    static PICTURES: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"[\p{Emoji_Presentation}\p{Extended_Pictographic}\u{FE0F}\u{200D}\u{20E3}\u{1F1E6}-\u{1F1FF}\u{1F3FB}-\u{1F3FF}]").unwrap()
    });

    let text = without_markdown(text);
    let text = ADDRESS.replace_all(&text, "$1");
    let text = PICTURES.replace_all(&text, " ");
    let text = CURLY.replace_all(&text, "$1'");
    let lines = text
        .lines()
        .map(|line| line.split_whitespace().collect::<Vec<_>>().join(" "));
    lines
        .map(sentence)
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// One line per paragraph, heading, list item and table row.
fn without_markdown(text: &str) -> String {
    let options =
        Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TABLES | Options::ENABLE_TASKLISTS;
    let events: Vec<Event> = Parser::new_ext(text, options).collect();
    let mut plain = String::new();
    let mut code = false;
    for (i, event) in events.iter().enumerate() {
        match event {
            Event::Start(Tag::CodeBlock(CodeBlockKind::Fenced(_))) => code = true,
            Event::End(TagEnd::CodeBlock) => code = false,
            // A list inside an item ends the item's own line.
            Event::Start(Tag::List(_)) if !plain.is_empty() && !plain.ends_with('\n') => {
                plain.push('\n');
            }
            // A single "2. " is no list but the start of a sentence, such as "2. Stufe fertig".
            Event::Start(Tag::List(Some(number))) if single_item(&events[i..]) => {
                plain.push_str(&format!("{number}. "));
            }
            Event::Text(words) | Event::Code(words) if !code => plain.push_str(words),
            Event::SoftBreak | Event::HardBreak => plain.push(' '),
            Event::End(TagEnd::TableCell) => plain.push_str(", "),
            Event::End(
                TagEnd::Paragraph
                | TagEnd::Heading(_)
                | TagEnd::Item
                | TagEnd::TableHead
                | TagEnd::TableRow,
            ) => plain.push('\n'),
            _ => {}
        }
    }
    plain
}

/// Whether the list that starts `events` has only one item.
fn single_item(events: &[Event]) -> bool {
    let end = events
        .iter()
        .position(|event| matches!(event, Event::End(TagEnd::List(_))));
    let items = events[..end.unwrap_or(events.len())]
        .iter()
        .filter(|event| matches!(event, Event::Start(Tag::Item)));
    items.count() == 1
}

/// The line with a full stop, unless it already ends like a sentence.
fn sentence(line: String) -> String {
    let line = line.trim_end_matches([',', ' ']);
    match line
        .trim_end_matches(['"', '“', '”', '»', ')', '\''])
        .chars()
        .last()
    {
        None => String::new(),
        Some('.' | '!' | '?' | ':' | '…') => line.into(),
        Some(_) => format!("{line}."),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_words_are_left() {
        let table = [
            ("Plain words stay.", "Plain words stay."),
            (
                "**Bold**, *slanted*, ~~gone~~ and `code`",
                "Bold, slanted, gone and code.",
            ),
            (
                "# Title\n\nText\nover two lines",
                "Title. Text over two lines.",
            ),
            ("- one\n- two\n  - three", "one. two. three."),
            ("1. first\n2. second", "first. second."),
            ("2. Stufe ist fertig.", "2. Stufe ist fertig."),
            (
                "See [the docs](https://a.org/b) or https://www.github.com/a/b?c=d.",
                "See the docs or github.com.",
            ),
            ("Look:\n```rust\nfn main() {}\n```\nNice!", "Look: Nice!"),
            ("| a | b |\n|---|---|\n| 1 | 2 |", "a, b. 1, 2."),
            (
                "snake_case and 5 * 3 * 2 stay",
                "snake_case and 5 * 3 * 2 stay.",
            ),
            ("Ready 🚀 👍🏽 👨‍👩‍👧 🇩🇪 ✅", "Ready."),
            ("She said \"yes.\"", "She said \"yes.\""),
            (
                "I’ll read the agents’ notes.",
                "I'll read the agents' notes.",
            ),
            ("🎉", ""),
        ];
        for (written, plain) in table {
            assert_eq!(plain_text(written), plain, "{written}");
        }
    }
}
