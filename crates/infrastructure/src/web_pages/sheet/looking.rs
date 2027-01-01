//! What the agent gets to see: lists, details, pictures and answers of scripts.

use std::sync::Mutex;
use std::time::Duration;

use riggy_domain::clicking::{By, Detail, Target};
use riggy_domain::outline::Outline;
use serde_json::{Value, json};

use super::finding::Found;
use super::{LOAD, REACH, Sheet};
use crate::web_pages::outlining::is_usable;
use crate::web_pages::tab::{Element, text};

/// Pictures are not wider than this, which is enough to read and costs agents less.
const WIDEST: f64 = 1280.0;
/// How many letters of a text are returned unless all are wanted, and how many at most.
const TEXT: usize = 4_000;
const WHOLE: usize = 60_000;

/// What the points of the last picture stand for.
pub(super) struct Shot {
    pub(super) left: f64,
    pub(super) top: f64,
    /// Its pixels per pixel of the page.
    pub(super) scale: f64,
}

impl Sheet {
    /// What is on the page, with a mark for everything that can be used. The mark of an element stays the same as long as it is there.
    pub fn outline(&mut self) -> Result<Outline, String> {
        let found = self.found()?;
        Ok(self.with_marks(found))
    }

    fn with_marks(&mut self, found: Found) -> Outline {
        let items = found.into_iter().map(|(mut item, element)| {
            if let Some(element) = element.filter(|_| is_usable(&item.role)) {
                item.mark = Some(self.mark(element));
            }
            item
        });
        Outline {
            items: items.collect(),
        }
    }

    pub(super) fn mark(&mut self, element: Element) -> u32 {
        let key = (element.frame.session.clone(), element.node);
        if let Some(&mark) = self.marks.get(&key) {
            // Its document may have got another number, as that of a frame that was moved.
            self.marked.insert(mark, element);
            return mark;
        }
        let mark = self.next_mark;
        self.next_mark += 1;
        self.marks.insert(key, mark);
        self.marked.insert(mark, element);
        mark
    }

    /// The part of the outline within an element.
    pub fn outline_of(&mut self, target: &Target) -> Result<Outline, String> {
        let holder = self.element(target)?;
        let found = self.found()?;
        let mut inside = Vec::new();
        for (item, element) in found {
            let Some(element) = element.filter(|element| element.frame.id == holder.frame.id)
            else {
                continue;
            };
            if self.contains(&holder, &element)? {
                inside.push((item, Some(element)));
            }
        }
        Ok(self.with_marks(inside))
    }

    pub fn detail(&mut self, detail: Detail, target: Option<&Target>) -> Result<String, String> {
        match (detail, target) {
            (Detail::Address, None) => Ok(self.place()?.0),
            (Detail::Title, None) => Ok(self.place()?.1),
            (Detail::Count, Some(target)) => match &target.by {
                By::Css(selector) => Ok(self.selected(selector, None)?.len().to_string()),
                _ => Ok(self.fitting(target)?.len().to_string()),
            },
            (Detail::Text(whole), target) => {
                let mut told = String::new();
                match target {
                    Some(target) => {
                        let element = self.element(target)?;
                        let inner = "function () { return (this.innerText ?? this.textContent ?? '').trim(); }";
                        told = text(&self.tab.on(&element, inner, &[])?.unwrap_or_default());
                    }
                    None => {
                        for (frame, _) in self.frames() {
                            let inner = "() => (document.body?.innerText ?? '').trim()";
                            let inner = self.tab.script(&frame, inner, &[]).unwrap_or_default();
                            told += text(&inner).trim();
                            told.push('\n');
                        }
                    }
                }
                Ok(cut(told.trim(), if whole { WHOLE } else { TEXT }, whole))
            }
            (Detail::Value, Some(target)) => {
                let element = self.element(target)?;
                let value = "function () { const field = this.control ?? this; return field.type === 'password' ? '(secret)' : String(field.value ?? field.ariaValueText ?? field.innerText ?? ''); }";
                Ok(text(
                    &self.tab.on(&element, value, &[])?.unwrap_or_default(),
                ))
            }
            (Detail::Address | Detail::Title, Some(target)) => {
                let element = self.element(target)?;
                let name = if detail == Detail::Title {
                    "title"
                } else {
                    "href"
                };
                let value = "function (name) { const holder = this.closest?.(`[${name}]`) ?? this; return String(holder[name] ?? ''); }";
                Ok(text(
                    &self
                        .tab
                        .on(&element, value, &[json!(name)])?
                        .unwrap_or_default(),
                ))
            }
            (Detail::Value | Detail::Count, None) => Err("the target is missing".into()),
        }
    }

    /// What is in the window, or only an element. Its tab has to be the one in front, or some pictures never come.
    pub fn picture(
        &mut self,
        target: Option<&Target>,
        patience: Duration,
        front: &Mutex<()>,
    ) -> Result<String, String> {
        let page = self.tab.page();
        let _front = front.lock().unwrap();
        self.tab
            .call(&page.session, "Page.bringToFront", json!({}))?;
        let view = self.tab.script(
            &page,
            "() => [innerWidth, innerHeight, devicePixelRatio]",
            &[],
        )?;
        let number = |value: &Value| value.as_f64().unwrap_or_default();
        let (mut left, mut top, mut width, mut height) =
            (0.0, 0.0, number(&view[0]), number(&view[1]));
        if let Some(target) = target {
            let element = self.element(target)?;
            let place = self
                .tab
                .on(&element, REACH, &[json!(false)])?
                .unwrap_or_default();
            if place["state"] != "ready" {
                return Err("it cannot be seen".into());
            }
            let spot = self.spot_of(&element, &place)?;
            (left, top) = (
                (spot.x - number(&place["width"]) / 2.0).max(0.0),
                (spot.y - number(&place["height"]) / 2.0).max(0.0),
            );
            width = number(&place["width"]).min(width - left);
            height = number(&place["height"]).min(height - top);
        }
        let scale = (WIDEST / width).min(1.0);
        // Measured from the top of the whole page, and in pixels of the screen.
        let scrolled = self.tab.script(&page, "() => [scrollX, scrollY]", &[])?;
        let wanted = json!({
            "format": "jpeg",
            "quality": 80,
            "clip": {
                "x": left + number(&scrolled[0]),
                "y": top + number(&scrolled[1]),
                "width": width,
                "height": height,
                "scale": scale / number(&view[2]).max(0.1),
            },
        });
        let devtools = self.tab.devtools.clone();
        let taken = devtools.call_while(
            Some(&page.session),
            "Page.captureScreenshot",
            wanted,
            patience,
            || self.tab.take_events(),
        );
        let taken = taken.map_err(|_| "this desktop does not draw the browser while its window is minimised, so there is no picture")?;
        self.shot = Some(Shot { left, top, scale });
        Ok(text(&taken["data"]))
    }

    /// In the page's own world, where its variables are.
    pub fn run(&mut self, code: &str) -> Result<String, String> {
        let is_function = code.starts_with("function")
            || code.starts_with("async")
            || code.starts_with("()")
            || code
                .split_once("=>")
                .is_some_and(|(before, _)| !before.contains([';', '{', '.', '"', '\'']));
        let wanted = json!({
            "expression": if is_function { format!("({code})()") } else { code.to_owned() },
            "returnByValue": true,
            "awaitPromise": true,
            "userGesture": true,
        });
        let (devtools, page) = (self.tab.devtools.clone(), self.tab.page());
        let answer = devtools.call_while(
            Some(&page.session),
            "Runtime.evaluate",
            wanted,
            2 * LOAD,
            || self.tab.take_events(),
        )?;
        if let Some(fault) = answer.get("exceptionDetails") {
            let fault = fault["exception"]["description"]
                .as_str()
                .or(fault["text"].as_str());
            return Err(fault
                .unwrap_or("the script has failed")
                .lines()
                .next()
                .unwrap_or_default()
                .into());
        }
        let value = &answer["result"]["value"];
        let told = match value {
            Value::String(text) => text.clone(),
            Value::Null => "null".into(),
            other => other.to_string(),
        };
        Ok(cut(&told, 4 * TEXT, true))
    }
}

/// Says so if something is missing at the end.
fn cut(text: &str, most: usize, whole: bool) -> String {
    match text.char_indices().nth(most) {
        Some((end, _)) => {
            let left = text[end..].chars().count();
            let way = if whole {
                ""
            } else {
                "; all of it with `get text --max all`"
            };
            format!("{}\n… {left} letters more{way}", &text[..end])
        }
        None => text.into(),
    }
}
