//! Getting a page to show everything that it has: waiting, loading the rest of lists, turning over, looking into frames.

use std::time::{Duration, Instant};

use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use riggy_domain::reading::{Counts, Extraction, Extractions, Menus, Origin, PART_HEIGHT, Section};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use super::plugins::{Fitting, Plugins, TOOLS};
use super::tab::{Frame, Tab};

const PREPARE: &str = include_str!("scripts/prepare.js");
const MENUS: &str = include_str!("scripts/menus.js");
const PICTURES: &str = include_str!("scripts/pictures.js");
const TEXT: &str = include_str!("scripts/text.js");
const PRESS: &str = include_str!("scripts/press.js");
const NEXT: &str = include_str!("scripts/next.js");
const STILL: &str = include_str!("scripts/still.js");
const DEFUDDLE: &str = include_str!("scripts/libraries/defuddle.js");
const READABILITY: &str = include_str!("scripts/libraries/readability.js");
/// How many letters are on the page.
const SIZE: &str = "() => document.body ? document.body.innerText.length : 0";
const ADDRESS: &str = "() => location.href.split('#')[0]";
const HTML: &str = "() => document.documentElement.outerHTML";
const IS_THERE: &str = "(selector) => Boolean(document.querySelector(selector))";
const CLICK: &str = "(selector) => { const found = [...document.querySelectorAll(selector)].find((element) => element.checkVisibility({ visibilityProperty: true })); found?.click(); return Boolean(found); }";
const LEAVE_OUT: &str = "(selectors) => { for (const selector of selectors) for (const element of document.querySelectorAll(selector)) element.remove(); }";
const SCROLL: &str = "() => { const page = document.scrollingElement || document.body; if (!page) return false; const before = scrollY; scrollTo(0, page.scrollHeight); dispatchEvent(new Event('scroll')); return scrollY > before || page.scrollHeight <= innerHeight; }";
/// Controls that load more of a list in place. Anchored, so that "More about us" is none of them.
const MORE: &str = r"^\s*(\+\s*)?(mehr laden|mehr anzeigen|weitere laden|weitere anzeigen|weitere ergebnisse|weitere stellen(angebote)?( anzeigen| laden)?|alle anzeigen|alle stellen( anzeigen)?|load more|show more|more results|see more|view more)\s*(\(\d+\))?\s*$";
/// Controls that lead to the next page of a list.
const ONWARD: &str = r"^\s*(weiter|nächste( seite)?|next( page)?|vor|›|»|>|→)\s*$";
/// Frames that are no part of the text: videos, maps, questions for humans, and what counts visitors.
const EMBEDDED: [&str; 17] = [
    "youtube",
    "vimeo",
    "google",
    "maps",
    "recaptcha",
    "hcaptcha",
    "challenges.cloudflare",
    "turnstile",
    "cookie",
    "consent",
    "facebook",
    "twitter",
    "instagram",
    "doubleclick",
    "matomo",
    "analytics",
    "adservice",
];
/// How long a page may take to get quiet, each time.
const SETTLE: Duration = Duration::from_secs(8);
/// How long to wait whether scrolling loads something.
const ANSWER: Duration = Duration::from_millis(250);
/// How often more of a list is loaded.
const MOST_TIMES: u32 = 10;
/// A list is long enough with this many letters.
const ENOUGH: u64 = 150_000;
/// Fewer new letters than this are no new entries.
const NOTHING: u64 = 40;
const MOST_FRAMES: usize = 5;
/// Longer pages end here as pictures.
const MOST_PARTS: u32 = 20;

/// What the script of a plugin returns.
#[derive(Deserialize)]
struct Made {
    /// Markdown. None if the page is to be read like any other after all.
    text: Option<String>,
    #[serde(default)]
    notes: Vec<String>,
}

/// A page that is open, and how much time is left for it.
pub(super) struct Reading<'a, 'b> {
    pub tab: &'a mut Tab<'b>,
    pub until: Instant,
    pub plugins: &'a Plugins,
    pub notes: Vec<String>,
}

impl Reading<'_, '_> {
    fn left(&self) -> Duration {
        self.until.saturating_duration_since(Instant::now())
    }

    pub fn settle(&mut self) {
        self.tab.settle(SETTLE.min(self.left()));
    }

    fn size(&mut self, frame: &Frame) -> u64 {
        let size = self.tab.script(frame, SIZE, &[]);
        size.ok().and_then(|size| size.as_u64()).unwrap_or_default()
    }

    fn address(&mut self, frame: &Frame) -> Option<String> {
        let address = self.tab.script(frame, ADDRESS, &[]).ok()?;
        Some(address.as_str()?.to_owned())
    }

    /// The page as it is at the moment.
    pub fn html(&mut self, frame: &Frame) -> String {
        let html = self.tab.script(frame, HTML, &[]);
        let html = html.ok().and_then(|html| Some(html.as_str()?.to_owned()));
        html.unwrap_or_default()
    }

    /// Does everything to a document that its plugin says, except for the script.
    pub fn prepare(&mut self, frame: &Frame, fitting: Fitting) {
        let Fitting { plugin, kind } = fitting;
        if let Some(selector) = &kind.wait_for {
            let until = Instant::now() + SETTLE.min(self.left());
            while self.tab.script(frame, IS_THERE, &[json!(selector)]) != Ok(json!(true)) {
                if Instant::now() >= until {
                    self.notes.push(format!(
                        "{selector:?}, which the plugin for {} waits for, has not come",
                        plugin.name
                    ));
                    break;
                }
                self.tab.wait(ANSWER);
            }
        }
        for selector in &kind.press {
            if self.tab.script(frame, CLICK, &[json!(selector)]) == Ok(json!(true)) {
                self.tab.wait(ANSWER);
                self.settle();
            }
        }
        if !kind.leave_out.is_empty() {
            let _ = self.tab.script(frame, LEAVE_OUT, &[json!(kind.leave_out)]);
        }
    }

    /// What the script of a plugin makes of a document; none if there is no script or if it has failed.
    pub fn section_of_plugin(
        &mut self,
        frame: &Frame,
        fitting: Fitting,
        origin: Origin,
        address: &str,
        pages: u32,
    ) -> Option<Section> {
        let source = fitting.kind.source.as_ref()?;
        let script = format!("(page) => (\n{source}\n)(page, (\n{TOOLS}\n)())");
        let page = json!({ "address": address, "pages": pages });
        let made = self
            .tab
            .script(frame, &script, &[page])
            .and_then(|made| serde_json::from_value::<Made>(made).map_err(|err| err.to_string()));
        let made = match made {
            Ok(made) => made,
            Err(reason) => {
                self.notes.push(format!(
                    "the plugin for {} has failed, so this is the page as it is without it: {reason}",
                    fitting.plugin.name
                ));
                return None;
            }
        };
        self.notes.extend(made.notes);
        let whole = Extraction {
            content: made.text?,
            error: None,
        };
        Some(Section {
            origin,
            is_from_plugin: true,
            found: Extractions {
                whole,
                ..Extractions::default()
            },
            menus: Menus::default(),
            counts: Counts::default(),
        })
    }

    /// Presses what loads more of a list, until nothing new comes. What adds nothing is no such control but turns pictures over, for example.
    pub fn load_more(&mut self, frame: &Frame) {
        let before = self.address(frame);
        let mut pressed = 0;
        while pressed < MOST_TIMES && !self.left().is_zero() {
            let size = self.size(frame);
            let Ok(Value::String(text)) = self.tab.script(frame, PRESS, &[json!(MORE)]) else {
                break;
            };
            self.tab.wait(ANSWER);
            self.settle();
            if self.address(frame) != before {
                let back = self.tab.script(frame, "() => history.back()", &[]);
                self.tab.wait(ANSWER);
                self.settle();
                if back.is_err() || self.address(frame) != before {
                    self.notes
                        .push(format!("\"{text}\" has led to another page"));
                }
                break;
            }
            if self.size(frame) <= size + NOTHING {
                break;
            }
            pressed += 1;
        }
        if pressed > 0 {
            let limit = if pressed == MOST_TIMES {
                ", there may be more"
            } else {
                ""
            };
            self.notes
                .push(format!("loaded more of the list {pressed} times{limit}"));
        }
    }

    /// Goes to the end of the page as long as that adds something.
    pub fn scroll(&mut self, page: &Frame) {
        let mut times = 0;
        let mut size = self.size(page);
        while times < MOST_TIMES && size < ENOUGH && !self.left().is_zero() {
            if self.tab.script(page, SCROLL, &[]) != Ok(json!(true)) {
                break;
            }
            self.tab.wait(ANSWER);
            if self.tab.is_loading() {
                self.settle();
            }
            let now = self.size(page);
            if now <= size + NOTHING {
                break;
            }
            size = now;
            times += 1;
        }
        if times > 0 {
            let limit = if times == MOST_TIMES || size >= ENOUGH {
                ", there may be more"
            } else {
                ""
            };
            self.notes
                .push(format!("scrolled to the end {times} times for more{limit}"));
        }
        let _ = self.tab.script(page, "() => scrollTo(0, 0)", &[]);
    }

    /// Goes to this page of a list; false if there is no way to it.
    pub fn turn_to(&mut self, number: u32) -> bool {
        let page = self.tab.page();
        let before = self.tab.script(&page, "() => document.body.innerText", &[]);
        let target = self
            .tab
            .script(&page, NEXT, &[json!(number), json!(ONWARD)]);
        match target {
            Ok(Value::String(address)) => {
                if self.tab.go(&address, self.left()).is_err() {
                    return false;
                }
                self.settle();
                true
            }
            // The new entries may be asked for only after the click has returned.
            Ok(Value::Bool(true)) => {
                let until = Instant::now() + SETTLE.min(self.left());
                while Instant::now() < until {
                    self.tab.wait(ANSWER);
                    if self.tab.script(&page, "() => document.body.innerText", &[]) != before {
                        self.settle();
                        return true;
                    }
                }
                false
            }
            _ => false,
        }
    }

    /// The page as pictures, and how many parts it has altogether. Changes the page on the way.
    pub fn pictures(&mut self) -> Result<(Vec<Vec<u8>>, u32), String> {
        let page = self.tab.page();
        let height = self.tab.script(&page, STILL, &[])?;
        let height = height.as_u64().and_then(|height| height.try_into().ok());
        let height: u32 = height.ok_or("the page has no height")?;
        let all = height.div_ceil(PART_HEIGHT).max(1);
        let parts = (0..all.min(MOST_PARTS)).map(|part| {
            let top = part * PART_HEIGHT;
            let picture = self
                .tab
                .picture(top, (height - top).clamp(1, PART_HEIGHT))?;
            let picture = BASE64_STANDARD.decode(picture);
            picture.map_err(|err| err.to_string())
        });
        Ok((parts.collect::<Result<_, _>>()?, all))
    }

    pub fn frames(&mut self) -> Vec<Frame> {
        let is_wanted = |address: &str| {
            let address = address.to_ascii_lowercase();
            !EMBEDDED.iter().any(|name| address.contains(name))
        };
        self.tab.frames(&is_wanted, MOST_FRAMES)
    }

    /// What is in a page within the page.
    pub fn frame(&mut self, frame: &Frame) -> Result<Section, String> {
        let origin = Origin::Frame(frame.address.clone());
        let html = self.html(frame);
        let plugins = self.plugins;
        if let Some(fitting) = plugins.fitting(&frame.address, &html) {
            self.prepare(frame, fitting);
            let section = self.section_of_plugin(frame, fitting, origin.clone(), &frame.address, 1);
            if let Some(section) = section {
                return Ok(section);
            }
        }
        self.load_more(frame);
        self.section(frame, origin)
    }

    /// Everything that is in this document. Changes it on the way, so it is good for nothing else afterwards.
    pub fn section(&mut self, frame: &Frame, origin: Origin) -> Result<Section, String> {
        self.tab.script(frame, PREPARE, &[])?;
        let menus: Menus = self.part(frame, MENUS)?;
        let counts: Counts = self.part(frame, PICTURES)?;
        self.tab.library(frame, DEFUDDLE)?;
        self.tab.library(frame, READABILITY)?;
        let mut found: Extractions = self.part(frame, TEXT)?;
        if let Some(reason) = found.whole.error.take() {
            // Better plain text than none.
            self.notes.push(format!(
                "the text has no markup, since this failed: {reason}"
            ));
            let text = self
                .tab
                .script(frame, "() => document.body.innerText", &[])?;
            found.whole.content = text.as_str().unwrap_or_default().to_owned();
        }
        Ok(Section {
            origin,
            is_from_plugin: false,
            found,
            menus,
            counts,
        })
    }

    fn part<T: DeserializeOwned>(&mut self, frame: &Frame, script: &str) -> Result<T, String> {
        let part = self.tab.script(frame, script, &[])?;
        serde_json::from_value(part).map_err(|err| err.to_string())
    }
}
