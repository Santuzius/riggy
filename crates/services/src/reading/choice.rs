//! Choosing which of the extraction results to return, and saying why.

use std::collections::HashMap;
use std::sync::LazyLock;

use regex::Regex;
use riggy_domain::reading::{Extraction, Extractions};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Way {
    Defuddle,
    Readability,
    Whole,
}

impl Way {
    fn extraction(self, found: &Extractions) -> &Extraction {
        match self {
            Way::Defuddle => &found.defuddle,
            Way::Readability => &found.readability,
            Way::Whole => &found.whole,
        }
    }
}

/// Under this many characters a section counts as left empty.
const EMPTY_SECTION_BELOW: usize = 20;
/// From this many characters the whole page has a section's text.
const FULL_SECTION_AT_LEAST: usize = 60;
/// Below this weight the extractor's result is always short and harmless.
const SHORT_EXTRACTION: usize = 200;
/// Up to this weight the whole page is returned even when the extractor found more.
const FULL_PAGE_FACTOR: f64 = 1.3;
/// When the whole page has this many times more text, the extractor cut a fragment.
const FRAGMENT_FACTOR: usize = 3;
/// Up to this many characters a page is small enough to return whole.
const SMALL_PAGE: usize = 3000;
/// From this share of the page text, left-out sections count as dropped.
const DROPPED_SHARE: f64 = 0.25;

static LINK_TARGET: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\]\([^)]*\)").unwrap());
static WEIGHT_SIGNS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[#*_>\[\]|`-]|\s+").unwrap());
static HEADING: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^#{1,6}\s+(.*)$").unwrap());
static HEADING_SIGNS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\]\([^)]*\)|[^\w]+").unwrap());

/// The best of the three texts, trimmed, and how it was found. The libraries leave out what frames a page, but sometimes parts of it too; then the whole page is better.
pub fn choice(found: &Extractions) -> (Way, &str) {
    let defuddle = text_weight(&found.defuddle.content);
    let readability = text_weight(&found.readability.content);
    let (way, weight) = if readability > defuddle {
        (Way::Readability, readability)
    } else {
        (Way::Defuddle, defuddle)
    };
    let whole = text_weight(&found.whole.content);
    let content = way.extraction(found).content.as_str();
    let is_close_or_cut = || {
        whole >= weight
            && (weight < SHORT_EXTRACTION
                || whole <= SMALL_PAGE
                || whole as f64 <= FULL_PAGE_FACTOR * weight as f64
                || whole > FRAGMENT_FACTOR * weight
                || !emptied_sections(content, &found.whole.content).is_empty()
                || !dropped_sections(content, &found.whole.content).is_empty())
    };
    let way = if is_from_footer(content, weight, &found.footer) || is_close_or_cut() {
        Way::Whole
    } else {
        way
    };
    (way, way.extraction(found).content.trim())
}

/// Whether the extractor took the small print at the end for the article, as with shops that write much of it.
fn is_from_footer(extracted: &str, weight: usize, footer: &str) -> bool {
    let plain = |text: &str| -> String {
        let text = LINK_TARGET.replace_all(text, "]");
        text.chars().filter(|sign| sign.is_alphanumeric()).collect()
    };
    let footer = plain(footer);
    let lines = extracted.lines().filter(|line| {
        let line = plain(line);
        !line.is_empty() && footer.contains(&line)
    });
    lines.map(text_weight).sum::<usize>() * 2 > weight
}

/// Characters of real text, ignoring link targets and Markdown syntax, so a block of links does not outweigh a paragraph.
fn text_weight(markdown: &str) -> usize {
    let without_targets = LINK_TARGET.replace_all(markdown, "]");
    let without_signs = WEIGHT_SIGNS.replace_all(&without_targets, "");
    without_signs.chars().count()
}

/// Heading text without Markdown links and punctuation, so '## [7 Produkteigenschaften](#data)' matches across extractors.
fn heading_key(line: &str) -> String {
    HEADING_SIGNS.replace_all(line, "").to_lowercase()
}

/// Text weight under each heading, keyed by heading_key; the first occurrence of a heading counts.
fn section_weights(markdown: &str) -> SectionWeights {
    let mut weights = SectionWeights::default();
    let mut current: Option<String> = None;
    let mut size = 0;
    for line in markdown.split('\n') {
        if let Some(found) = HEADING.captures(line) {
            if let Some(key) = current.take() {
                weights.keep_first(key, size);
            }
            current = Some(heading_key(found.get(1).map_or("", |group| group.as_str())));
            size = 0;
        } else if current.is_some() {
            size += text_weight(line);
        }
    }
    if let Some(key) = current {
        weights.keep_first(key, size);
    }
    weights
}

/// Headings the extractor kept but left empty while the whole page has text under them.
fn emptied_sections(extracted: &str, full: &str) -> Vec<String> {
    let mine = section_weights(extracted);
    let whole = section_weights(full);
    mine.entries()
        .filter(|(key, size)| {
            !key.is_empty()
                && *size < EMPTY_SECTION_BELOW
                && whole.get(key) >= FULL_SECTION_AT_LEAST
        })
        .map(|(key, _)| key.to_owned())
        .collect()
}

/// Headings of the whole page that the extractor left out together with their text, if that text is at least DROPPED_SHARE of the page.
fn dropped_sections(extracted: &str, full: &str) -> Vec<String> {
    let mine = section_weights(extracted);
    let whole = section_weights(full);
    let dropped: Vec<String> = whole
        .entries()
        .filter(|(key, size)| {
            !key.is_empty() && !mine.contains(key) && *size >= FULL_SECTION_AT_LEAST
        })
        .map(|(key, _)| key.to_owned())
        .collect();
    let total = whole.total().max(1);
    let dropped_size: usize = dropped.iter().map(|key| whole.get(key)).sum();
    if dropped_size as f64 >= DROPPED_SHARE * total as f64 {
        dropped
    } else {
        Vec::new()
    }
}

/// Text weight per heading in the order the headings first occur.
#[derive(Default)]
struct SectionWeights {
    entries: Vec<(String, usize)>,
    places: HashMap<String, usize>,
}

impl SectionWeights {
    /// Adds a heading's weight unless an earlier section of the same heading was added.
    fn keep_first(&mut self, key: String, size: usize) {
        if !self.places.contains_key(&key) {
            self.places.insert(key.clone(), self.entries.len());
            self.entries.push((key, size));
        }
    }

    fn get(&self, key: &str) -> usize {
        self.places
            .get(key)
            .and_then(|&place| self.entries.get(place))
            .map_or(0, |(_, size)| *size)
    }

    fn contains(&self, key: &str) -> bool {
        self.places.contains_key(key)
    }

    fn entries(&self) -> impl Iterator<Item = (&str, usize)> {
        self.entries.iter().map(|(key, size)| (key.as_str(), *size))
    }

    fn total(&self) -> usize {
        self.entries.iter().map(|(_, size)| *size).sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_weight_ignores_link_targets_and_markup() {
        assert_eq!(text_weight("[Link](https://example.org) ## text"), 8);
        assert_eq!(text_weight("**bold** `code`"), 8);
        assert_eq!(text_weight("Grüße"), 5);
    }

    #[test]
    fn a_heading_key_has_no_links_or_punctuation() {
        assert_eq!(
            heading_key("## [7 Produkteigenschaften](#data)"),
            "7produkteigenschaften"
        );
        assert_eq!(heading_key("Größe: 10 cm"), "größe10cm");
    }

    #[test]
    fn only_the_first_section_of_a_heading_counts() {
        let weights = section_weights("# A\nhello world\n## B\nmore\n# A\nagain and more");
        assert_eq!(weights.get("a"), 10);
        assert_eq!(weights.get("b"), 4);
        assert_eq!(weights.total(), 14);
    }

    #[test]
    fn sections_are_empty_when_the_extractor_lost_their_text() {
        let extracted = "# A\n\n## B\ntext";
        let full = format!("# A\n{}\n## B\ntext", "x".repeat(80));
        assert_eq!(emptied_sections(extracted, &full), vec!["a"]);
        assert!(emptied_sections(extracted, extracted).is_empty());
    }

    #[test]
    fn dropped_sections_are_returned_when_they_hold_a_quarter_of_the_text() {
        let extracted = "# A\nsmall";
        let full = format!("# A\nsmall\n# B\n{}", "y".repeat(100));
        assert_eq!(dropped_sections(extracted, &full), vec!["b"]);
        let full = format!("# A\nsmall\n# B\n{}", "y".repeat(10));
        assert!(dropped_sections(extracted, &full).is_empty());
    }

    #[test]
    fn the_heavier_extraction_is_chosen_and_a_tie_goes_to_defuddle() {
        let found = Extractions {
            defuddle: Extraction {
                content: "short".into(),
                error: None,
            },
            readability: Extraction {
                content: "longer text here".into(),
                error: None,
            },
            whole: Extraction {
                content: "whole".into(),
                error: None,
            },
            footer: String::new(),
            dropped_sidebars: 0,
        };
        assert_eq!(choice(&found).0, Way::Readability);
        let same = "a".repeat(1500);
        let tied = Extractions {
            defuddle: Extraction {
                content: same.clone(),
                error: None,
            },
            readability: Extraction {
                content: same.clone(),
                error: None,
            },
            whole: Extraction {
                content: "c".repeat(3500),
                error: None,
            },
            footer: String::new(),
            dropped_sidebars: 0,
        };
        assert_eq!(choice(&tied), (Way::Defuddle, same.as_str()));
    }

    #[test]
    fn the_small_print_at_the_end_is_no_article() {
        let small_print = "All prices include the tax. ".repeat(300);
        let extraction = |content: String| Extraction {
            content,
            error: None,
        };
        let mut found = Extractions {
            defuddle: extraction(String::new()),
            readability: extraction(small_print.clone()),
            whole: extraction("# Headphones\n219 €".into()),
            footer: format!("### App\n\n{small_print}"),
            dropped_sidebars: 0,
        };
        assert_eq!(choice(&found).0, Way::Whole);
        found.footer = "Imprint".into();
        assert_eq!(choice(&found).0, Way::Readability);
    }

    #[test]
    fn the_whole_page_is_used_when_the_page_is_small_or_the_extraction_is_close() {
        let found = Extractions {
            defuddle: Extraction {
                content: "a".repeat(250),
                error: None,
            },
            readability: Extraction {
                content: "b".repeat(100),
                error: None,
            },
            whole: Extraction {
                content: "c".repeat(300),
                error: None,
            },
            footer: String::new(),
            dropped_sidebars: 2,
        };
        let (way, text) = choice(&found);
        assert_eq!(way, Way::Whole);
        assert_eq!(text, "c".repeat(300));
    }

    #[test]
    fn a_fragment_or_emptied_section_makes_the_whole_page_win() {
        let filler = "a".repeat(300);
        let found = Extractions {
            defuddle: Extraction {
                content: format!("# Intro\n\n# Other\n{filler}"),
                error: None,
            },
            readability: Extraction {
                content: "short".into(),
                error: None,
            },
            whole: Extraction {
                content: format!("# Intro\n{}\n# Other\n{filler}", "b".repeat(400)),
                error: None,
            },
            footer: String::new(),
            dropped_sidebars: 0,
        };
        let (way, _) = choice(&found);
        assert_eq!(way, Way::Whole);
        let fragmented = Extractions {
            defuddle: Extraction {
                content: "a".repeat(1000),
                error: None,
            },
            readability: Extraction {
                content: "short".into(),
                error: None,
            },
            whole: Extraction {
                content: "b".repeat(4000),
                error: None,
            },
            footer: String::new(),
            dropped_sidebars: 0,
        };
        let (way, _) = choice(&fragmented);
        assert_eq!(way, Way::Whole);
    }
}
