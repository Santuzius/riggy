//! One page in the invisible browser, in a session of its own.

use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use riggy_domain::reading::{PART_HEIGHT, PART_WIDTH};
use serde_json::{Value, json};

use super::browser::Browser;
use super::devtools::{DevTools, Event};

/// High, since long lists load as much as fits in.
const HEIGHT: u32 = 2000;
/// For commands that take no time by themselves.
const PATIENCE: Duration = Duration::from_secs(15);
/// For scripts, which may have a lot to read.
const SCRIPT: Duration = Duration::from_secs(40);
/// How long nothing may be on its way until the page counts as loaded.
const QUIET: Duration = Duration::from_millis(500);
/// Something that takes longer than this is a connection that stays open.
const ENDLESS: Duration = Duration::from_secs(6);
const LOOK: Duration = Duration::from_millis(50);
/// A window this small in both directions, in pixels, is only reported while there is none.
const SMALLEST: u32 = 300;
/// How long a website may take to let the agent browser in.
const ADMISSION: Duration = Duration::from_secs(30);
/// How long a page has to be there until it counts as let in.
const ADMITTED: Duration = Duration::from_secs(1);
/// Scripts run in a world of their own, in which the page cannot change them, nor they the page's own.
const WORLD: &str = "riggy";
const JOIN: &str = include_str!("scripts/join.js");

/// A document: the page itself, or one within it.
#[derive(Clone, Debug)]
pub(super) struct Frame {
    session: String,
    id: String,
    pub address: String,
}

/// How a website has answered when it was asked for the page.
#[derive(Clone, Debug, Default)]
pub(super) struct Response {
    pub status: u16,
    pub kind: String,
}

pub(super) struct Tab<'a> {
    devtools: &'a DevTools,
    /// Its private session with what it needs there; none in the agent browser, where the user's sign-ins count.
    private: Option<Private<'a>>,
    session: String,
    target: String,
    events: Receiver<Event>,
    /// How much of a page can be drawn at once, in pixels. A browser with a window draws no more than fits in, and repeats it below.
    sheet: (u32, u32),
    /// Frames of other websites, which the browser keeps apart: the session of each, and the one around it.
    apart: Vec<(Frame, String)>,
    /// What is on its way, since when.
    open: HashMap<(String, String), Instant>,
    changed: Instant,
    /// The last answer with a document for the page itself.
    response: Response,
    worlds: HashMap<String, i64>,
}

/// What makes a tab independent of all others.
struct Private<'a> {
    context: String,
    /// As the browser introduces itself.
    name: &'a str,
    /// In which websites are asked to answer.
    language: &'a str,
}

impl<'a> Tab<'a> {
    /// An empty one in the browser for reading. `language` is the one in which websites are asked to answer, such as `de-DE`.
    pub fn opened(browser: &'a Browser, language: &'a str) -> Result<Self, String> {
        let call = |method, parameters| browser.devtools.call(None, method, parameters, PATIENCE);
        let context = call(
            "Target.createBrowserContext",
            json!({ "disposeOnDetach": true }),
        )?;
        let context = text(&context["browserContextId"]);
        let refuse = json!({ "behavior": "deny", "browserContextId": context });
        call("Browser.setDownloadBehavior", refuse)?;
        let wanted = json!({ "url": "about:blank", "browserContextId": context, "width": PART_WIDTH, "height": HEIGHT });
        let target = text(&call("Target.createTarget", wanted)?["targetId"]);
        let private = Private {
            context,
            name: &browser.name,
            language,
        };
        Self::attached(&browser.devtools, Some(private), target)
    }

    /// A page in the agent browser, in front of its others, since some browsers draw no tab behind them. Nothing touches it before the website has let it in: whoever looks whether a human is there also looks for tools of developers.
    pub fn in_agent_browser(
        devtools: &'a DevTools,
        address: &str,
        is_check: fn(&str) -> bool,
    ) -> Result<Self, String> {
        let call = |method, parameters| devtools.call(None, method, parameters, PATIENCE);
        let wanted = json!({ "url": address, "background": false });
        let target = text(&call("Target.createTarget", wanted)?["targetId"]);
        let until = Instant::now() + ADMISSION;
        let mut since = Instant::now();
        while Instant::now() < until && since.elapsed() < ADMITTED {
            std::thread::sleep(LOOK);
            let info = call("Target.getTargetInfo", json!({ "targetId": target }))?;
            let title = text(&info["targetInfo"]["title"]);
            if title.is_empty() || title == "about:blank" || is_check(&title) {
                since = Instant::now();
            }
        }
        let mut tab = Self::attached(devtools, None, target)?;
        let about = "() => { const [answer] = performance.getEntriesByType('navigation'); return [answer?.responseStatus ?? 0, document.contentType, location.protocol]; }";
        let about = tab.script(&tab.page(), about, &[])?;
        if about[2] == "chrome-error:" {
            return Err("the page does not open".into());
        }
        let status = about[0].as_u64().and_then(|status| status.try_into().ok());
        tab.response = Response {
            status: status.unwrap_or_default(),
            kind: text(&about[1]),
        };
        Ok(tab)
    }

    fn attached(
        devtools: &'a DevTools,
        private: Option<Private<'a>>,
        target: String,
    ) -> Result<Self, String> {
        let call = |method, parameters| devtools.call(None, method, parameters, PATIENCE);
        let attached = call(
            "Target.attachToTarget",
            json!({ "targetId": target, "flatten": true }),
        )?;
        let session = text(&attached["sessionId"]);
        let (sender, events) = mpsc::channel();
        devtools.listen(&session, sender);
        let mut tab = Self {
            devtools,
            private,
            session,
            target,
            events,
            sheet: (PART_WIDTH, PART_HEIGHT),
            apart: Vec::new(),
            open: HashMap::new(),
            changed: Instant::now(),
            response: Response::default(),
            worlds: HashMap::new(),
        };
        if tab.private.is_none() {
            let size = tab.call(&tab.session, "Page.getLayoutMetrics", json!({}))?;
            let seen = |name| size["cssVisualViewport"][name].as_f64().unwrap_or_default() as u32;
            let (width, height) = (seen("clientWidth"), seen("clientHeight"));
            tab.sheet = (
                width.clamp(SMALLEST, PART_WIDTH),
                height.clamp(SMALLEST, PART_HEIGHT),
            );
        }
        let size = json!({ "width": PART_WIDTH, "height": HEIGHT, "deviceScaleFactor": 1, "mobile": false });
        tab.call(&tab.session, "Emulation.setDeviceMetricsOverride", size)?;
        tab.prepare(&tab.session)?;
        Ok(tab)
    }

    /// What every session needs before its document loads.
    fn prepare(&self, session: &str) -> Result<(), String> {
        let call = |method, parameters| self.call(session, method, parameters).map(drop);
        call("Page.enable", json!({}))?;
        call("Network.enable", json!({}))?;
        if let Some(private) = &self.private {
            let name = json!({ "userAgent": private.name, "acceptLanguage": private.language });
            call("Emulation.setUserAgentOverride", name)?;
            // Many towns and utilities have certificates with gaps, and nothing secret is ever sent from here.
            let ignore = json!({ "ignore": true });
            call("Security.setIgnoreCertificateErrors", ignore)?;
            // A page's rules for its own scripts would stop those of a plugin, too. In the agent browser they stay, since they protect the sign-ins there.
            call("Page.setBypassCSP", json!({ "enabled": true }))?;
            // Videos and sounds are not read.
            let media = json!({ "patterns": [{ "resourceType": "Media" }] });
            call("Fetch.enable", media)?;
        }
        let apart = json!({
            "autoAttach": true,
            "waitForDebuggerOnStart": true,
            "flatten": true,
            "filter": [{ "type": "iframe" }, { "exclude": true }],
        });
        call("Target.setAutoAttach", apart)
    }

    fn call(&self, session: &str, method: &str, parameters: Value) -> Result<Value, String> {
        self.devtools
            .call(Some(session), method, parameters, PATIENCE)
    }

    /// Goes to an address, and returns when its document is there. The error is a reason without a full stop.
    pub fn go(&mut self, address: &str, patience: Duration) -> Result<(), String> {
        self.response = Response::default();
        let target = json!({ "url": address });
        let gone = self
            .devtools
            .call(Some(&self.session), "Page.navigate", target, patience)?;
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
        self.open.values().any(|since| since.elapsed() < ENDLESS)
    }

    fn take_events(&mut self) {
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
                    self.open.insert((session, id), Instant::now());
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
                let _ = self.call(
                    &session,
                    "Page.handleJavaScriptDialog",
                    json!({ "accept": false }),
                );
            }
            "Target.attachedToTarget" => {
                let frame = Frame {
                    session: text(&parameters["sessionId"]),
                    id: text(&parameters["targetInfo"]["targetId"]),
                    address: text(&parameters["targetInfo"]["url"]),
                };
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
    fn children(&self, parent: &Frame) -> Vec<Frame> {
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

    /// Loads a library into the world of Riggy's scripts.
    pub fn library(&mut self, frame: &Frame, source: &str) -> Result<(), String> {
        self.evaluated(frame, &format!("{source}\n;null")).map(drop)
    }

    fn evaluated(&mut self, frame: &Frame, expression: &str) -> Result<Value, String> {
        let world = match self.worlds.get(&frame.id) {
            Some(&world) => world,
            None => {
                let wanted = json!({ "frameId": frame.id, "worldName": WORLD });
                let world = self.call(&frame.session, "Page.createIsolatedWorld", wanted)?;
                let world = world["executionContextId"].as_i64();
                let world = world.ok_or("the page has no context")?;
                self.worlds.insert(frame.id.clone(), world);
                world
            }
        };
        let wanted = json!({
            "expression": expression,
            "contextId": world,
            "returnByValue": true,
            "awaitPromise": true,
        });
        let mut answer =
            self.devtools
                .call(Some(&frame.session), "Runtime.evaluate", wanted, SCRIPT)?;
        if let Some(fault) = answer.get("exceptionDetails") {
            let fault = fault["exception"]["description"]
                .as_str()
                .or(fault["text"].as_str());
            let fault = fault.and_then(|fault| fault.lines().next());
            return Err(fault.unwrap_or("a script has failed").to_owned());
        }
        Ok(answer["result"]["value"].take())
    }
}

impl Drop for Tab<'_> {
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

fn text(value: &Value) -> String {
    value.as_str().unwrap_or_default().to_owned()
}

/// The part of a tree of frames that begins with this one.
fn node<'a>(tree: &'a Value, id: &str) -> Option<&'a Value> {
    if tree["frame"]["id"] == *id {
        return Some(tree);
    }
    let inside = tree["childFrames"].as_array()?;
    inside.iter().find_map(|child| node(child, id))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_frame_is_found_within_others() {
        let tree = json!({"frame": {"id": "a"}, "childFrames": [
            {"frame": {"id": "b"}},
            {"frame": {"id": "c"}, "childFrames": [{"frame": {"id": "d", "url": "x"}}]},
        ]});
        assert_eq!(node(&tree, "d").unwrap()["frame"]["url"], "x");
        assert!(node(&tree, "e").is_none());
    }
}
