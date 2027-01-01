//! The frames of a page, and the scripts that run in them.

use std::collections::HashSet;
use std::time::Duration;

use serde_json::{Value, json};

use super::{Element, Frame, Tab, text};

/// For scripts, which may have a lot to read.
const SCRIPT: Duration = Duration::from_secs(40);
/// Scripts run in a world of their own, in which the page cannot change them, nor they the page's own.
const WORLD: &str = "riggy";

impl Tab {
    /// The frames that can be seen and hold more than a few words or a picture, from the top of the page down, those within others after them.
    pub fn frames(&mut self, is_wanted: &dyn Fn(&str) -> bool, most: usize) -> Vec<Frame> {
        self.take_events();
        let mut found = Vec::new();
        let mut around = vec![self.page()];
        let mut seen = HashSet::new();
        while let Some(parent) = around.pop() {
            let mut inside: Vec<_> = self
                .children(&parent)
                .into_iter()
                .filter(|frame| frame.address.starts_with("http") && is_wanted(&frame.address))
                .filter(|frame| seen.insert(frame.id.clone()))
                .filter_map(|frame| Some((self.top(&parent, &frame)?, frame)))
                .collect();
            inside.sort_by_key(|&(top, _)| top);
            for (_, frame) in inside {
                if found.len() < most {
                    found.push(frame.clone());
                    around.push(frame);
                }
            }
        }
        found
    }

    /// The frames right inside of another one.
    pub fn children(&self, parent: &Frame) -> Vec<Frame> {
        let tree = self.call(&parent.session, "Page.getFrameTree", json!({}));
        let tree = tree.unwrap_or_default();
        let node = node(&tree["frameTree"], &parent.id);
        let inside = node.and_then(|node| node["childFrames"].as_array());
        let near = inside.into_iter().flatten().map(|child| Frame {
            session: parent.session.clone(),
            id: text(&child["frame"]["id"]),
            address: text(&child["frame"]["url"]),
        });
        let apart = self.apart.iter();
        let apart = apart.filter(|(_, around)| *around == parent.session);
        let apart = apart.map(|(frame, _)| {
            // It may have gone elsewhere since it was attached.
            let now = self.call(&frame.session, "Page.getFrameTree", json!({}));
            let now = now.map(|tree| text(&tree["frameTree"]["frame"]["url"]));
            Frame {
                address: now.unwrap_or_else(|_| frame.address.clone()),
                ..frame.clone()
            }
        });
        near.chain(apart).collect()
    }

    /// How far down in its parent a frame is; none if it cannot be seen there.
    fn top(&self, parent: &Frame, frame: &Frame) -> Option<i64> {
        const TOP: &str = "function () { const box = this.getBoundingClientRect(); return this.checkVisibility({ visibilityProperty: true }) && box.width > 30 && box.height > 30 ? Math.round(box.top + scrollY) : null; }";
        let call = |method, parameters| self.call(&parent.session, method, parameters).ok();
        call("DOM.enable", json!({}))?;
        let owner = call("DOM.getFrameOwner", json!({ "frameId": frame.id }))?;
        let element = json!({ "backendNodeId": owner["backendNodeId"] });
        let element = call("DOM.resolveNode", element)?;
        let question = json!({
            "objectId": element["object"]["objectId"],
            "functionDeclaration": TOP,
            "returnByValue": true,
        });
        call("Runtime.callFunctionOn", question)?["result"]["value"].as_i64()
    }

    /// What a function in JavaScript returns in this document.
    pub fn script(
        &mut self,
        frame: &Frame,
        function: &str,
        arguments: &[Value],
    ) -> Result<Value, String> {
        let arguments: Vec<_> = arguments.iter().map(Value::to_string).collect();
        let expression = format!("(\n{function}\n)({})", arguments.join(", "));
        // A document that has just been replaced takes its world with it.
        let result = self.evaluated(frame, &expression);
        if result
            .as_ref()
            .is_err_and(|reason| reason.contains("context"))
        {
            self.worlds.remove(&frame.id);
            return self.evaluated(frame, &expression);
        }
        result
    }

    /// Loads a library into the world of Riggy's scripts.
    pub fn library(&mut self, frame: &Frame, source: &str) -> Result<(), String> {
        self.evaluated(frame, &format!("{source}\n;null")).map(drop)
    }

    /// The world of Riggy's scripts in this document.
    fn world(&mut self, frame: &Frame) -> Result<i64, String> {
        if let Some(&world) = self.worlds.get(&frame.id) {
            return Ok(world);
        }
        let wanted = json!({ "frameId": frame.id, "worldName": WORLD });
        let world = self.call(&frame.session, "Page.createIsolatedWorld", wanted)?;
        let world = world["executionContextId"].as_i64();
        let world = world.ok_or("the page has no context")?;
        self.worlds.insert(frame.id.clone(), world);
        Ok(world)
    }

    /// What a function returns in this document with an element, or a text, as `this`. None if it is no longer there.
    pub fn on(
        &mut self,
        element: &Element,
        function: &str,
        arguments: &[Value],
    ) -> Result<Option<Value>, String> {
        let arguments: Vec<_> = arguments
            .iter()
            .map(|value| json!({ "value": value }))
            .collect();
        // The world is gone with the document it was in.
        for _ in 0..2 {
            let world = self.world(&element.frame)?;
            let wanted = json!({ "backendNodeId": element.node, "executionContextId": world });
            let object = match self.call(&element.frame.session, "DOM.resolveNode", wanted) {
                Ok(found) => text(&found["object"]["objectId"]),
                Err(reason) if reason.contains("context") => {
                    self.worlds.remove(&element.frame.id);
                    continue;
                }
                Err(_) => return Ok(None),
            };
            let question = json!({
                "objectId": object,
                "functionDeclaration": function,
                "arguments": arguments,
                "returnByValue": true,
                "awaitPromise": true,
            });
            let (devtools, session) = (self.devtools.clone(), element.frame.session.clone());
            let method = "Runtime.callFunctionOn";
            let answer = devtools.call_while(Some(&session), method, question, SCRIPT, || {
                self.take_events();
            })?;
            return result(answer).map(Some);
        }
        Ok(None)
    }

    /// The elements that a function returns as a list, and what it returns with them: it returns both as `[elements, values]`.
    pub fn elements(
        &mut self,
        frame: &Frame,
        function: &str,
        arguments: &[Value],
    ) -> Result<Vec<(Element, Value)>, String> {
        let world = self.world(frame)?;
        let arguments: Vec<_> = arguments.iter().map(Value::to_string).collect();
        let wanted = json!({
            "expression": format!("globalThis.riggyFound = (\n{function}\n)({}); riggyFound[1]", arguments.join(", ")),
            "contextId": world,
            "returnByValue": true,
        });
        let values = result(self.call(&frame.session, "Runtime.evaluate", wanted)?)?;
        let values = values.as_array().cloned().unwrap_or_default();
        let mut found = Vec::new();
        for (at, value) in values.into_iter().enumerate() {
            let wanted =
                json!({ "expression": format!("riggyFound[0][{at}]"), "contextId": world });
            let object = self.call(&frame.session, "Runtime.evaluate", wanted)?;
            let object = json!({ "objectId": object["result"]["objectId"] });
            let node = self.call(&frame.session, "DOM.describeNode", object)?;
            if let Some(node) = node["node"]["backendNodeId"].as_i64() {
                let element = Element {
                    frame: frame.clone(),
                    node,
                };
                found.push((element, value));
            }
        }
        Ok(found)
    }

    fn evaluated(&mut self, frame: &Frame, expression: &str) -> Result<Value, String> {
        let world = self.world(frame)?;
        let wanted = json!({
            "expression": expression,
            "contextId": world,
            "returnByValue": true,
            "awaitPromise": true,
        });
        let answer =
            self.devtools
                .call(Some(&frame.session), "Runtime.evaluate", wanted, SCRIPT)?;
        result(answer)
    }
}

/// What a script has returned, or why it has failed.
fn result(mut answer: Value) -> Result<Value, String> {
    if let Some(fault) = answer.get("exceptionDetails") {
        let fault = fault["exception"]["description"]
            .as_str()
            .or(fault["text"].as_str());
        let fault = fault.and_then(|fault| fault.lines().next());
        return Err(fault.unwrap_or("a script has failed").to_owned());
    }
    Ok(answer["result"]["value"].take())
}

/// The part of a tree of frames that begins with this one.
pub(super) fn node<'a>(tree: &'a Value, id: &str) -> Option<&'a Value> {
    if tree["frame"]["id"] == *id {
        return Some(tree);
    }
    let inside = tree["childFrames"].as_array()?;
    inside.iter().find_map(|child| node(child, id))
}
