//! Everything the mouse does: clicking, hovering, dragging and scrolling.

use std::time::Instant;

use riggy_domain::clicking::{By, Press, Target};
use serde_json::{Value, json};

use super::{APPEAR, GONE, LOOK, REACH, Sheet};
use crate::web_pages::tab::{Element, Frame, text};

const WATCH: &str = include_str!("../scripts/using/watch.js");
const SCROLL: &str = include_str!("../scripts/using/scroll.js");
/// The steps in which something is dragged.
const DRAG: u32 = 5;

/// A point in a document, and the document that takes the pointer there.
pub(super) struct Spot {
    pub(super) frame: Frame,
    pub(super) x: f64,
    pub(super) y: f64,
}

impl Sheet {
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
    pub(super) fn spot_of(&mut self, element: &Element, place: &Value) -> Result<Spot, String> {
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
}
