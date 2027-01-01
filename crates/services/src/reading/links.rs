//! Tidying Markdown links and removing Markdown that a reader does not need.

use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

use regex::Regex;

/// Addresses longer than this many characters become keys.
const LONG_URL: usize = 100;

static IMAGES: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"!\[[^\]]*\]\([^)]*\)").unwrap());
static MEDIA_START: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?is)<(video|audio|picture|source)\b[^>]*>").unwrap());
static MEDIA_END: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)</(video|audio|picture|source)>").unwrap());
static LINK: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"\[([^\[\]]*)\]\(([^)\s]*)((?:\s+"[^"]*")?)\)"#).unwrap());
static WHITESPACE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s+").unwrap());
static EMPTY_ITEM: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?m)^[ \t]*(?:[-*+]|\d+\.|#{1,6})[ \t]*$").unwrap());
static SPACE_BEFORE_NEWLINE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[ \t]+\n").unwrap());
static MANY_NEWLINES: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\n{3,}").unwrap());
static KEY: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^L\d+$").unwrap());

/// Keys L1, L2, ... for long addresses.
#[derive(Debug, Default)]
pub struct LinkKeys {
    by_address: HashMap<String, String>,
    by_key: HashMap<String, String>,
}

impl LinkKeys {
    /// The key for `address`, made newly when it is the first time the address is seen.
    pub fn key(&mut self, address: &str) -> String {
        if let Some(key) = self.by_address.get(address) {
            return key.clone();
        }
        let key = format!("L{}", self.by_key.len() + 1);
        self.by_address.insert(address.to_owned(), key.clone());
        self.by_key.insert(key.clone(), address.to_owned());
        key
    }

    /// The address behind a key; what is no key is returned unchanged; an unknown key is an error.
    pub fn address(&self, reference: &str) -> Result<String, String> {
        let trimmed = reference.trim();
        if !KEY.is_match(trimmed) {
            return Ok(reference.to_owned());
        }
        self.by_key.get(trimmed).cloned().ok_or_else(|| {
            format!(
                "unknown link key {reference}; keys hold only until Riggy restarts, so read the page again"
            )
        })
    }
}

/// The text without pictures and empty entries, and with links that cost little: long addresses become keys, and what was linked before is plain text. `absolute` makes an address a whole one.
pub fn tidied(
    markdown: &str,
    keys: &mut LinkKeys,
    absolute: &dyn Fn(&str) -> String,
    notes: &mut Vec<String>,
) -> String {
    let without_images = IMAGES.replace_all(markdown, "");
    let without_media = remove_media(&without_images);
    let with_tidy_links = compact_links(&without_media, keys, absolute, notes);
    let without_empty_items = EMPTY_ITEM.replace_all(&with_tidy_links, "");
    let without_trailing_space = SPACE_BEFORE_NEWLINE.replace_all(&without_empty_items, "\n");
    let without_many_newlines = MANY_NEWLINES.replace_all(&without_trailing_space, "\n\n");
    without_many_newlines.into_owned()
}

/// Removes each media tag and, when it has one, its matching closing tag.
fn remove_media(markdown: &str) -> String {
    let mut out = String::with_capacity(markdown.len());
    let mut cursor = 0;
    while let Some(found) = MEDIA_START.captures_at(markdown, cursor) {
        let Some(whole) = found.get(0) else {
            break;
        };
        let Some(tag) = found.get(1) else {
            break;
        };
        out.push_str(&markdown[cursor..whole.start()]);
        let open_end = whole.end();
        let mut search = open_end;
        let mut closing_end = None;
        while let Some(closing) = MEDIA_END.captures_at(markdown, search) {
            let Some(closing_whole) = closing.get(0) else {
                break;
            };
            let same_tag = closing
                .get(1)
                .is_some_and(|closing_tag| closing_tag.as_str().eq_ignore_ascii_case(tag.as_str()));
            if same_tag {
                closing_end = Some(closing_whole.end());
                break;
            }
            search = closing_whole.end();
        }
        cursor = closing_end.unwrap_or(open_end);
    }
    out.push_str(&markdown[cursor..]);
    out
}

/// Tidy Markdown links so they cost fewer tokens without losing a target, and name long addresses.
fn compact_links(
    markdown: &str,
    keys: &mut LinkKeys,
    absolute: &dyn Fn(&str) -> String,
    notes: &mut Vec<String>,
) -> String {
    let mut out = String::with_capacity(markdown.len());
    let mut cursor = 0;
    let mut is_repeated = false;
    let mut made_keys: Vec<String> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    loop {
        let mut search_from = cursor;
        let found = loop {
            let Some(captures) = LINK.captures_at(markdown, search_from) else {
                break None;
            };
            let Some(whole) = captures.get(0) else {
                break None;
            };
            if whole.start() > 0 && markdown.as_bytes().get(whole.start() - 1) == Some(&b'!') {
                search_from = whole.start() + 1;
                continue;
            }
            break Some(captures);
        };
        let Some(captures) = found else {
            break;
        };
        let Some(whole) = captures.get(0) else {
            break;
        };
        out.push_str(&markdown[cursor..whole.start()]);
        let text_raw = captures.get(1).map_or("", |group| group.as_str());
        let address_raw = captures.get(2).map_or("", |group| group.as_str());
        let title_raw = captures.get(3).map_or("", |group| group.as_str());
        let collapsed = WHITESPACE.replace_all(text_raw, " ");
        let text = collapsed.trim();
        let replacement = if text.is_empty() {
            String::new()
        } else {
            let base = address_raw.split('#').next().unwrap_or("");
            if base.is_empty() || seen.contains(base) {
                if !base.is_empty() {
                    is_repeated = true;
                }
                text.to_owned()
            } else {
                seen.insert(base.to_owned());
                let mut title = title_raw.to_owned();
                let title_text = title_raw.trim().trim_matches('"').trim();
                if text.contains(title_text) {
                    title.clear();
                }
                let mut address = address_raw.to_owned();
                if address_raw.chars().count() > LONG_URL {
                    let key = keys.key(&absolute(address_raw));
                    made_keys.push(key.clone());
                    address = key;
                    title.clear();
                }
                format!("[{text}]({address}{title})")
            }
        };
        out.push_str(&replacement);
        cursor = whole.end();
    }
    out.push_str(&markdown[cursor..]);
    if let Some(first) = made_keys.first() {
        notes.push(format!(
            "{} long addresses are keys such as {first} here, which `read_page` takes as an address.",
            made_keys.len()
        ));
    }
    if is_repeated {
        notes.push("An address that has a link already is not repeated.".into());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clean(markdown: &str, keys: &mut LinkKeys, notes: &mut Vec<String>) -> String {
        tidied(markdown, keys, &|address| address.to_owned(), notes)
    }

    #[test]
    fn long_addresses_get_short_keys() {
        let mut keys = LinkKeys::default();
        assert_eq!(keys.key("https://example.org/a"), "L1");
        assert_eq!(keys.key("https://example.org/b"), "L2");
        assert_eq!(keys.key("https://example.org/a"), "L1");
    }

    #[test]
    fn a_key_addresses_the_address_it_was_made_for() {
        let mut keys = LinkKeys::default();
        let key = keys.key("https://example.org/a");
        assert_eq!(keys.address(&key).unwrap(), "https://example.org/a");
        assert_eq!(
            keys.address(" https://example.org/a ").unwrap(),
            " https://example.org/a "
        );
        assert_eq!(keys.address("L").unwrap(), "L");
        assert_eq!(keys.address("plain").unwrap(), "plain");
    }

    #[test]
    fn an_unknown_key_is_an_error() {
        let keys = LinkKeys::default();
        let error = keys.address("L7").unwrap_err();
        assert!(error.contains("unknown link key L7"), "{error}");
        // What looks like a key but is none is returned as it is.
        assert_eq!(keys.address("l7").unwrap(), "l7");
    }

    #[test]
    fn a_repeated_link_is_shown_as_plain_text() {
        let mut keys = LinkKeys::default();
        let mut notes = Vec::new();
        let markdown = "[One](https://example.org/a) [Two](https://example.org/a#part)";
        let result = clean(markdown, &mut keys, &mut notes);
        assert_eq!(result, "[One](https://example.org/a) Two");
        assert_eq!(notes.len(), 1);
        assert!(notes[0].contains("not repeated"));
    }

    #[test]
    fn a_jump_mark_becomes_plain_text() {
        let mut keys = LinkKeys::default();
        let mut notes = Vec::new();
        assert_eq!(clean("[top](#start)", &mut keys, &mut notes), "top");
        assert!(notes.is_empty());
    }

    #[test]
    fn a_title_that_repeats_the_text_is_dropped() {
        let mut keys = LinkKeys::default();
        let mut notes = Vec::new();
        let markdown =
            r##"[Docs](https://example.org "Docs") [Other](https://example.org/x " More ")"##;
        let result = clean(markdown, &mut keys, &mut notes);
        assert_eq!(
            result,
            r#"[Docs](https://example.org) [Other](https://example.org/x " More ")"#
        );
    }

    #[test]
    fn a_long_address_becomes_a_key() {
        let mut keys = LinkKeys::default();
        let mut notes = Vec::new();
        let address = format!("https://example.org/{}", "x".repeat(120));
        let second = format!("{address}/y");
        let markdown = format!("[One]({address}) [Two]({second})");
        let result = clean(&markdown, &mut keys, &mut notes);
        assert_eq!(result, "[One](L1) [Two](L2)");
        assert_eq!(keys.address("L1").unwrap(), address);
        assert_eq!(notes.len(), 1);
        assert!(notes[0].contains("keys such as L1"), "{}", notes[0]);
        assert!(notes[0].contains("`read_page` takes"));
    }

    #[test]
    fn the_absolute_address_is_what_a_key_holds() {
        let mut keys = LinkKeys::default();
        let mut notes = Vec::new();
        let address = format!("/{}", "y".repeat(120));
        let markdown = format!("[One]({address})");
        let result = tidied(
            &markdown,
            &mut keys,
            &|given| format!("https://example.org{given}"),
            &mut notes,
        );
        assert_eq!(result, "[One](L1)");
        assert_eq!(
            keys.address("L1").unwrap(),
            format!("https://example.org{address}")
        );
    }

    #[test]
    fn a_long_address_counts_characters_not_bytes() {
        let mut keys = LinkKeys::default();
        let mut notes = Vec::new();
        let address = format!("https://example.org/{}", "ü".repeat(85));
        assert!(address.chars().count() > LONG_URL);
        let markdown = format!("[Link]({address})");
        assert_eq!(clean(&markdown, &mut keys, &mut notes), "[Link](L1)");
        let short = format!("https://example.org/{}", "ü".repeat(80));
        assert!(short.chars().count() <= LONG_URL);
        let markdown = format!("[Link]({short})");
        assert_eq!(clean(&markdown, &mut keys, &mut notes), markdown);
    }

    #[test]
    fn images_and_media_are_removed() {
        let mut keys = LinkKeys::default();
        let mut notes = Vec::new();
        let markdown = "start ![alt](https://example.org/a.png) <video src=x>fallback</video> \
<AUDIO>sound</audio> <source src=x> <picture><source src=y></picture> end <video src=z>";
        let result = clean(markdown, &mut keys, &mut notes);
        assert_eq!(result, "start      end ");
    }

    #[test]
    fn empty_items_and_extra_lines_go() {
        let mut keys = LinkKeys::default();
        let mut notes = Vec::new();
        let markdown = "#  \n- \n* \n1. \n### \nkeep  \n\n\n\nend";
        let result = clean(markdown, &mut keys, &mut notes);
        assert_eq!(result, "\n\nkeep\n\nend");
    }

    #[test]
    fn an_empty_or_spaced_link_text_is_handled() {
        let mut keys = LinkKeys::default();
        let mut notes = Vec::new();
        let markdown = "[](https://example.org/a) [a\n b](https://example.org/b)";
        let result = clean(markdown, &mut keys, &mut notes);
        assert_eq!(result, " [a b](https://example.org/b)");
    }

    #[test]
    fn image_like_links_follow_the_python_pattern() {
        let mut keys = LinkKeys::default();
        let mut notes = Vec::new();
        let compact = |markdown: &str, keys: &mut LinkKeys, notes: &mut Vec<String>| {
            compact_links(markdown, keys, &|address| address.to_owned(), notes)
        };
        assert_eq!(compact("![a [b](c)", &mut keys, &mut notes), "![a [b](c)");
        assert_eq!(
            compact("[![x](y)](z)", &mut keys, &mut notes),
            "[![x](y)](z)"
        );
        // After a rejected match the search goes on one character later, so the inner link is tidied.
        assert_eq!(
            compact("[x](d) ![a](b[c](d)", &mut keys, &mut notes),
            "[x](d) ![a](bc"
        );
        let address = format!("https://example.org/{}", "x".repeat(120));
        assert_eq!(
            compact(&format!("![a](b[c]({address})"), &mut keys, &mut notes),
            "![a](b[c](L1)"
        );
    }
}
