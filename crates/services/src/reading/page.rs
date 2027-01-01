//! The text that an agent gets of a page: what was found, with marks where a picture is missing, and with notes on what is not in it.

use std::borrow::Cow;
use std::fmt::Write;
use std::sync::LazyLock;

use regex::{Captures, Regex};
use riggy_domain::reading::{Content, Letters, Loaded, Origin, PART_HEIGHT, Picture, Section};

use super::choice::choice;
use super::links::{LinkKeys, tidied};
use super::menus::with_menus;
use super::own_version::{letters, missing_lines};

/// A picture as the scripts in the page leave it in the text, with its number.
static PICTURE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"!\[[^\]]*\]\(riggy-picture:(\d+)[^)]*\)"#).unwrap());
/// Titles of pages that want to know first whether a human is there.
static CHECK: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new("(?i)just a moment|nur einen moment|einen moment bitte|attention required|checking your browser|verify(ing)? you are human|security checkpoint|access denied|zugriff verweigert").unwrap()
});
static CHECK_TEXT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        "(?i)cf-turnstile|challenges\\.cloudflare\\.com|enable javascript and cookies to continue",
    )
    .unwrap()
});
/// A page with a question for humans has fewer letters than this.
const SHORT: usize = 400;
/// More than this share of the text has to be missing to be worth a note.
const LITTLE: f64 = 0.03;
/// The longest description of a picture, in characters.
const DESCRIPTION: usize = 80;

/// A page as text.
#[derive(Debug, PartialEq, Eq)]
pub struct Page {
    pub address: String,
    pub title: String,
    pub notes: Vec<String>,
    pub body: String,
    /// Everything that the page shows, to look for words; none if the body is that already.
    pub whole: Option<String>,
}

/// Whether the page is only a question for humans, or a refusal.
pub fn is_check(loaded: &Loaded) -> bool {
    let Content::Sections { sections, .. } = &loaded.content else {
        return false;
    };
    let texts = || sections.iter().map(|section| &section.found.whole.content);
    let size: usize = texts().map(|text| letters(text).len()).sum();
    size < SHORT
        && (matches!(loaded.status, 403 | 429)
            || is_check_title(&loaded.title)
            || texts().any(|text| CHECK_TEXT.is_match(text)))
}

/// Whether pages with this title ask for humans or refuse others.
pub fn is_check_title(title: &str) -> bool {
    CHECK.is_match(title)
}

/// The page as text. `absolute` makes an address on this page a whole one.
pub fn page(loaded: Loaded, keys: &mut LinkKeys, absolute: &dyn Fn(&str) -> String) -> Page {
    let mut notes = Vec::new();
    if loaded.status >= 400 {
        notes.push(format!(
            "The website answers with error {}, so this may not be the page you want.",
            loaded.status
        ));
    }
    notes.extend(loaded.notes.iter().map(|note| sentence(note)));
    let (body, whole) = match &loaded.content {
        Content::Pdf(pages) => {
            notes.push(format!(
                "This is a PDF file with {} pages. Only its text is here, no pictures.",
                pages.len()
            ));
            (pdf(pages), None)
        }
        Content::Sections {
            sections,
            own_version,
        } => text(sections, own_version.as_deref(), &mut notes),
    };
    let body = tidied(&body, keys, absolute, &mut notes);
    Page {
        address: loaded.address,
        title: loaded.title,
        notes,
        body: body.trim().to_owned(),
        whole: whole.map(|whole| tidied(&whole, keys, absolute, &mut Vec::new())),
    }
}

fn pdf(pages: &[String]) -> String {
    let pages = pages.iter().enumerate();
    let pages: Vec<_> = pages
        .map(|(number, text)| format!("## Page {}\n\n{}", number + 1, text.trim()))
        .collect();
    let mut text = pages.join("\n\n");
    // Letters that are printed as one, with which no word would be found.
    for (one, letters) in [
        ("ﬀ", "ff"),
        ("ﬁ", "fi"),
        ("ﬂ", "fl"),
        ("ﬃ", "ffi"),
        ("ﬄ", "ffl"),
    ] {
        text = text.replace(one, letters);
    }
    text
}

/// The text, and everything there is if that is more.
fn text(
    sections: &[Section],
    own_version: Option<&str>,
    notes: &mut Vec<String>,
) -> (String, Option<String>) {
    let mut bodies = Vec::new();
    let mut wholes = Vec::new();
    let mut frames = 0;
    for section in sections {
        let heading = match &section.origin {
            Origin::Page => String::new(),
            Origin::Further(number) => format!("## Page {number}\n\n"),
            // An empty one is worth no heading.
            Origin::Frame(_) if letters(&section.found.whole.content).is_empty() => continue,
            Origin::Frame(address) => {
                frames += 1;
                format!("## Frame {frames}: {address}\n\n")
            }
        };
        if section.is_from_plugin {
            let text = heading + &section.found.whole.content;
            wholes.push(text.clone());
            bodies.push(text);
            continue;
        }
        let is_page = section.origin == Origin::Page;
        let (_, chosen) = choice(&section.found);
        let own = own_version
            .filter(|_| is_page)
            .and_then(|own| Some((own, missing_lines(own, chosen)?)));
        let body = match own {
            Some((own, missing)) => {
                notes.push("This is the Markdown that the website itself offers of this page, without its menus and pictures.".into());
                if !missing.is_empty() {
                    notes.push(format!(
                        "Lines of the page that are missing in it: {}.",
                        quoted(&missing)
                    ));
                }
                own.to_owned()
            }
            None => with_menus(chosen, &section.menus, is_page, notes),
        };
        let whole = &section.found.whole.content;
        let footer = match section.found.footer.trim() {
            "" => String::new(),
            footer => format!(
                "\n\n## Footer\n\n{}",
                marked(footer, &section.counts.pictures)
            ),
        };
        if chosen != whole.trim() {
            let whole = with_menus(whole, &section.menus, is_page, &mut Vec::new());
            wholes.push(heading.clone() + &marked(&whole, &section.counts.pictures) + &footer);
        } else {
            wholes.push(heading.clone() + &marked(&body, &section.counts.pictures) + &footer);
        }
        let body = marked(&body, &section.counts.pictures);
        bodies.push(heading + &body);
    }
    let body = bodies.join("\n\n---\n\n");
    let whole = wholes.join("\n\n---\n\n");
    notes.extend(amounts(sections, &body));
    let more = (whole != body).then_some(whole);
    (body, more)
}

/// The first of these lines, each cut to a few words.
fn quoted(lines: &[String]) -> String {
    const MOST: usize = 8;
    let some = lines.iter().take(MOST);
    let some: Vec<_> = some
        .map(|line| format!("\"{}\"", beginning(line, DESCRIPTION)))
        .collect();
    let others = lines.len().saturating_sub(MOST);
    match others {
        0 => some.join(", "),
        _ => format!("{} and {others} more", some.join(", ")),
    }
}

fn beginning(text: &str, length: usize) -> Cow<'_, str> {
    match text.char_indices().nth(length) {
        Some((end, _)) => format!("{}…", text[..end].trim_end()).into(),
        None => text.into(),
    }
}

/// The text with a mark such as `(picture 3: a map)` for each picture, which says in which part of the page as pictures it is. What stands in the text anyway is not repeated.
fn marked(text: &str, pictures: &[Picture]) -> String {
    let words = letters(text);
    let mark = |found: &Captures| {
        let number: Option<usize> = found[1].parse().ok();
        let Some(picture) = number.and_then(|number| pictures.get(number)) else {
            return String::new();
        };
        let description = picture.text.replace(['[', ']', '(', ')', '|'], " ");
        let description = description.split_whitespace().collect::<Vec<_>>().join(" ");
        let known = letters(&description);
        if known.is_empty() || (known.len() > 5 && words.contains(&known)) {
            format!("(picture {})", part(picture))
        } else {
            format!(
                "(picture {}: {})",
                part(picture),
                beginning(&description, DESCRIPTION)
            )
        }
    };
    PICTURE.replace_all(text, mark).into_owned()
}

/// The part of the page as pictures in which it is.
fn part(picture: &Picture) -> u32 {
    picture.top / PART_HEIGHT + 1
}

/// What the page has and the text has not.
fn amounts(sections: &[Section], body: &str) -> Vec<String> {
    let mut notes = Vec::new();
    let sum = |of: fn(&Letters) -> usize| -> usize {
        let letters = sections.iter().map(|section| &section.counts.letters);
        letters.map(of).sum()
    };
    let content = sum(|letters| letters.text + letters.menus + letters.sidebars);
    let shown = letters(body).chars().count();
    let missing = content.saturating_sub(shown);
    let left_out: Vec<_> = [
        ("menus, sidebars and other text", missing),
        ("the footer", sum(|letters| letters.footer)),
        ("banners", sum(|letters| letters.banners)),
        (
            "what shows only after a click",
            sum(|letters| letters.hidden),
        ),
    ]
    .into_iter()
    .filter(|&(_, size)| size as f64 > LITTLE * content as f64 && size > DESCRIPTION)
    .map(|(name, size)| format!("{name} ({size} letters)"))
    .collect();
    if !left_out.is_empty() {
        notes.push(format!(
            "The text has {shown} letters. Not in it: {}.",
            left_out.join(", ")
        ));
    }
    let count = |of: fn(&Section) -> usize| -> usize { sections.iter().map(of).sum() };
    let pictures = count(|section| section.counts.pictures.len());
    let others: Vec<_> = [
        ("symbols", count(|section| section.counts.symbols)),
        ("videos", count(|section| section.counts.videos)),
    ]
    .into_iter()
    .filter(|&(_, number)| number > 0)
    .map(|(name, number)| format!("{number} {name}"))
    .collect();
    if pictures > 0 {
        let marks = body.matches("(picture ").count();
        let mut note = format!("The page has {pictures} pictures");
        if marks > 0 {
            let _ = write!(
                note,
                ", {} marked as `(picture N)`: part N of the page as pictures shows them",
                if marks == pictures {
                    "all".to_owned()
                } else {
                    format!("{marks} of them")
                }
            );
        }
        if !others.is_empty() {
            let _ = write!(note, "; {} are not marked", others.join(" and "));
        }
        notes.push(note + ".");
    } else if let Some(videos) = others.last().filter(|other| other.ends_with("videos")) {
        notes.push(format!("The page has {videos}."));
    }
    let named = |number: usize, name: &str| match number {
        0 => None,
        1 => Some(format!("1 {name}")),
        number => Some(format!("{number} {name}s")),
    };
    let usable = [
        named(count(|section| section.counts.fields), "field"),
        named(count(|section| section.counts.buttons), "button"),
    ];
    let usable: Vec<_> = usable.into_iter().flatten().collect();
    if !usable.is_empty() {
        notes.push(format!("There are {} on it.", usable.join(" and ")));
    }
    notes
}

/// A note as a sentence of its own.
fn sentence(note: &str) -> String {
    let mut letters = note.chars();
    let first = letters.next().map(|first| first.to_uppercase().to_string());
    let rest = letters.as_str().trim_end_matches('.');
    format!("{}{rest}.", first.unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use riggy_domain::reading::{Counts, Extraction, Extractions, Menus};

    use super::*;

    fn section(whole: &str, pictures: Vec<Picture>) -> Section {
        let content = whole.to_owned();
        Section {
            origin: Origin::Page,
            is_from_plugin: false,
            found: Extractions {
                whole: Extraction {
                    content,
                    error: None,
                },
                ..Extractions::default()
            },
            menus: Menus::default(),
            counts: Counts {
                pictures,
                ..Counts::default()
            },
        }
    }

    fn loaded(sections: Vec<Section>) -> Loaded {
        Loaded {
            address: "https://a.org".into(),
            title: "A".into(),
            status: 200,
            content: Content::Sections {
                sections,
                own_version: None,
            },
            notes: Vec::new(),
        }
    }

    fn read(loaded: Loaded) -> Page {
        page(loaded, &mut LinkKeys::default(), &|address| address.into())
    }

    fn picture(text: &str, top: u32) -> Picture {
        Picture {
            text: text.into(),
            top,
        }
    }

    #[test]
    fn a_picture_leaves_a_mark_with_its_part() {
        let text = "| Claude | ![picture](riggy-picture:0) |\n\n[![picture](riggy-picture:1)](https://a.org/b) A long name";
        let pictures = vec![picture("check", 1899), picture("A long [name]", 1900)];
        let page = read(loaded(vec![section(text, pictures)]));
        assert_eq!(
            page.body,
            "| Claude | (picture 1: check) |\n\n[(picture 2)](https://a.org/b) A long name"
        );
        assert!(page.notes[0].contains("2 pictures, all marked"));
    }

    #[test]
    fn what_is_not_in_the_text_is_told() {
        let mut section = section(&"word ".repeat(100), Vec::new());
        section.counts.letters = Letters {
            text: 400,
            footer: 100,
            hidden: 5,
            ..Letters::default()
        };
        let page = read(loaded(vec![section]));
        assert_eq!(
            page.notes,
            ["The text has 400 letters. Not in it: the footer (100 letters)."]
        );
    }

    #[test]
    fn the_footer_is_only_there_for_who_looks_for_something() {
        let mut section = section("Text", Vec::new());
        section.found.footer = "[Jobs](https://a.org/jobs)".into();
        let page = read(loaded(vec![section]));
        assert_eq!(page.body, "Text");
        let whole = page.whole.unwrap();
        assert!(whole.ends_with("\n\n## Footer\n\n[Jobs](https://a.org/jobs)"));
    }

    #[test]
    fn the_text_of_a_plugin_stays_as_it_is() {
        let mut section = section("| A |\n|---|\n| b |", Vec::new());
        section.is_from_plugin = true;
        let page = read(loaded(vec![section]));
        assert_eq!(page.body, "| A |\n|---|\n| b |");
        assert!(page.notes.is_empty() && page.whole.is_none());
    }

    #[test]
    fn a_question_for_humans_is_told_from_a_page() {
        let mut check = loaded(vec![section("Please wait", Vec::new())]);
        assert!(!is_check(&check));
        check.title = "Just a moment...".into();
        assert!(is_check(&check));
        check.content = loaded(vec![section(&"word ".repeat(200), Vec::new())]).content;
        assert!(!is_check(&check));
        check.content = Content::Pdf(Vec::new());
        assert!(!is_check(&check));
    }

    #[test]
    fn frames_and_further_pages_get_headings() {
        let of = |text: &str, origin| Section {
            origin,
            ..section(text, Vec::new())
        };
        let page = read(loaded(vec![
            of("One", Origin::Page),
            of("", Origin::Frame("https://b.org".into())),
            of("Two", Origin::Frame("https://c.org".into())),
            of("Three", Origin::Further(2)),
        ]));
        assert_eq!(
            page.body,
            "One\n\n---\n\n## Frame 1: https://c.org\n\nTwo\n\n---\n\n## Page 2\n\nThree"
        );
    }

    #[test]
    fn a_pdf_file_is_read_page_by_page() {
        let file = Loaded {
            content: Content::Pdf(vec!["One\n".into(), "Eﬃcient".into()]),
            status: 0,
            ..loaded(Vec::new())
        };
        let page = read(file);
        assert_eq!(page.body, "## Page 1\n\nOne\n\n## Page 2\n\nEfficient");
    }
}
