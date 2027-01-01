//! Finds the elements that an agent means.

use std::time::Instant;

use riggy_domain::clicking::{By, Target, Which};
use riggy_domain::outline::Item;
use serde_json::{Value, json};

use super::{APPEAR, GONE, LOOK, Sheet};
use crate::web_pages::outlining::{Document, Outliner, is_usable};
use crate::web_pages::tab::{Element, text};

const CLICKABLE: &str = include_str!("../scripts/using/clickable.js");
const SELECT: &str = include_str!("../scripts/using/select.js");
/// For how many things without a name the code of the page is asked.
const NAMELESS: usize = 20;
/// How many lines are named if several fit.
const NAMED: usize = 8;
pub(super) type Found = Vec<(Item, Option<Element>)>;

impl Sheet {
    /// Everything on the page. A busy computer makes the browser's tree for it a little later than the page, which does not count as empty then.
    pub(super) fn found(&mut self) -> Result<Found, String> {
        let has_some = "() => Boolean(document.body?.innerText.trim() || document.querySelector('a, button, input, select, textarea'))";
        let until = Instant::now() + APPEAR;
        loop {
            let found = self.found_now()?;
            let is_late = found.is_empty()
                && Instant::now() < until
                && self.tab.script(&self.tab.page(), has_some, &[])? == true;
            if !is_late {
                return Ok(found);
            }
            self.tab.wait(LOOK);
        }
    }

    fn found_now(&mut self) -> Result<Found, String> {
        let mut documents = Vec::new();
        for (frame, holder) in self.frames() {
            let wanted = json!({ "frameId": frame.id });
            let tree = self
                .tab
                .call(&frame.session, "Accessibility.getFullAXTree", wanted);
            let tree = match (tree, &holder) {
                (Ok(tree), _) => tree,
                // A frame that is just going.
                (Err(_), Some(_)) => continue,
                (Err(reason), None) => return Err(reason),
            };
            let clickable = self
                .tab
                .elements(&frame, CLICKABLE, &[])
                .unwrap_or_default();
            documents.push((holder, Document::new(frame, &tree, clickable)));
        }
        let mut documents = documents.iter();
        let (_, page) = documents.next().ok_or("there is no page")?;
        let inner = documents.filter_map(|(holder, document)| Some((holder.clone()?, document)));
        let mut found = Outliner::outlined(page, inner.collect());
        let nameless = found.iter_mut().filter(|(item, _)| {
            is_usable(&item.role) && item.name.is_empty() && item.value.is_none()
        });
        for (item, element) in nameless.take(NAMELESS) {
            item.hint = element.as_ref().and_then(|element| self.hint(element));
        }
        Ok(found)
    }

    /// What an element without a name is called in the code of the page.
    fn hint(&self, element: &Element) -> Option<String> {
        let wanted = json!({ "backendNodeId": element.node });
        let about = self
            .tab
            .call(&element.frame.session, "DOM.describeNode", wanted);
        let about = about.ok()?;
        let attributes: Vec<_> = about["node"]["attributes"]
            .as_array()?
            .iter()
            .map(text)
            .collect();
        ["id", "name", "data-testid", "class"]
            .iter()
            .find_map(|wanted| {
                let mut pairs = attributes.as_chunks::<2>().0.iter();
                let pair = pairs.find(|pair| pair[0] == *wanted && !pair[1].trim().is_empty())?;
                Some(format!("{wanted} {}", pair[1]))
            })
    }

    pub(super) fn contains(&mut self, holder: &Element, element: &Element) -> Result<bool, String> {
        // Two elements cannot be handed to one script by their numbers, so the one is marked for the other.
        if self
            .tab
            .on(
                holder,
                "function () { globalThis.riggyHolder = this; }",
                &[],
            )?
            .is_none()
        {
            return Err(GONE.into());
        }
        let inside = "function () { for (let part = this; part; part = part.parentNode ?? part.host) if (part === globalThis.riggyHolder) return true; return false; }";
        Ok(self
            .tab
            .on(element, inside, &[])?
            .is_some_and(|is| is == true))
    }

    /// The element that is meant, as soon as it is there.
    pub fn element(&mut self, target: &Target) -> Result<Element, String> {
        let until = Instant::now() + APPEAR;
        loop {
            let found = self
                .fitting(target)
                .and_then(|all| self.chosen(target, all));
            match found {
                Ok(Some(element)) => return Ok(element),
                Ok(None) if Instant::now() < until => self.tab.wait(LOOK),
                Ok(None) => return Err(missing(&target.by)),
                Err(reason) => return Err(reason),
            }
        }
    }

    /// Everything that fits best, with how it is described.
    pub(super) fn fitting(&mut self, target: &Target) -> Result<Found, String> {
        let plain = |elements: Vec<Element>| {
            elements
                .into_iter()
                .map(|element| (Item::default(), Some(element)))
                .collect()
        };
        match &target.by {
            By::Mark(mark) => {
                let element = self.marked.get(mark).cloned();
                let element = element.ok_or_else(|| {
                    format!("there is no e{mark}; the list of this page is in `snapshot -i`")
                })?;
                // Never another one that has come in its place.
                match self
                    .tab
                    .on(&element, "function () { return this.isConnected; }", &[])?
                {
                    Some(there) if there == true => Ok(plain(vec![element])),
                    _ => Err(format!("e{mark} {GONE}")),
                }
            }
            By::Spot(..) => Err("a point can only be clicked or pointed at".into()),
            By::Css(selector) => {
                let found = self.selected(selector, None)?;
                let shown: Vec<_> = found
                    .iter()
                    .filter(|(_, about)| about[1] == true)
                    .cloned()
                    .collect();
                // Invisible ones are only meant if there is nothing else, such as fields for files.
                let found = if shown.is_empty() { found } else { shown };
                Ok(plain(
                    found.into_iter().map(|(element, _)| element).collect(),
                ))
            }
            By::Attribute { attribute, value } => {
                let found = self.selected(&format!("[{attribute}]"), Some(attribute))?;
                let rated = found.into_iter().filter(|(_, about)| about[1] == true);
                let rated = rated.map(|(element, about)| {
                    (
                        value.fit(&text(&about[0])),
                        (Item::default(), Some(element)),
                    )
                });
                Ok(best(rated.collect()))
            }
            By::Role { role, name } => {
                let found = self.found()?;
                let alike = |item: &Item| {
                    item.role == *role
                        || (role == "textbox"
                            && ["searchbox", "date", "time"].contains(&item.role.as_str()))
                        || (role == "button" && item.role == "clickable")
                };
                let rated = found
                    .into_iter()
                    .filter(|(item, _)| alike(item))
                    .map(|found| {
                        let fit = name.as_ref().map_or(1, |name| name.fit(&found.0.name));
                        (fit, found)
                    });
                Ok(best(rated.collect()))
            }
            By::Label(name) | By::Text(name) => {
                let is_label = matches!(target.by, By::Label(_));
                let found = self.found()?;
                let is_field = |item: &Item| {
                    is_usable(&item.role)
                        && !matches!(item.role.as_str(), "link" | "button" | "clickable")
                };
                let rated = found.into_iter().map(|found| {
                    let fit = name.fit(&found.0.name);
                    // A field before a button, and for a text what can be used before what only says it.
                    let is_first = if is_label {
                        is_field(&found.0)
                    } else {
                        is_usable(&found.0.role)
                    };
                    let is_possible = !is_label || is_usable(&found.0.role);
                    let fit = if fit == 0 || !is_possible {
                        0
                    } else {
                        2 * fit + u8::from(is_first)
                    };
                    (fit, found)
                });
                Ok(best(rated.collect()))
            }
        }
    }

    pub(super) fn selected(
        &mut self,
        selector: &str,
        attribute: Option<&str>,
    ) -> Result<Vec<(Element, Value)>, String> {
        let arguments = [json!(selector), json!(attribute)];
        let mut all = Vec::new();
        for (frame, holder) in self.frames() {
            match self.tab.elements(&frame, SELECT, &arguments) {
                Ok(found) => all.extend(found),
                Err(reason) if reason.contains("SyntaxError") => {
                    return Err(format!("`{selector}` is no CSS selector"));
                }
                Err(reason) if holder.is_none() => return Err(reason),
                Err(_) => {}
            }
        }
        Ok(all)
    }

    /// The one that is meant; none if it is not there yet.
    fn chosen(&mut self, target: &Target, all: Found) -> Result<Option<Element>, String> {
        let count = all.len();
        let at = match target.which {
            Which::Only if count > 1 => {
                let about: Vec<_> = all.into_iter().take(NAMED).collect();
                let marked = self.named(about);
                let more = if count > NAMED { "\n…" } else { "" };
                return Err(format!(
                    "{count} fit. Name one by its number, or add .first() or .nth(1):\n{marked}{more}"
                ));
            }
            Which::Only => 0,
            Which::Number(at) => at,
            Which::Last => count.saturating_sub(1),
        };
        Ok(all.into_iter().nth(at).and_then(|(_, element)| element))
    }

    /// A line with a mark for each of them, whatever they are.
    fn named(&mut self, all: Found) -> String {
        let mut lines = Vec::new();
        for (mut item, element) in all {
            let Some(element) = element else { continue };
            if item.role.is_empty() {
                let about = "function () { return [this.tagName.toLowerCase(), (this.ariaLabel || this.innerText || this.name || this.id || '').trim()]; }";
                let about = self
                    .tab
                    .on(&element, about, &[])
                    .ok()
                    .flatten()
                    .unwrap_or_default();
                (item.role, item.name) = (text(&about[0]), text(&about[1]));
            }
            item.mark = Some(self.mark(element));
            lines.push(item.line());
        }
        lines.join("\n")
    }

    pub fn await_element(&mut self, target: &Target, until: Instant) -> Result<(), String> {
        loop {
            match self.fitting(target) {
                Ok(found) if !found.is_empty() => return Ok(()),
                _ if Instant::now() >= until => return Err(missing(&target.by)),
                _ => self.tab.wait(2 * LOOK),
            }
        }
    }

    pub fn await_text(&mut self, wanted: &str, until: Instant) -> Result<(), String> {
        let has = "wanted => (document.body?.innerText ?? '').replace(/\\s+/g, ' ').toLowerCase().includes(wanted)";
        let words: Vec<_> = wanted.split_whitespace().collect();
        let words = [json!(words.join(" ").to_lowercase())];
        loop {
            for (frame, _) in self.frames() {
                if self
                    .tab
                    .script(&frame, has, &words)
                    .is_ok_and(|has| has == true)
                {
                    return Ok(());
                }
            }
            if Instant::now() >= until {
                return Err(format!("{wanted:?} has not appeared"));
            }
            self.tab.wait(2 * LOOK);
        }
    }
}

fn missing(by: &By) -> String {
    match by {
        By::Css(selector) => format!("nothing fits `{selector}`"),
        By::Role {
            role,
            name: Some(name),
        } => format!(
            "there is no {role} {:?}; see what there is with `snapshot -i`",
            name.text
        ),
        By::Role { role, .. } => format!("there is no {role}"),
        By::Label(name) => format!(
            "there is no field {:?}; see what there is with `snapshot -i`",
            name.text
        ),
        By::Text(name) | By::Attribute { value: name, .. } => {
            format!("there is no {:?}", name.text)
        }
        By::Mark(mark) => format!("e{mark} {GONE}"),
        By::Spot(..) => "there is nothing".into(),
    }
}

/// Those with the best of the ratings; 0 does not fit.
fn best(rated: Vec<(u8, (Item, Option<Element>))>) -> Found {
    let best = rated.iter().map(|(fit, _)| *fit).max().unwrap_or_default();
    let fitting = rated
        .into_iter()
        .filter(|(fit, _)| best > 0 && *fit == best);
    fitting.map(|(_, found)| found).collect()
}
