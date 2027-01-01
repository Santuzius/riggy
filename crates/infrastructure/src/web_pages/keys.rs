//! Keys as browsers want to hear of them.

use serde_json::{Value, json};

const SHIFT: u32 = 8;
/// As agents write them, with their bit in the protocol.
const MODIFIERS: [(&str, u32); 8] = [
    ("alt", 1),
    ("control", 2),
    ("ctrl", 2),
    // The usual one of this desktop, in Playwright's words.
    ("controlormeta", 2),
    ("meta", 4),
    ("cmd", 4),
    ("super", 4),
    ("shift", SHIFT),
];
/// Keys without a letter: name, number, and what they enter.
const NAMED: [(&str, u32, &str); 16] = [
    ("Enter", 13, "\r"),
    ("Tab", 9, ""),
    ("Escape", 27, ""),
    ("Backspace", 8, ""),
    ("Delete", 46, ""),
    ("Insert", 45, ""),
    ("Home", 36, ""),
    ("End", 35, ""),
    ("PageUp", 33, ""),
    ("PageDown", 34, ""),
    ("ArrowLeft", 37, ""),
    ("ArrowUp", 38, ""),
    ("ArrowRight", 39, ""),
    ("ArrowDown", 40, ""),
    ("Space", 32, " "),
    ("ContextMenu", 93, ""),
];
const SHORT: [(&str, &str); 7] = [
    ("esc", "Escape"),
    ("return", "Enter"),
    ("del", "Delete"),
    ("left", "ArrowLeft"),
    ("up", "ArrowUp"),
    ("right", "ArrowRight"),
    ("down", "ArrowDown"),
];

/// The two events of a key such as `Enter` or `Control+a`.
pub(super) fn pressed(keys: &str) -> Result<[Value; 2], String> {
    // A plus sign can be the key itself.
    let (modifiers, key) = match keys.strip_suffix('+') {
        Some(rest) => (rest.trim_end_matches('+'), "+"),
        None => keys.rsplit_once('+').unwrap_or(("", keys)),
    };
    let mut bits = 0;
    for name in modifiers.split('+').filter(|name| !name.is_empty()) {
        let known = MODIFIERS
            .iter()
            .find(|(known, _)| name.eq_ignore_ascii_case(known));
        bits |= known
            .ok_or_else(|| format!("there is no key {name:?} to hold"))?
            .1;
    }
    let short = SHORT
        .iter()
        .find(|(short, _)| key.eq_ignore_ascii_case(short));
    let key = short.map_or(key, |(_, name)| name);
    let named = NAMED
        .iter()
        .find(|(name, ..)| key.eq_ignore_ascii_case(name));
    if let Some(&(name, number, enters)) = named {
        let key = if name == "Space" { " " } else { name };
        return Ok(events(key, name, number, enters, bits));
    }
    if let Some(number) = function_key(key) {
        let name = format!("F{number}");
        return Ok(events(&name, &name, 111 + number, "", bits));
    }
    let mut letters = key.chars();
    match (letters.next(), letters.next()) {
        (Some(letter), None) => Ok(letter_pressed(letter, bits)),
        _ => Err(format!(
            "there is no key {key:?}. Names are Enter, Tab, Escape, ArrowDown and the like, or a letter"
        )),
    }
}

/// The events of entering a letter.
pub(super) fn typed(letter: char) -> [Value; 2] {
    match letter {
        '\n' => events("Enter", "Enter", 13, "\r", 0),
        '\t' => events("Tab", "Tab", 9, "", 0),
        letter => letter_pressed(letter, 0),
    }
}

fn letter_pressed(letter: char, bits: u32) -> [Value; 2] {
    let letter = match bits & SHIFT {
        0 => letter,
        _ => letter.to_uppercase().next().unwrap_or(letter),
    };
    let upper = letter.to_ascii_uppercase();
    let (code, number) = match upper {
        'A'..='Z' => (format!("Key{upper}"), upper as u32),
        '0'..='9' => (format!("Digit{upper}"), upper as u32),
        ' ' => ("Space".into(), 32),
        _ => (String::new(), 0),
    };
    let text = letter.to_string();
    events(&text, &code, number, &text, bits)
}

fn events(key: &str, code: &str, number: u32, enters: &str, bits: u32) -> [Value; 2] {
    // With Control and the like a key does something instead of entering its letter.
    let text = if bits & !SHIFT == 0 { enters } else { "" };
    let event = |kind: &str| json!({ "type": kind, "key": key, "code": code, "windowsVirtualKeyCode": number, "modifiers": bits });
    let mut down = event(if text.is_empty() {
        "rawKeyDown"
    } else {
        "keyDown"
    });
    if !text.is_empty() {
        down["text"] = text.into();
    }
    [down, event("keyUp")]
}

fn function_key(key: &str) -> Option<u32> {
    let number = key.strip_prefix(['F', 'f'])?.parse().ok()?;
    (1..=12).contains(&number).then_some(number)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_known_by_their_names() {
        let [down, up] = pressed("Enter").unwrap();
        assert_eq!(
            (&down["type"], &down["text"]),
            (&json!("keyDown"), &json!("\r"))
        );
        assert_eq!(up["type"], "keyUp");
        let [down, _] = pressed("ctrl+a").unwrap();
        assert_eq!(
            (&down["type"], &down["modifiers"]),
            (&json!("rawKeyDown"), &json!(2))
        );
        assert_eq!(down["code"], "KeyA");
        assert!(down.get("text").is_none());
        assert_eq!(pressed("Shift+a").unwrap()[0]["text"], "A");
        assert_eq!(pressed("esc").unwrap()[0]["key"], "Escape");
        assert_eq!(pressed("F5").unwrap()[0]["windowsVirtualKeyCode"], 116);
        assert_eq!(pressed("+").unwrap()[0]["text"], "+");
        assert_eq!(pressed("Control++").unwrap()[0]["modifiers"], 2);
        assert!(pressed("Foo").is_err());
        assert!(pressed("Foo+a").is_err());
        assert_eq!(typed('ä')[0]["text"], "ä");
    }
}
