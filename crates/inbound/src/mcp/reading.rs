//! The tool `read_page`: a web page as text or as pictures.

use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use riggy_domain::settings::Settings;
use riggy_services::reading::{MOST_PAGES, Page, Part, Reader, Wanted};
use serde_json::{Value, json};

use super::{Effect, annotations, failed};

pub const NAME: &str = "read_page";
/// How many addresses one call may name.
const MOST_ADDRESSES: usize = 8;

pub fn tool() -> Value {
    json!({
        "name": NAME,
        "description": "Read a web page or a PDF file: runs the page's scripts, loads the rest of long lists, and returns Markdown in parts. The notes at the beginning say what the text lacks. A page stays the same for 10 minutes, so further parts and searches in it cost no time.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "address": { "type": "string", "description": "Where the page is. Also a key such as L7 from an earlier text, which stands for a long address." },
                "addresses": { "type": "array", "items": { "type": "string" }, "maxItems": MOST_ADDRESSES, "description": "Instead of `address`: several pages at once." },
                "find": { "type": "string", "description": "Only the lines with these words, or with what fits this regular expression, each with its heading. Looks through everything on the page, in all its parts." },
                "part": { "type": "integer", "minimum": 1, "description": "Which part, if the page has several." },
                "as": { "type": "string", "enum": ["text", "picture"], "description": "picture: how the page looks, in parts of 1280 × 1900 pixels. For what the text only marks as `(picture N)`, where N is the part, and when the text may lack something. Default: text." },
                "pages": { "type": "integer", "minimum": 1, "maximum": MOST_PAGES, "description": "For a list that goes on on further pages: how many of them to read." },
                "anew": { "type": "boolean", "description": "Load the page again, if it may have changed in the last 10 minutes." },
                "browser": { "type": "string", "enum": ["agent"], "description": "Open in the agent browser with the user's sign-ins." },
                "through_vpn": { "type": "boolean", "description": "Read a page that blocks this computer through the user's VPN. Only after this tool has told you to ask the user for it and they have agreed; then also for the other pages of that website." },
            },
        },
        "annotations": annotations(Effect::Nothing),
        // Agents that load tools only when needed would take their own one otherwise.
        "_meta": { "anthropic/alwaysLoad": true },
    })
}

/// What the tool returns for these arguments.
pub fn read(reader: &Reader, settings: &(dyn Fn() -> Settings + Sync), arguments: &Value) -> Value {
    let addresses = match addresses(arguments) {
        Ok(addresses) => addresses,
        Err(reason) => return failed(reason),
    };
    let wanted = |address: &String| Wanted {
        address: address.clone(),
        pages: number(&arguments["pages"]),
        anew: arguments["anew"] == true,
        through_vpn: arguments["through_vpn"] == true,
        agent_browser: arguments["browser"] == "agent",
    };
    let part = number(&arguments["part"]).max(1) as usize;
    if arguments["as"] == "picture" {
        return match addresses.as_slice() {
            [address] => picture(reader, &wanted(address), settings, part),
            _ => failed("Only one page at a time can be returned as a picture."),
        };
    }
    let find = arguments["find"].as_str().map(str::trim);
    let find = find.filter(|words| !words.is_empty());
    let text = |address: &String| {
        let page = reader.page(&wanted(address), settings);
        page.map(|page| told(&page, part, find))
    };
    let texts: Vec<_> = std::thread::scope(|scope| {
        let text = &text;
        let reading: Vec<_> = addresses
            .iter()
            .map(|address| scope.spawn(move || text(address)))
            .collect();
        let ended = reading.into_iter().map(|one| {
            one.join()
                .unwrap_or_else(|_| Err("Reading has failed.".into()))
        });
        ended.collect()
    });
    let all_failed = texts.iter().all(Result::is_err);
    let text: Vec<_> = texts
        .into_iter()
        .map(|text| text.unwrap_or_else(|reason| reason))
        .collect();
    let text = text.join("\n\n==========\n\n");
    if all_failed {
        failed(text)
    } else {
        super::text(text)
    }
}

fn addresses(arguments: &Value) -> Result<Vec<String>, String> {
    let several = arguments["addresses"].as_array().into_iter().flatten();
    let all = several.chain([&arguments["address"]]);
    let all = all.filter_map(Value::as_str).map(str::trim);
    let mut addresses: Vec<String> = Vec::new();
    for address in all.filter(|address| !address.is_empty()) {
        if !addresses.iter().any(|known| known == address) {
            addresses.push(address.into());
        }
    }
    match addresses.len() {
        0 => Err("`address` is missing.".into()),
        1..=MOST_ADDRESSES => Ok(addresses),
        _ => Err(format!("At most {MOST_ADDRESSES} pages at once.")),
    }
}

/// Some agents write numbers as text.
fn number(value: &Value) -> u32 {
    let number = value.as_u64().and_then(|number| number.try_into().ok());
    let written = || value.as_str()?.trim().parse().ok();
    number.or_else(written).unwrap_or_default()
}

/// The page as an agent reads it. Notes stand only before the first part.
fn told(page: &Page, part: usize, find: Option<&str>) -> String {
    let mut lines = vec![
        format!("Title: {}", page.title),
        format!("Address: {}", page.address),
    ];
    if let Some(words) = find {
        let found = page.lines(words);
        lines.push(String::new());
        lines.push(found.unwrap_or_else(|| format!("Nothing on this page fits {words:?}.")));
        return lines.join("\n");
    }
    let Part {
        content,
        number,
        all,
    } = page.part(part);
    if number == 1 {
        lines.extend(page.notes.iter().map(|note| format!("Note: {note}")));
    }
    if all > 1 {
        let next = match number < all {
            true => format!(", the next one with `part`: {}", number + 1),
            false => ", the last one".into(),
        };
        lines.push(format!("Part {number} of {all}{next}"));
    }
    lines.push(String::new());
    lines.push(match content.is_empty() {
        true => "There is no text on this page. See how it looks with `as`: \"picture\".".into(),
        false => content.into(),
    });
    lines.join("\n")
}

fn picture(
    reader: &Reader,
    wanted: &Wanted,
    settings: &(dyn Fn() -> Settings + Sync),
    part: usize,
) -> Value {
    let pictures = match reader.pictures(wanted, settings) {
        Ok(pictures) => pictures,
        Err(reason) => return failed(reason),
    };
    let part = part.min(pictures.parts.len()).max(1);
    let Some(picture) = pictures.parts.get(part - 1) else {
        return failed("The page has no picture.");
    };
    let mut text = format!(
        "Title: {}\nAddress: {}\nPart {part} of {}",
        pictures.title, pictures.address, pictures.all
    );
    if pictures.parts.len() < pictures.all as usize {
        text += &format!(", of which the first {} can be seen", pictures.parts.len());
    }
    json!({ "content": [
        { "type": "text", "text": text },
        { "type": "image", "data": BASE64_STANDARD.encode(picture), "mimeType": "image/jpeg" },
    ] })
}

#[cfg(test)]
mod tests {
    use riggy_domain::ports::WebPages;
    use riggy_domain::reading::{Content, Failure, Loaded, Manners, Pictures, Visit};

    use super::*;

    struct FakeWeb;

    impl WebPages for FakeWeb {
        fn manners(&self, _: &str) -> Manners {
            Manners::default()
        }

        fn load(&self, visit: &Visit) -> Result<Loaded, Failure> {
            let address = visit.address;
            if address.contains("missing") {
                return Err(Failure::Other("nobody is there".into()));
            }
            let is_check = address.contains("check");
            Ok(Loaded {
                address: address.into(),
                title: if is_check {
                    "Just a moment..."
                } else {
                    "A page"
                }
                .into(),
                status: 200,
                content: if is_check {
                    Content::Sections {
                        sections: Vec::new(),
                        own_version: None,
                    }
                } else {
                    Content::Pdf(vec!["line\n".repeat(5_000) + "the end"])
                },
                notes: Vec::new(),
            })
        }

        fn pictures(&self, visit: &Visit) -> Result<Pictures, Failure> {
            Ok(Pictures {
                address: visit.address.into(),
                title: "A page".into(),
                status: 200,
                parts: vec![vec![1, 2, 3], vec![4]],
                all: 30,
            })
        }
    }

    fn answer(arguments: &Value) -> Value {
        let reader = Reader::new(Box::new(FakeWeb), "de".into());
        read(&reader, &Settings::default, arguments)
    }

    fn text_of(answer: &Value) -> &str {
        answer["content"][0]["text"].as_str().unwrap()
    }

    #[test]
    fn a_page_comes_in_parts_with_its_notes_first() {
        let first = answer(&json!({ "address": "https://a.org" }));
        let first = text_of(&first);
        assert!(first.starts_with("Title: A page\nAddress: https://a.org\nNote: "));
        assert!(first.contains("\nPart 1 of 2, the next one with `part`: 2\n\n## Page 1"));
        let last = answer(&json!({ "address": "https://a.org", "part": "2" }));
        let last = text_of(&last);
        assert!(last.contains("Part 2 of 2, the last one") && !last.contains("Note:"));
        assert!(last.ends_with("the end"));
    }

    #[test]
    fn only_lines_with_the_words_are_returned() {
        let found = answer(&json!({ "address": "https://a.org", "find": "END" }));
        assert!(text_of(&found).ends_with("\n\n## Page 1\n…\nthe end"));
        let nothing = answer(&json!({ "address": "https://a.org", "find": "nowhere" }));
        assert!(text_of(&nothing).ends_with("Nothing on this page fits \"nowhere\"."));
    }

    #[test]
    fn several_pages_come_together_even_if_one_is_missing() {
        let both = answer(&json!({ "addresses": ["https://a.org", "https://missing.org"] }));
        assert!(both["isError"].is_null());
        assert!(text_of(&both).ends_with("could not be read: nobody is there."));
        let none = answer(&json!({ "address": "https://missing.org" }));
        assert_eq!(none["isError"], true);
        assert_eq!(answer(&json!({}))["isError"], true);
    }

    #[test]
    fn a_question_for_humans_is_no_page() {
        let check = answer(&json!({ "address": "https://check.org" }));
        assert_eq!(check["isError"], true);
        assert!(text_of(&check).contains("`show_page`"));
    }

    #[test]
    fn a_page_can_be_looked_at() {
        let arguments = json!({ "address": "https://a.org", "as": "picture", "part": 2 });
        let picture = answer(&arguments);
        assert!(text_of(&picture).ends_with("Part 2 of 30, of which the first 2 can be seen"));
        assert_eq!(picture["content"][1]["data"], "BA==");
        assert_eq!(picture["content"][1]["mimeType"], "image/jpeg");
    }
}
