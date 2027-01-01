//! Fills fields, types, presses keys, selects and uploads.

use std::sync::Mutex;
use std::time::Instant;

use riggy_domain::clicking::{Press, Target};
use serde_json::{Value, json};

use super::{APPEAR, GONE, LOOK, REACH, Sheet};
use crate::web_pages::keys;
use crate::web_pages::tab::{Frame, text};

const FILL: &str = include_str!("../scripts/using/fill.js");
const LISTEN: &str = include_str!("../scripts/using/listen.js");
const FILLED: &str = include_str!("../scripts/using/filled.js");
const CHOOSE: &str = include_str!("../scripts/using/choose.js");
const CHECKED: &str = include_str!("../scripts/using/checked.js");

impl Sheet {
    /// Returns what the field contains then, if that is something else.
    pub fn fill(&mut self, target: &Target, wanted: &str) -> Result<Option<String>, String> {
        let until = Instant::now() + APPEAR;
        let element = loop {
            let element = self.element(target)?;
            let place = self
                .tab
                .on(&element, REACH, &[json!(false)])?
                .unwrap_or_default();
            match place["state"].as_str() {
                Some("ready") => break element,
                _ if Instant::now() < until => self.tab.wait(LOOK),
                Some("disabled") => {
                    return Err(
                        "it is switched off; maybe something else has to be filled in first".into(),
                    );
                }
                _ => return Err("it cannot be seen; maybe something has to be opened first".into()),
            }
        };
        let field = self.tab.on(&element, FILL, &[json!(wanted)])?.ok_or(GONE)?;
        match field["kind"].as_str() {
            Some("set") => {
                let value = text(&field["value"]);
                let kind = text(&field["type"]);
                if value.is_empty() && !wanted.is_empty() {
                    let form = match kind.as_str() {
                        "date" => "2027-01-31",
                        "time" => "14:30",
                        "month" => "2027-01",
                        "week" => "2027-W04",
                        "color" => "#ff8800",
                        _ => "2027-01-31T14:30",
                    };
                    return Err(format!(
                        "the field for a {kind} does not take that. Write it like {form}"
                    ));
                }
                return Ok((value != wanted).then_some(value));
            }
            Some("text") => {}
            Some("readonly") => return Err("the field cannot be changed".into()),
            _ => {
                return Err(format!(
                    "it is no field for text but {}; maybe `click`, `check` or `select` is meant",
                    text(&field["tag"])
                ));
            }
        }
        let filled = self.tab.on(&element, FILLED, &[json!(wanted)])?;
        // A page may put another field in its place at once.
        let Some(filled) = filled else {
            return Ok(None);
        };
        let value = text(&filled["value"]);
        if value.is_empty() && !wanted.is_empty() {
            return Err("nothing arrives in the field".into());
        }
        Ok((value.trim() != wanted.trim() && filled["secret"] != true).then_some(value))
    }

    /// Key by key, where the cursor is.
    pub fn type_text(&mut self, wanted: &str, front: &Mutex<()>) -> Result<(), String> {
        self.keys(wanted.chars().map(keys::typed).collect(), front)
    }

    /// One after the other, as in `ArrowDown Enter`.
    pub fn press_keys(&mut self, names: &str, front: &Mutex<()>) -> Result<(), String> {
        let names = names.split_whitespace();
        self.keys(names.map(keys::pressed).collect::<Result<_, _>>()?, front)
    }

    /// Keys only reach the tab in front, so it comes there for that long. `front` is held by whoever needs it.
    fn keys(&mut self, all: Vec<[Value; 2]>, front: &Mutex<()>) -> Result<(), String> {
        // The frame with the cursor, if it has a session of its own.
        let page = self.tab.page();
        let has_cursor = "() => document.hasFocus() && document.activeElement && !['BODY', 'IFRAME'].includes(document.activeElement.tagName)";
        let frames = self.frames().into_iter().map(|(frame, _)| frame).skip(1);
        let others: Vec<_> = frames
            .filter(|frame| frame.session != page.session)
            .collect();
        let own = others.into_iter().find(|frame| {
            let has = self.tab.script(frame, has_cursor, &[]);
            has.is_ok_and(|has| has == true)
        });
        let frame = own.unwrap_or(page);
        let _front = front.lock().unwrap();
        self.come_to_front(&frame)?;
        for event in all.into_iter().flatten() {
            self.tab.press(&frame, "Input.dispatchKeyEvent", event)?;
        }
        Ok(())
    }

    /// Returns when this document gets the keys.
    fn come_to_front(&mut self, frame: &Frame) -> Result<(), String> {
        let target = json!({ "targetId": self.tab.target });
        self.tab
            .devtools
            .call(None, "Target.activateTarget", target, APPEAR)?;
        self.tab.script(frame, LISTEN, &[])?;
        let until = Instant::now() + APPEAR;
        loop {
            for kind in ["rawKeyDown", "keyUp"] {
                let event = json!({ "type": kind, "key": "Shift", "code": "ShiftLeft", "windowsVirtualKeyCode": 16 });
                self.tab.press(frame, "Input.dispatchKeyEvent", event)?;
            }
            // In documents within this one of the same website the cursor may be, too; then nothing is heard here.
            let heard = self.tab.script(
                frame,
                "() => globalThis.riggyHeard || document.activeElement?.tagName === 'IFRAME'",
                &[],
            )?;
            if heard == true {
                return Ok(());
            }
            if Instant::now() >= until {
                return Err("the browser lets no keys through to the page".into());
            }
            self.tab.wait(LOOK / 2);
        }
    }

    /// Returns what was chosen, if its name is another one.
    pub fn select(&mut self, target: &Target, wanted: &str) -> Result<Option<String>, String> {
        let until = Instant::now() + APPEAR;
        loop {
            let element = self.element(target)?;
            let choice = self
                .tab
                .on(&element, CHOOSE, &[json!(wanted)])?
                .ok_or(GONE)?;
            match choice["kind"].as_str() {
                Some("chosen") => {
                    let label = text(&choice["label"]);
                    return Ok((label != wanted).then_some(label));
                }
                // Some lists get their entries from the net.
                _ if Instant::now() < until && choice["kind"] != "none" => self.tab.wait(LOOK),
                Some("missing") => {
                    let entries = choice["entries"].as_array().into_iter().flatten();
                    let entries: Vec<_> = entries.map(text).collect();
                    return Err(format!(
                        "the list has no such entry. It has {}: {}",
                        choice["all"],
                        entries.join(" | ")
                    ));
                }
                Some("disabled") => return Err("the list is switched off".into()),
                _ => {
                    return Err(
                        "it is no list of HTML. Open it with `click`, then click the entry".into(),
                    );
                }
            }
        }
    }

    pub fn check(&mut self, target: &Target, on: bool) -> Result<(), String> {
        let element = self.element(target)?;
        let state = |sheet: &mut Self| {
            sheet
                .tab
                .on(&element, CHECKED, &[])
                .map(Option::unwrap_or_default)
        };
        let before = state(self)?;
        if before.is_null() {
            return Err("it is nothing that can be ticked; maybe `click` is meant".into());
        }
        if before == on {
            return Ok(());
        }
        self.click(target, Press::Once)?;
        self.tab.wait(LOOK);
        let after = state(self)?;
        if after.is_null() || after == on {
            return Ok(());
        }
        Err(match on {
            true => "it is still not ticked".into(),
            false => "it is still ticked; of round ones, one always is".into(),
        })
    }

    pub fn upload(&mut self, target: &Target, files: &[String]) -> Result<(), String> {
        for file in files {
            let path = std::path::Path::new(file);
            if !path.is_absolute() || !path.is_file() {
                return Err(format!(
                    "there is no file {file}; it has to be a whole path"
                ));
            }
        }
        let element = self.element(target)?;
        let wanted = json!({ "files": files, "backendNodeId": element.node });
        let set = self
            .tab
            .call(&element.frame.session, "DOM.setFileInputFiles", wanted);
        set.map(drop)
            .map_err(|_| "it is no field for files; try `upload \"input[type=file]\" …`".into())
    }
}
