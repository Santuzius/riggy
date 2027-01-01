//! One page in the invisible browser, in a session of its own.

mod frames;
mod opening;
#[cfg(test)]
mod tests;

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

use riggy_domain::reading::PART_WIDTH;
use serde_json::{Value, json};

use super::devtools::{DevTools, Event};
use opening::Private;

/// For commands that take no time by themselves.
const PATIENCE: Duration = Duration::from_secs(15);
/// How long nothing may be on its way until the page counts as loaded.
const QUIET: Duration = Duration::from_millis(500);
/// Something that takes longer than this is a connection that stays open.
const ENDLESS: Duration = Duration::from_secs(6);
const LOOK: Duration = Duration::from_millis(50);
/// How long a page may take to hear of a moved pointer.
const POINTED: Duration = Duration::from_millis(250);
const JOIN: &str = include_str!("../scripts/join.js");

/// A document: the page itself, or one within it.
#[derive(Clone, Debug)]
pub(super) struct Frame {
    pub session: String,
    pub id: String,
    pub address: String,
}

/// Something in a document, by the number the browser gives it.
#[derive(Clone, Debug)]
pub(super) struct Element {
    pub frame: Frame,
    pub node: i64,
}

/// How a website has answered when it was asked for the page.
#[derive(Clone, Debug, Default)]
pub(super) struct Response {
    pub status: u16,
    pub kind: String,
}

pub(super) struct Tab {
    pub devtools: Arc<DevTools>,
    /// Its private session with what it needs there; none in the agent browser, where the user's sign-ins count.
    private: Option<Private>,
    session: String,
    pub target: String,
    events: Receiver<Event>,
    /// How much of a page can be drawn at once, in pixels. A browser with a window draws no more than fits in, and repeats it below.
    sheet: (u32, u32),
    /// Frames of other websites, which the browser keeps apart: the session of each, and the one around it.
    apart: Vec<(Frame, String)>,
    /// What is on its way, since when and for which frame.
    open: HashMap<(String, String), (Instant, String)>,
    changed: Instant,
    /// The last answer with a document for the page itself.
    response: Response,
    worlds: HashMap<String, i64>,
    /// How the next question in a window of its own is answered, and what is entered there.
    pub answer: Option<(bool, Option<String>)>,
    /// What the page has said in windows of its own, and whether it was accepted.
    pub said: Vec<(String, bool)>,
    /// What is being dragged.
    pub dragged: Option<Value>,
}

impl Tab {
    pub fn call(&self, session: &str, method: &str, parameters: Value) -> Result<Value, String> {
        self.devtools
            .call(Some(session), method, parameters, PATIENCE)
    }

    /// A command in this document that may make the page ask something, which is answered meanwhile.
    pub fn press(&mut self, frame: &Frame, method: &str, parameters: Value) -> Result<(), String> {
        let devtools = self.devtools.clone();
        let session = Some(frame.session.as_str());
        let done =
            devtools.call_while(session, method, parameters, PATIENCE, || self.take_events());
        self.take_events();
        done.map(drop)
    }

    /// Moves the pointer. Pages that are not drawn at the moment hear of it only with the next press, so nobody waits for that.
    pub fn point(&mut self, frame: &Frame, event: Value) {
        let devtools = self.devtools.clone();
        let session = Some(frame.session.as_str());
        let _ = devtools.call_while(session, "Input.dispatchMouseEvent", event, POINTED, || {
            self.take_events();
        });
        self.take_events();
    }

    /// Goes to an address, and returns when its document is there. The error is a reason without a full stop.
    pub fn go(&mut self, address: &str, patience: Duration) -> Result<(), String> {
        self.response = Response::default();
        let target = json!({ "url": address });
        let (devtools, session) = (self.devtools.clone(), self.session.clone());
        // The page may ask whether to leave it.
        let gone =
            devtools.call_while(Some(&session), "Page.navigate", target, patience, || {
                self.take_events();
            })?;
        self.take_events();
        self.worlds.clear();
        let Some(reason) = gone["errorText"].as_str().filter(|text| !text.is_empty()) else {
            return Ok(());
        };
        // A file instead of a page; the answer tells its kind.
        if gone["isDownload"] == true || !self.response.kind.is_empty() {
            return Ok(());
        }
        Err(reason.trim_start_matches("net::").to_owned())
    }

    pub fn response(&self) -> &Response {
        &self.response
    }

    pub fn page(&self) -> Frame {
        Frame {
            session: self.session.clone(),
            id: self.target.clone(),
            address: String::new(),
        }
    }

    /// Waits until the page is there and loads nothing any more that could be text, at most this long.
    pub fn settle(&mut self, patience: Duration) {
        let until = Instant::now() + patience;
        let page = self.page();
        self.changed = Instant::now();
        while Instant::now() < until {
            self.wait(LOOK);
            if self.changed.elapsed() >= QUIET
                && !self.is_loading()
                && self
                    .script(&page, "() => document.readyState !== 'loading'", &[])
                    .is_ok_and(|ready| ready == true)
            {
                return;
            }
        }
    }

    /// Lets the page go on for this long.
    pub fn wait(&mut self, time: Duration) {
        let until = Instant::now() + time;
        while let Ok(event) = self
            .events
            .recv_timeout(until.saturating_duration_since(Instant::now()))
        {
            self.take(event);
        }
    }

    /// Whether something is on its way that could be text.
    pub fn is_loading(&self) -> bool {
        self.open
            .values()
            .any(|(since, _)| since.elapsed() < ENDLESS)
    }

    pub fn take_events(&mut self) {
        while let Ok(event) = self.events.try_recv() {
            self.take(event);
        }
    }

    fn take(&mut self, event: Event) {
        let Event {
            session,
            method,
            parameters,
        } = event;
        match method.as_str() {
            "Network.requestWillBeSent" => {
                // Pictures and fonts are no text, and what reports to others may never end.
                let kind = parameters["type"].as_str().unwrap_or_default();
                if matches!(kind, "Document" | "Stylesheet" | "Script" | "XHR" | "Fetch") {
                    let id = text(&parameters["requestId"]);
                    // Only documents can go on elsewhere.
                    let frame = match kind {
                        "Document" => text(&parameters["frameId"]),
                        _ => String::new(),
                    };
                    self.open.insert((session, id), (Instant::now(), frame));
                    self.changed = Instant::now();
                }
            }
            "Network.responseReceived" if parameters["type"] == "Document" => {
                if session == self.session && parameters["frameId"] == *self.target {
                    let answer = &parameters["response"];
                    self.response = Response {
                        status: answer["status"]
                            .as_u64()
                            .and_then(|status| status.try_into().ok())
                            .unwrap_or_default(),
                        kind: text(&answer["mimeType"]),
                    };
                }
            }
            "Network.loadingFinished" | "Network.loadingFailed" => {
                let id = text(&parameters["requestId"]);
                if self.open.remove(&(session, id)).is_some() {
                    self.changed = Instant::now();
                }
            }
            "Fetch.requestPaused" => {
                let refused = json!({ "requestId": parameters["requestId"], "errorReason": "BlockedByClient" });
                let _ = self.call(&session, "Fetch.failRequest", refused);
            }
            "Page.javascriptDialogOpening" => {
                // A message can only be read, and whoever leaves a page wants to leave it.
                let kind = parameters["type"].as_str().unwrap_or_default();
                let only_told = matches!(kind, "alert" | "beforeunload");
                let (accept, entered) = match only_told {
                    true => (true, None),
                    false => self.answer.take().unwrap_or_default(),
                };
                let mut answer = json!({ "accept": accept });
                if let Some(entered) = entered {
                    answer["promptText"] = entered.into();
                }
                self.said.push((text(&parameters["message"]), accept));
                let _ = self.call(&session, "Page.handleJavaScriptDialog", answer);
            }
            "Input.dragIntercepted" => self.dragged = Some(parameters["data"].clone()),
            "Target.attachedToTarget" => {
                let frame = Frame {
                    session: text(&parameters["sessionId"]),
                    id: text(&parameters["targetInfo"]["targetId"]),
                    address: text(&parameters["targetInfo"]["url"]),
                };
                // From now on its session tells what becomes of its document.
                self.open.retain(|_, (_, holder)| *holder != frame.id);
                let _ = self.prepare(&frame.session);
                let _ = self.call(&frame.session, "Runtime.runIfWaitingForDebugger", json!({}));
                self.apart.push((frame, session));
                self.changed = Instant::now();
            }
            "Target.detachedFromTarget" => {
                let gone = text(&parameters["sessionId"]);
                self.apart.retain(|(frame, _)| frame.session != gone);
                self.open.retain(|(session, _), _| *session != gone);
            }
            _ => {}
        }
    }

    /// A part of the page as a JPEG file in Base64.
    pub fn picture(&mut self, top: u32, height: u32) -> Result<String, String> {
        let piece = |left: u32, down: u32, width: u32, height: u32| {
            let wanted = json!({
                "format": "jpeg",
                "quality": 85,
                "captureBeyondViewport": true,
                "clip": { "x": left, "y": top + down, "width": width, "height": height, "scale": 1 },
            });
            let picture = self.call(&self.session, "Page.captureScreenshot", wanted)?;
            Ok::<_, String>(text(&picture["data"]))
        };
        let (wide, high) = self.sheet;
        if wide >= PART_WIDTH && high >= height {
            return piece(0, 0, PART_WIDTH, height);
        }
        let mut pieces = Vec::new();
        for down in (0..height).step_by(high as usize) {
            for left in (0..PART_WIDTH).step_by(wide as usize) {
                let (width, height) = (wide.min(PART_WIDTH - left), high.min(height - down));
                pieces.push(json!([left, down, piece(left, down, width, height)?]));
            }
        }
        let parts = [json!(PART_WIDTH), json!(height), json!(pieces)];
        let whole = self.script(&self.page(), JOIN, &parts)?;
        let whole = whole.as_str().ok_or("the picture could not be joined")?;
        Ok(whole.to_owned())
    }
}

impl Drop for Tab {
    fn drop(&mut self) {
        let sessions = self.apart.iter().map(|(frame, _)| frame.session.clone());
        let sessions: Vec<_> = sessions.chain([self.session.clone()]).collect();
        self.devtools.forget(&sessions);
        let (method, what) = match &self.private {
            // The tab goes with it, and everything the websites have stored.
            Some(private) => (
                "Target.disposeBrowserContext",
                json!({ "browserContextId": private.context }),
            ),
            None => ("Target.closeTarget", json!({ "targetId": self.target })),
        };
        let _ = self.devtools.call(None, method, what, PATIENCE);
    }
}

pub(super) fn text(value: &Value) -> String {
    value.as_str().unwrap_or_default().to_owned()
}
