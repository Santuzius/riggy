//! One tab in which an agent works: finds what it names, and clicks and types there.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use riggy_domain::clicking::{By, Detail, Press, Target, Which};
use riggy_domain::outline::{Item, Outline};
use serde_json::{Value, json};

use super::keys;
use super::outlining::{Document, Outliner, is_usable};
use super::tab::{Element, Frame, Tab, text};

const CLICKABLE: &str = include_str!("scripts/using/clickable.js");
const SELECT: &str = include_str!("scripts/using/select.js");
const REACH: &str = include_str!("scripts/using/reach.js");
const WATCH: &str = include_str!("scripts/using/watch.js");
const FILL: &str = include_str!("scripts/using/fill.js");
const LISTEN: &str = include_str!("scripts/using/listen.js");
const FILLED: &str = include_str!("scripts/using/filled.js");
const CHOOSE: &str = include_str!("scripts/using/choose.js");
const CHECKED: &str = include_str!("scripts/using/checked.js");
const SCROLL: &str = include_str!("scripts/using/scroll.js");

/// How long something may take to appear and to become usable.
const APPEAR: Duration = Duration::from_secs(5);
const LOOK: Duration = Duration::from_millis(100);
/// How long a page gets to react before it is looked at whether it loads something.
const REACT: Duration = Duration::from_millis(150);
/// How long a page may load after a step.
const LOAD: Duration = Duration::from_secs(8);
/// How many frames are looked into.
const FRAMES: usize = 20;
/// Pictures are not wider than this, which is enough to read and costs agents less.
const WIDEST: f64 = 1280.0;
/// How many letters of a text are returned unless all are wanted, and how many at most.
const TEXT: usize = 4_000;
const WHOLE: usize = 60_000;
/// For how many things without a name the code of the page is asked.
const NAMELESS: usize = 20;
/// How many lines are named if several fit.
const NAMED: usize = 8;
/// The steps in which something is dragged.
const DRAG: u32 = 5;

/// A point in a document, and the document that takes the pointer there.
struct Spot {
    frame: Frame,
    x: f64,
    y: f64,
}

/// What the points of the last picture stand for.
struct Shot {
    left: f64,
    top: f64,
    /// Its pixels per pixel of the page.
    scale: f64,
}

pub(super) struct Sheet {
    pub tab: Tab,
    /// By which the agent names it.
    pub number: u32,
    /// What the marks stand for, in the order of their numbers, and the mark of each element: its session and number.
    marked: HashMap<u32, Element>,
    marks: HashMap<(String, i64), u32>,
    next_mark: u32,
    shot: Option<Shot>,
}

type Found = Vec<(Item, Option<Element>)>;

impl Sheet {
    pub fn new(tab: Tab, number: u32) -> Self {
        Self {
            tab,
            number,
            marked: HashMap::new(),
            marks: HashMap::new(),
            next_mark: 1,
            shot: None,
        }
    }

    /// Where it is now, its title, and when its document began, which tells it from all others.
    pub fn place(&mut self) -> Result<(String, String, f64), String> {
        let about = "() => [location.href, document.title, performance.timeOrigin]";
        let about = self.tab.script(&self.tab.page(), about, &[])?;
        Ok((
            text(&about[0]),
            text(&about[1]),
            about[2].as_f64().unwrap_or_default(),
        ))
    }

    /// Gives the page time to react, and to load if it does.
    pub fn rest(&mut self) {
        self.tab.wait(REACT);
        if self.tab.is_loading() {
            self.tab.settle(LOAD);
        }
    }

    /// The page and the frames in it, each with the number of the element that holds it.
    fn frames(&mut self) -> Vec<(Frame, Option<(String, i64)>)> {
        self.tab.take_events();
        let mut found = vec![(self.tab.page(), None)];
        let mut at = 0;
        while at < found.len() && found.len() < FRAMES {
            let parent = found[at].0.clone();
            for frame in self.tab.children(&parent) {
                let owner = json!({ "frameId": frame.id });
                let owner = self.tab.call(&parent.session, "DOM.getFrameOwner", owner);
                if let Some(owner) = owner.ok().and_then(|owner| owner["backendNodeId"].as_i64()) {
                    found.push((frame, Some((parent.session.clone(), owner))));
                }
            }
            at += 1;
        }
        found
    }

    /// Everything on the page. A busy computer makes the browser's tree for it a little later than the page, which does not count as empty then.
    fn found(&mut self) -> Result<Found, String> {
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

    fn mark(&mut self, element: Element) -> u32 {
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

    fn contains(&mut self, holder: &Element, element: &Element) -> Result<bool, String> {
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
    fn fitting(&mut self, target: &Target) -> Result<Found, String> {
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

    fn selected(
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

    /// Where the pointer has to be for a target, as soon as nothing is in the way.
    fn spot(&mut self, target: &Target) -> Result<(Spot, Option<Element>), String> {
        if let By::Spot(x, y) = target.by {
            let shot = self
                .shot
                .as_ref()
                .ok_or("points are those of a picture, so take one with `screenshot` first")?;
            return Ok((
                Spot {
                    frame: self.tab.page(),
                    x: shot.left + f64::from(x) / shot.scale,
                    y: shot.top + f64::from(y) / shot.scale,
                },
                None,
            ));
        }
        let until = Instant::now() + APPEAR;
        let mut before = None;
        loop {
            let element = self.element(target)?;
            let place = self
                .tab
                .on(&element, REACH, &[json!(true)])?
                .unwrap_or_default();
            let state = text(&place["state"]);
            if state == "ready" {
                // It may still move.
                let now = (place["x"].as_f64(), place["y"].as_f64());
                if before == Some(now) {
                    return Ok((self.spot_of(&element, &place)?, Some(element)));
                }
                before = Some(now);
                self.tab.wait(LOOK / 2);
                continue;
            }
            before = None;
            if Instant::now() >= until {
                return Err(match state.as_str() {
                    "covered" => format!(
                        "something lies over it: {}. Close that first",
                        text(&place["by"])
                    ),
                    "disabled" => {
                        "it is switched off; maybe something has to be filled in first".into()
                    }
                    "hidden" => "it cannot be seen; maybe something has to be opened first".into(),
                    _ => GONE.into(),
                });
            }
            self.tab.wait(LOOK);
        }
    }

    /// From a place in the element's own document to the one that takes the pointer, which is that of its session.
    fn spot_of(&mut self, element: &Element, place: &Value) -> Result<Spot, String> {
        let number = |value: &Value| value.as_f64().unwrap_or_default();
        let (mut x, mut y) = (number(&place["x"]), number(&place["y"]));
        let frames = self.frames();
        let mut frame = element.frame.clone();
        // Frames that share a session with their parent have no pointer of their own.
        while let Some((_, Some((session, holder)))) =
            frames.iter().find(|(known, _)| known.id == frame.id)
        {
            if *session != frame.session {
                break;
            }
            let parent = frames.iter().find(|(known, _)| {
                known.session == *session
                    && self
                        .tab
                        .children(known)
                        .iter()
                        .any(|inner| inner.id == frame.id)
            });
            let Some((parent, _)) = parent else { break };
            let holder = Element {
                frame: parent.clone(),
                node: *holder,
            };
            let corner = "function () { const box = this.getBoundingClientRect(), style = getComputedStyle(this); return [box.x + this.clientLeft + parseFloat(style.paddingLeft), box.y + this.clientTop + parseFloat(style.paddingTop)]; }";
            let corner = self.tab.on(&holder, corner, &[])?.unwrap_or_default();
            x += number(&corner[0]);
            y += number(&corner[1]);
            frame = parent.clone();
        }
        Ok(Spot { frame, x, y })
    }

    fn pointer(
        &mut self,
        spot: &Spot,
        kind: &str,
        button: &str,
        clicks: u32,
    ) -> Result<(), String> {
        let held = u32::from(
            kind != "mouseMoved" && kind != "mouseReleased"
                || button == "left" && kind == "mouseMoved",
        );
        let event = json!({ "type": kind, "x": spot.x, "y": spot.y, "button": button, "buttons": if button == "right" { 2 * held } else { held }, "clickCount": clicks });
        if kind == "mouseMoved" {
            self.tab.point(&spot.frame, event);
            return Ok(());
        }
        self.tab
            .press(&spot.frame, "Input.dispatchMouseEvent", event)
    }

    pub fn click(&mut self, target: &Target, press: Press) -> Result<(), String> {
        let (spot, element) = self.spot(target)?;
        let watched = element.as_ref().map(|element| element.frame.clone());
        if let Some(frame) = &watched {
            self.tab.script(frame, WATCH, &[])?;
        }
        self.pointer(&spot, "mouseMoved", "none", 0)?;
        let button = if press == Press::Right {
            "right"
        } else {
            "left"
        };
        let times = if press == Press::Twice { 2 } else { 1 };
        for time in 1..=times {
            self.pointer(&spot, "mousePressed", button, time)?;
            self.pointer(&spot, "mouseReleased", button, time)?;
        }
        // Some windows let nothing through. Then the page is asked to click itself.
        if let (Some(frame), Some(element)) = (watched, element)
            && press == Press::Once
            && self
                .tab
                .script(&frame, "() => globalThis.riggyPressed", &[])
                .is_ok_and(|pressed| pressed == false)
        {
            self.tab.on(
                &element,
                "function () { (this.click ? this : this.parentElement).click(); }",
                &[],
            )?;
        }
        Ok(())
    }

    pub fn hover(&mut self, target: &Target) -> Result<(), String> {
        let (spot, _) = self.spot(target)?;
        self.pointer(&spot, "mouseMoved", "none", 0)
    }

    pub fn drag(&mut self, from: &Target, to: &Target) -> Result<(), String> {
        let (start, _) = self.spot(from)?;
        self.tab.dragged = None;
        self.pointer(&start, "mouseMoved", "none", 0)?;
        self.pointer(&start, "mousePressed", "left", 1)?;
        // Without looking for it before, since bringing the second into view can move the first.
        let (end, _) = self.spot(to)?;
        for step in 1..=DRAG {
            let part = f64::from(step) / f64::from(DRAG);
            let way = Spot {
                frame: end.frame.clone(),
                x: start.x + (end.x - start.x) * part,
                y: start.y + (end.y - start.y) * part,
            };
            self.pointer(&way, "mouseMoved", "left", 0)?;
            self.tab.wait(LOOK / 5);
        }
        // What HTML calls dragging takes events of its own.
        if let Some(data) = self.tab.dragged.take() {
            for kind in ["dragEnter", "dragOver", "drop"] {
                let event = json!({ "type": kind, "x": end.x, "y": end.y, "data": data });
                self.tab
                    .press(&end.frame, "Input.dispatchDragEvent", event)?;
            }
        }
        self.pointer(&end, "mouseReleased", "left", 1)
    }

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

    pub fn scroll(&mut self, to: &Result<Target, bool>) -> Result<Option<String>, String> {
        match to {
            Ok(target) => {
                let element = self.element(target)?;
                self.tab.on(&element, REACH, &[json!(false)])?;
                Ok(None)
            }
            Err(down) => {
                let place = self.tab.script(&self.tab.page(), SCROLL, &[json!(down)])?;
                Ok(Some(text(&place)))
            }
        }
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

/// Ends a sentence about an element.
const GONE: &str = "is no longer on the page; look at it again with `snapshot -i`";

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
