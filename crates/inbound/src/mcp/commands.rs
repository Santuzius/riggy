//! The language in which an agent says what to do on a web page, one command per line. It is the one of Browser MCP and close to Playwright's, which agents know.

use riggy_domain::clicking::{Awaited, By, Detail, Name, Press, Step, Target, Which};

/// All commands, for an agent that has used another one.
const COMMANDS: &str = "goto, back, forward, reload, click, fill, type, press, select, check, uncheck, hover, drag, scroll, upload, dialog, wait, tab, snapshot, find, get, screenshot, eval";

/// The steps with the line each comes from. An error names the line.
pub fn steps(commands: &str) -> Result<Vec<(String, Step)>, String> {
    let lines = commands.lines().map(str::trim);
    let lines = lines.filter(|line| !line.is_empty() && !line.starts_with('#'));
    let steps: Result<Vec<_>, _> = lines
        .map(|line| match step(line) {
            Ok(step) => Ok((line.to_owned(), step)),
            Err(reason) => Err(format!("`{line}`: {reason} Nothing was done.")),
        })
        .collect();
    steps.and_then(|steps| match steps.is_empty() {
        true => Err(format!("`commands` is empty. There are: {COMMANDS}.")),
        false => Ok(steps),
    })
}

fn step(line: &str) -> Result<Step, String> {
    let (command, rest) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
    let rest = rest.trim();
    if command == "eval" {
        let code = unquoted(rest);
        return match code.is_empty() {
            true => Err("the JavaScript is missing.".into()),
            false => Ok(Step::Run(code)),
        };
    }
    let mut words = words(rest)?;
    let mut flag = |name: &str| {
        let before = words.len();
        words.retain(|word| word.is_quoted || word.text != name);
        words.len() < before
    };
    Ok(match command {
        "goto" | "open" => Step::Go(address(&words)?),
        "back" => Step::Back,
        "forward" => Step::Forward,
        "reload" => Step::Reload,
        "click" => {
            let press = match (flag("--double"), flag("--right")) {
                (true, _) => Press::Twice,
                (_, true) => Press::Right,
                _ => Press::Once,
            };
            Step::Click(target(&words)?, press)
        }
        "dblclick" => Step::Click(target(&words)?, Press::Twice),
        "hover" => Step::Hover(target(&words)?),
        "fill" => {
            let submit = flag("--submit");
            let (target, text) = target_and_text(&words)?;
            Step::Fill {
                target,
                text,
                submit,
            }
        }
        "type" => Step::Type(joined(&words)),
        "press" => match joined(&words) {
            keys if keys.is_empty() => return Err("the key is missing.".into()),
            keys => Step::Press(keys),
        },
        "select" => {
            let (target, text) = target_and_text(&words)?;
            Step::Select(target, text)
        }
        "check" => Step::Check(target(&words)?, true),
        "uncheck" => Step::Check(target(&words)?, false),
        "drag" => match words.as_slice() {
            [from, to] => Step::Drag(one(from)?, one(to)?),
            [from, arrow, to] if arrow.text == "to" => Step::Drag(one(from)?, one(to)?),
            _ => return Err("it needs two targets, CSS with spaces in quotes.".into()),
        },
        "scroll" => match words.first().map(|word| word.text.as_str()) {
            None | Some("down") => Step::Scroll(Err(true)),
            Some("up") => Step::Scroll(Err(false)),
            Some(_) => Step::Scroll(Ok(target(&words)?)),
        },
        "upload" => {
            let (field, files) = words.split_first().ok_or("the target is missing.")?;
            if files.is_empty() {
                return Err("the path of the file is missing.".into());
            }
            let files = files.iter().map(|file| file.text.clone()).collect();
            Step::Upload(one(field)?, files)
        }
        "dialog" => {
            let (answer, text) = words.split_first().ok_or("`accept` or `dismiss`?")?;
            let is_yes = match answer.text.as_str() {
                "accept" => true,
                "dismiss" => false,
                _ => return Err("`accept` or `dismiss`?".into()),
            };
            Step::Dialog(is_yes, (!text.is_empty()).then(|| joined(text)))
        }
        "wait" => {
            let by_text = flag("--text");
            let wanted = joined(&words);
            Step::Wait(match wanted.parse() {
                _ if by_text => Awaited::Text(wanted),
                Ok(time) => Awaited::Time(time),
                Err(_) => Awaited::Element(target(&words)?),
            })
        }
        "tab" => tab(&words)?,
        "snapshot" => {
            let usable = flag("-i") || flag("--interactive");
            let whole = most(&mut words)?;
            let target = (!words.is_empty()).then(|| target(&words)).transpose()?;
            Step::Look {
                target,
                usable,
                whole,
            }
        }
        "find" => match joined(&words) {
            text if text.is_empty() => return Err("the text is missing.".into()),
            text => Step::Find(text),
        },
        "get" => {
            let whole = most(&mut words)?;
            let (what, rest) = words
                .split_first()
                .ok_or("what? text, value, count, url or title.")?;
            let detail = match what.text.as_str() {
                "text" => Detail::Text(whole),
                "value" => Detail::Value,
                "count" => Detail::Count,
                "url" => Detail::Address,
                "title" => Detail::Title,
                _ => return Err("there are text, value, count, url and title.".into()),
            };
            let target = (!rest.is_empty()).then(|| target(rest)).transpose()?;
            if target.is_none() && matches!(detail, Detail::Value | Detail::Count) {
                return Err("the target is missing.".into());
            }
            Step::Get(detail, target)
        }
        "screenshot" => {
            let target = (!words.is_empty()).then(|| target(&words)).transpose()?;
            Step::Picture(target)
        }
        _ => return Err(format!("there is no such command. There are: {COMMANDS}.")),
    })
}

fn tab(words: &[Word]) -> Result<Step, String> {
    let number = |word: &Word| {
        word.text
            .parse()
            .map_err(|_| "the tab is missing, a number from `tab list`.".to_owned())
    };
    match words {
        [] => Ok(Step::Tabs),
        [what, rest @ ..] => match (what.text.as_str(), rest) {
            ("list", _) => Ok(Step::Tabs),
            ("new", []) => Ok(Step::OpenTab(None)),
            ("new", address) => Ok(Step::OpenTab(Some(self::address(address)?))),
            ("select", [tab, ..]) => Ok(Step::UseTab(number(tab)?)),
            ("close", []) => Ok(Step::CloseTab(None)),
            ("close", [tab, ..]) => Ok(Step::CloseTab(Some(number(tab)?))),
            _ => Err(
                "there are `tab list`, `tab new [address]`, `tab select N` and `tab close [N]`."
                    .into(),
            ),
        },
    }
}

/// Takes `--max all` out, and says whether it was there. Other limits are not needed.
fn most(words: &mut Vec<Word>) -> Result<bool, String> {
    for name in ["--max", "--depth"] {
        let Some(at) = words
            .iter()
            .position(|word| !word.is_quoted && word.text == name)
        else {
            continue;
        };
        if at + 1 >= words.len() {
            return Err(format!("the number after {name} is missing."));
        }
        words.remove(at);
        let value = words.remove(at);
        if name == "--max" {
            return Ok(value.text == "all");
        }
    }
    Ok(false)
}

/// Only web pages; the user's files are not for websites, nor are the browser's own pages for agents.
fn address(words: &[Word]) -> Result<String, String> {
    let address = joined(words);
    if address.is_empty() {
        return Err("the address is missing.".into());
    }
    let (scheme, rest) = address.split_once(':').unwrap_or_default();
    let is_web = ["http", "https"]
        .iter()
        .any(|web| scheme.eq_ignore_ascii_case(web));
    let has_port = rest.starts_with(|c: char| c.is_ascii_digit());
    let address = if is_web {
        address
    } else if !scheme.is_empty() && !has_port {
        return Err("only addresses with http:// or https:// can be opened.".into());
    } else if ["localhost", "127."]
        .iter()
        .any(|own| address.starts_with(own))
    {
        format!("http://{address}")
    } else {
        format!("https://{address}")
    };
    if address.contains(|c: char| c.is_whitespace() || c.is_control()) {
        return Err("there is a space in the address.".into());
    }
    Ok(address)
}

/// What comes first, and the text after it, in quotes or not.
fn target_and_text(words: &[Word]) -> Result<(Target, String), String> {
    let (first, rest) = words.split_first().ok_or("the target is missing.")?;
    if rest.is_empty() {
        return Err("the text after the target is missing.".into());
    }
    // A selector with spaces and without quotes: the text is then what stands in quotes at the end.
    if let (true, false, Some(last)) = (rest.len() > 1, first.is_quoted, rest.last())
        && last.is_quoted
        && rest[..rest.len() - 1].iter().all(|word| !word.is_quoted)
    {
        return Ok((target(&words[..words.len() - 1])?, last.text.clone()));
    }
    Ok((one(first)?, joined(rest)))
}

fn target(words: &[Word]) -> Result<Target, String> {
    match words {
        [] => Err("the target is missing, such as e5 or getByLabel('Name').".into()),
        [word] => one(word),
        words => named(&joined(words)),
    }
}

fn one(word: &Word) -> Result<Target, String> {
    named(&word.text)
}

fn named(text: &str) -> Result<Target, String> {
    let text = text.trim().trim_start_matches("page.");
    let text = text
        .strip_prefix("[ref=")
        .and_then(|text| text.strip_suffix(']'))
        .or(text.strip_prefix('@'))
        .unwrap_or(text);
    if let Some(mark) = text
        .strip_prefix('e')
        .and_then(|number| number.parse().ok())
    {
        return Ok(Target::only(By::Mark(mark)));
    }
    if let Some((x, y)) = text.split_once(',')
        && let (Ok(x), Ok(y)) = (x.trim().parse(), y.trim().parse())
    {
        return Ok(Target::only(By::Spot(x, y)));
    }
    if let Some(words) = text.strip_prefix("text=") {
        return Ok(Target::only(By::Text(name(&unquoted(words), false))));
    }
    match text.strip_prefix("getBy").or(text.strip_prefix("locator(")) {
        Some(_) => located(text),
        None => Ok(Target::only(By::Css(text.into()))),
    }
}

fn name(text: &str, is_exact: bool) -> Name {
    Name {
        text: text.into(),
        is_exact,
    }
}

/// From Playwright's way of writing it, such as `getByRole('button', { name: 'Go', exact: true }).first()`.
fn located(text: &str) -> Result<Target, String> {
    let fault = || {
        format!(
            "`{text}` is not understood. Write it like getByRole('button', {{ name: 'Go' }}) or getByLabel('Email')."
        )
    };
    let (method, rest) = text.split_once('(').ok_or_else(fault)?;
    let mut reader = Characters::new(rest);
    let first = reader.string().ok_or_else(fault)?;
    let mut wanted = None;
    let mut is_exact = false;
    reader.skip(&[',', ' ']);
    if reader.take('{') {
        loop {
            reader.skip(&[',', ' ']);
            if reader.take('}') {
                break;
            }
            let key = reader.word();
            reader.skip(&[':', ' ']);
            match key.as_str() {
                "name" => wanted = Some(reader.string().ok_or_else(fault)?),
                "exact" => is_exact = reader.word() == "true",
                _ => return Err(fault()),
            }
        }
    }
    reader.skip(&[' ']);
    if !reader.take(')') {
        return Err(fault());
    }
    let which = match reader.rest().trim() {
        "" => Which::Only,
        ".first()" => Which::Number(0),
        ".last()" => Which::Last,
        other => {
            let number = other.strip_prefix(".nth(");
            let number = number.and_then(|number| number.strip_suffix(')'));
            Which::Number(
                number
                    .and_then(|number| number.parse().ok())
                    .ok_or_else(fault)?,
            )
        }
    };
    let attribute = |attribute, value: &str| By::Attribute {
        attribute,
        value: name(value, is_exact),
    };
    let by = match method {
        "getByRole" => By::Role {
            role: first.to_lowercase(),
            name: wanted.map(|wanted| name(&wanted, is_exact)),
        },
        "getByLabel" => By::Label(name(&first, is_exact)),
        "getByText" => By::Text(name(&first, is_exact)),
        "getByPlaceholder" => attribute("placeholder", &first),
        "getByTitle" => attribute("title", &first),
        "getByAltText" => attribute("alt", &first),
        "getByTestId" => By::Attribute {
            attribute: "data-testid",
            value: name(&first, true),
        },
        "locator" => By::Css(first),
        _ => return Err(fault()),
    };
    Ok(Target { by, which })
}

#[derive(Clone, Debug)]
struct Word {
    text: String,
    is_quoted: bool,
}

fn joined(words: &[Word]) -> String {
    let words: Vec<_> = words.iter().map(|word| word.text.as_str()).collect();
    words.join(" ")
}

/// Splits at spaces, but not within quotes and brackets.
fn words(text: &str) -> Result<Vec<Word>, String> {
    let mut reader = Characters::new(text);
    let mut words = Vec::new();
    loop {
        reader.skip(&[' ', '\t']);
        let Some(first) = reader.peek() else {
            return Ok(words);
        };
        if matches!(first, '"' | '\'') {
            let text = reader
                .string()
                .ok_or("a quotation mark is missing at the end.")?;
            words.push(Word {
                text,
                is_quoted: true,
            });
            continue;
        }
        let mut word = String::new();
        let mut depth = 0;
        while let Some(next) = reader.peek() {
            match next {
                c if c.is_whitespace() && depth == 0 => break,
                '"' | '\'' if depth > 0 => {
                    word += reader
                        .raw_string()
                        .ok_or("a quotation mark is missing at the end.")?;
                    continue;
                }
                '(' | '[' | '{' => depth += 1,
                ')' | ']' | '}' => depth = i32::max(depth - 1, 0),
                _ => {}
            }
            word.push(next);
            reader.take(next);
        }
        words.push(Word {
            text: word,
            is_quoted: false,
        });
    }
}

/// Without the quotes around it, if there are any.
fn unquoted(text: &str) -> String {
    let mut reader = Characters::new(text);
    match reader.string() {
        Some(inner) if reader.rest().trim().is_empty() => inner,
        _ => text.into(),
    }
}

struct Characters<'a> {
    left: &'a str,
}

impl<'a> Characters<'a> {
    fn new(text: &'a str) -> Self {
        Self { left: text }
    }

    fn peek(&self) -> Option<char> {
        self.left.chars().next()
    }

    fn take(&mut self, wanted: char) -> bool {
        match self.left.strip_prefix(wanted) {
            Some(left) => {
                self.left = left;
                true
            }
            None => false,
        }
    }

    fn skip(&mut self, unwanted: &[char]) {
        self.left = self.left.trim_start_matches(unwanted);
    }

    fn rest(&self) -> &'a str {
        self.left
    }

    /// Letters only.
    fn word(&mut self) -> String {
        let end = self.left.find(|c: char| !c.is_ascii_alphabetic());
        let (word, left) = self.left.split_at(end.unwrap_or(self.left.len()));
        self.left = left;
        word.into()
    }

    /// The text in quotes that begins here, with its quotes; none if it does not end.
    fn raw_string(&mut self) -> Option<&'a str> {
        let quote = self.peek().filter(|c| matches!(c, '"' | '\'' | '`'))?;
        let mut is_escaped = false;
        let (end, _) = self.left.char_indices().skip(1).find(|&(_, c)| {
            let ends = c == quote && !is_escaped;
            is_escaped = c == '\\' && !is_escaped;
            ends
        })?;
        let (raw, left) = self.left.split_at(end + quote.len_utf8());
        self.left = left;
        Some(raw)
    }

    /// The same without its quotes.
    fn string(&mut self) -> Option<String> {
        let raw = self.raw_string()?;
        let mut text = String::new();
        let mut inner = raw[1..raw.len() - 1].chars();
        while let Some(c) = inner.next() {
            match c {
                '\\' => match inner.next() {
                    Some('n') => text.push('\n'),
                    Some('t') => text.push('\t'),
                    Some(c) if matches!(c, '"' | '\'' | '`' | '\\') => text.push(c),
                    // Something else, such as a selector with an escaped colon.
                    Some(c) => text.extend(['\\', c]),
                    None => text.push('\\'),
                },
                c => text.push(c),
            }
        }
        Some(text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn one_step(line: &str) -> Step {
        let steps = steps(line).unwrap();
        assert_eq!(steps.len(), 1, "{line}");
        steps[0].1.clone()
    }

    fn label(text: &str) -> Target {
        Target::only(By::Label(name(text, false)))
    }

    #[test]
    fn targets_are_understood_in_all_their_forms() {
        let click = |target: &str| match one_step(&format!("click {target}")) {
            Step::Click(target, Press::Once) => target,
            other => panic!("{other:?}"),
        };
        assert_eq!(click("e12"), Target::only(By::Mark(12)));
        assert_eq!(click("[ref=e12]"), Target::only(By::Mark(12)));
        assert_eq!(click("640,320"), Target::only(By::Spot(640, 320)));
        assert_eq!(click("640, 320"), Target::only(By::Spot(640, 320)));
        assert_eq!(click("getByLabel('Your name')"), label("Your name"));
        assert_eq!(
            click("getByRole('Button', { name: \"Don't\", exact: true }).nth(2)"),
            Target {
                by: By::Role {
                    role: "button".into(),
                    name: Some(name("Don't", true)),
                },
                which: Which::Number(2),
            }
        );
        assert_eq!(
            click("getByTestId(\"send\").last()"),
            Target {
                by: By::Attribute {
                    attribute: "data-testid",
                    value: name("send", true),
                },
                which: Which::Last,
            }
        );
        let css = |text: &str| Target::only(By::Css(text.into()));
        assert_eq!(click("form > button.main"), css("form > button.main"));
        assert_eq!(click("\"form > button\""), css("form > button"));
        assert_eq!(click("input[name=\"a b\"]"), css("input[name=\"a b\"]"));
        assert!(steps("click getByLabel('Name'").is_err());
        assert!(steps("click getByLabel(Name)").is_err());
    }

    #[test]
    fn texts_are_read_with_and_without_quotes() {
        let fill = |line: &str| match one_step(line) {
            Step::Fill {
                target,
                text,
                submit,
            } => (target, text, submit),
            other => panic!("{other:?}"),
        };
        assert_eq!(
            fill("fill getByLabel('Name') \"Ada \\\"A\\\" L.\" --submit"),
            (label("Name"), "Ada \"A\" L.".into(), true)
        );
        assert_eq!(
            fill("fill e5 two words"),
            (Target::only(By::Mark(5)), "two words".into(), false)
        );
        assert_eq!(
            fill("fill form input.name \"Ada\""),
            (
                Target::only(By::Css("form input.name".into())),
                "Ada".into(),
                false
            )
        );
        assert_eq!(fill("fill e5 \"\"").1, "");
        assert_eq!(fill("fill e5 \"--submit\"").1, "--submit");
        assert!(steps("fill e5").is_err());
    }

    #[test]
    fn several_lines_are_several_steps_and_a_wrong_one_stops_them_all() {
        let lines = "goto example.org\n\n# comment\nsnapshot -i\nget text --max all\nwait 500\nwait --text \"Thank you\"\ntab new";
        let steps: Vec<_> = self::steps(lines).unwrap();
        let steps: Vec<_> = steps.into_iter().map(|(_, step)| step).collect();
        assert_eq!(
            steps,
            [
                Step::Go("https://example.org".into()),
                Step::Look {
                    target: None,
                    usable: true,
                    whole: false,
                },
                Step::Get(Detail::Text(true), None),
                Step::Wait(Awaited::Time(500)),
                Step::Wait(Awaited::Text("Thank you".into())),
                Step::OpenTab(None),
            ]
        );
        let reason = self::steps("click e1\nklick e2").unwrap_err();
        assert!(reason.contains("`klick e2`") && reason.contains("Nothing was done"));
    }

    #[test]
    fn only_web_pages_can_be_opened() {
        assert!(steps("goto file:///etc/passwd").is_err());
        assert!(steps("goto chrome://settings").is_err());
        assert!(steps("tab new javascript:alert(1)").is_err());
        assert_eq!(
            one_step("goto localhost:8080/a"),
            Step::Go("http://localhost:8080/a".into())
        );
        assert_eq!(
            one_step("goto http://127.0.0.1:1"),
            Step::Go("http://127.0.0.1:1".into())
        );
    }

    #[test]
    fn scripts_are_taken_as_they_are() {
        let code = "() => document.querySelector('a').textContent";
        assert_eq!(one_step(&format!("eval {code}")), Step::Run(code.into()));
        assert_eq!(
            one_step(&format!("eval \"{code}\"")),
            Step::Run(code.into())
        );
    }
}
