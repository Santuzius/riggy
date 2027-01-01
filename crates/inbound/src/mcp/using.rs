//! The tool `browser`: uses web pages in the agent browser with Riggy's own hands.

use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use riggy_domain::clicking::{Course, Gain, Step};
use riggy_domain::ports::Hands;
use riggy_domain::settings::Settings;
use serde_json::{Value, json};

use super::{Effect, annotations, commands, failed};

pub const NAME: &str = "browser";
/// How many lines of a list are returned, unless all are wanted.
const LINES: usize = 150;
const ALL_LINES: usize = 1500;

pub fn tool() -> Value {
    json!({
        "name": NAME,
        "description": r#"Uses web pages in the agent browser: one command per line, done in order until one fails. Put all steps you can foresee in one call. Afterwards you get what has changed on the page (+ new or different, - gone).
goto <address> | back | forward | reload
snapshot [-i] [<target>]   lists the page, with -i only what can be used: e5 textbox "Name" = "Ada"
find "<text>"   only the lines with it
click <target> [--double|--right]
fill <target> "<text>" [--submit]   replaces what is in the field
select <target> "<entry>" | check <target> | uncheck <target>
press <key>   such as Enter or Control+a
type "<text>"   key by key, where the cursor is
wait <ms> | wait --text "<text>" | wait <target>
get text|value|url|title|count [<target>] [--max all]
tab list | tab new [<address>] | tab select <N> | tab close [<N>]
scroll down|up|<target> | hover <target> | drag <target> <target> | upload <target> "<path>"
dialog accept ["<text>"] | dialog dismiss   before the step that makes the page ask
eval <JavaScript>   runs in the page
screenshot [<target>]   then also `click <x>,<y>` with a point of the picture. Only if the list does not show what you need.
Targets: e5 from the list, getByLabel('Name'), getByRole('button', { name: 'Send' }), getByText('…'), getByPlaceholder('…') or CSS. Names may be parts."#,
        "inputSchema": {
            "type": "object",
            "properties": {
                "commands": { "type": "string", "description": "The commands, one per line." },
            },
            "required": ["commands"],
        },
        "annotations": annotations(Effect::Anything),
    })
}

/// What the tool returns for these arguments.
pub fn use_pages(hands: &dyn Hands, settings: &Settings, arguments: &Value) -> Value {
    let steps = match commands::steps(arguments["commands"].as_str().unwrap_or_default()) {
        Ok(steps) => steps,
        Err(reason) => return failed(reason),
    };
    let (lines, steps): (Vec<_>, Vec<_>) = steps.into_iter().unzip();
    let course = hands.perform(&settings.browser, &steps);
    let (text, pictures) = told(&lines, &steps, &course);
    let mut content = vec![json!({ "type": "text", "text": text })];
    content.extend(pictures.iter().map(|picture| {
        json!({ "type": "image", "data": BASE64_STANDARD.encode(picture), "mimeType": "image/jpeg" })
    }));
    json!({ "content": content, "isError": course.gains.iter().any(Result::is_err) })
}

/// The course of the steps as an agent reads it, and its pictures. What went well without bringing anything is only counted.
fn told<'a>(lines: &[String], steps: &[Step], course: &'a Course) -> (String, Vec<&'a [u8]>) {
    let mut told = Vec::new();
    let mut pictures = Vec::new();
    let mut done = 0;
    let end_done = |done: &mut usize, told: &mut Vec<String>| match std::mem::take(done) {
        0 => {}
        1 => told.push("✓ 1 step".into()),
        count => told.push(format!("✓ {count} steps")),
    };
    for (at, gain) in course.gains.iter().enumerate() {
        let line = short(&lines[at]);
        match gain {
            Ok(Gain::Nothing) => {
                done += 1;
                continue;
            }
            _ => end_done(&mut done, &mut told),
        }
        told.push(match gain {
            Ok(Gain::Nothing) => continue,
            Ok(Gain::Text(text)) if text.contains('\n') => format!("✓ {line}:\n{text}"),
            Ok(Gain::Text(text)) => format!("✓ {line}: {text}"),
            Ok(Gain::Picture(picture)) => {
                pictures.push(picture.as_slice());
                format!("✓ {line}: picture {}", pictures.len())
            }
            Ok(Gain::Outline(outline)) => {
                let whole = matches!(steps[at], Step::Look { whole: true, .. });
                let (list, more) = outline.told(if whole { ALL_LINES } else { LINES });
                let list = match list.is_empty() {
                    true => "nothing".into(),
                    false => list,
                };
                let more = match more {
                    0 => String::new(),
                    more => format!("\n… {more} more: look for one with `find \"words\"`, or see all with `--max all`"),
                };
                format!("✓ {line}:\n{list}{more}")
            }
            Err(reason) => {
                let left = steps.len() - at - 1;
                let left = match left {
                    0 => String::new(),
                    1 => " The step after it was not done.".into(),
                    left => format!(" The {left} steps after it were not done."),
                };
                let end = if reason.ends_with(['.', '…']) || reason.contains('\n') { "" } else { "." };
                format!("✗ {line}: {reason}{end}{left}")
            }
        });
    }
    end_done(&mut done, &mut told);
    told.extend(course.notes.iter().map(|note| format!("Note: {note}")));
    if let Some(place) = &course.place {
        told.push(format!("Page: {} \"{}\"", place.address, place.title));
        // A list that was asked for last says it already.
        let is_told = matches!(course.gains.last(), Some(Ok(Gain::Outline(_))));
        if let Some(changes) = place.changes.as_ref().filter(|_| !is_told) {
            told.push(
                changes
                    .told()
                    .unwrap_or_else(|| "Nothing has changed on it.".into()),
            );
        }
    }
    (told.join("\n"), pictures)
}

/// The agent knows its commands, so the beginning is enough.
fn short(line: &str) -> String {
    match line.char_indices().nth(60) {
        Some((end, _)) => format!("{}…", &line[..end]),
        None => line.into(),
    }
}

#[cfg(test)]
mod tests {
    use riggy_domain::clicking::Place;
    use riggy_domain::outline::{Changes, Item, Outline};

    use super::*;

    fn list(name: &str) -> Outline {
        Outline {
            items: vec![Item {
                mark: Some(1),
                role: "button".into(),
                name: name.into(),
                ..Item::default()
            }],
        }
    }

    fn place(changes: Option<Changes>) -> Option<Place> {
        Some(Place {
            address: "https://example.org".into(),
            title: "Example".into(),
            changes,
        })
    }

    fn told_of(commands: &str, course: &Course) -> String {
        let (lines, steps): (Vec<_>, Vec<_>) =
            commands::steps(commands).unwrap().into_iter().unzip();
        told(&lines, &steps, course).0
    }

    #[test]
    fn what_went_well_is_short_and_what_failed_is_explained() {
        let course = Course {
            gains: vec![
                Ok(Gain::Nothing),
                Ok(Gain::Nothing),
                Ok(Gain::Text("2".into())),
                Err("it is switched off".into()),
            ],
            notes: vec!["A tab.".into()],
            place: place(Some(Changes::Parts {
                new: vec!["text \"Thank you\"".into()],
                gone: Vec::new(),
            })),
        };
        let commands = "fill e1 \"a\"\ncheck e2\nget count a\nclick e3\nclick e4\nclick e5";
        assert_eq!(
            told_of(commands, &course),
            "✓ 2 steps\n✓ get count a: 2\n✗ click e3: it is switched off. The 2 steps after it were not done.\nNote: A tab.\nPage: https://example.org \"Example\"\n+ text \"Thank you\""
        );
    }

    #[test]
    fn a_list_that_was_asked_for_is_not_told_twice() {
        let course = Course {
            gains: vec![Ok(Gain::Nothing), Ok(Gain::Outline(list("Send")))],
            notes: Vec::new(),
            place: place(Some(Changes::Page(list("Send")))),
        };
        assert_eq!(
            told_of("goto example.org\nsnapshot -i", &course),
            "✓ 1 step\n✓ snapshot -i:\ne1 button \"Send\"\nPage: https://example.org \"Example\""
        );
    }
}
