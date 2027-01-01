//! One page in the invisible browser, in a session of its own.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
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
/// After this long a page without a title counts as let in, too.
const UNTITLED: Duration = Duration::from_secs(4);
const EMPTY: &str = "about:blank";
const SILENT: &str = "the website does not answer";
/// How long a page may take to hear of a moved pointer.
const POINTED: Duration = Duration::from_millis(250);
/// Scripts run in a world of their own, in which the page cannot change them, nor they the page's own.
const WORLD: &str = "riggy";
const JOIN: &str = include_str!("scripts/join.js");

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

/// What makes a tab independent of all others.
struct Private {
    context: String,
    /// As the browser introduces itself.
    name: String,
    /// In which websites are asked to answer.
    language: String,
}

impl Tab {
    /// An empty one in the browser for reading. `language` is the one in which websites are asked to answer, such as `de-DE`, and `vpn` the address of the VPN that the page is reached through.
    pub fn opened(
        browser: &Browser,
        language: &str,
        vpn: Option<&str>,
        bypass: Option<&str>,
    ) -> Result<Self, String> {
        let call = |method, parameters| browser.devtools.call(None, method, parameters, PATIENCE);
        let mut wanted = json!({ "disposeOnDetach": true });
        if let Some(vpn) = vpn {
            wanted["proxyServer"] = vpn.into();
        }
        if let Some(bypass) = bypass {
            wanted["proxyBypassList"] = bypass.into();
        }
        let context = call("Target.createBrowserContext", wanted)?;
        let context = text(&context["browserContextId"]);
        let refuse = json!({ "behavior": "deny", "browserContextId": context });
        call("Browser.setDownloadBehavior", refuse)?;
        let wanted = json!({ "url": "about:blank", "browserContextId": context, "width": PART_WIDTH, "height": HEIGHT });
        let target = text(&call("Target.createTarget", wanted)?["targetId"]);
        let private = Private {
            context,
            name: browser.name.clone(),
            language: language.into(),
        };
        Self::attached(&browser.devtools, Some(private), target)?.sized()
    }

    /// A page in the agent browser, in front of its others, since some browsers draw no tab behind them.
    pub fn in_agent_browser(
        devtools: &Arc<DevTools>,
        address: &str,
        is_check: fn(&str) -> bool,
    ) -> Result<Self, String> {
        let target = created(devtools, address, false)?;
        Self::admitted(devtools, target, is_check)?
            .arrived(address)?
            .sized()
    }

    /// A page in the agent browser for somebody who uses it. It stays as large as the window, and takes itself for the one the user looks at.
    pub fn for_use(
        devtools: &Arc<DevTools>,
        address: &str,
        is_check: fn(&str) -> bool,
    ) -> Result<Self, String> {
        let target = created(devtools, address, true)?;
        Self::taken_over(devtools, target, is_check)?.arrived(address)
    }

    /// The same with a tab that another page has opened.
    pub fn taken_over(
        devtools: &Arc<DevTools>,
        target: String,
        is_check: fn(&str) -> bool,
    ) -> Result<Self, String> {
        let tab = Self::admitted(devtools, target, is_check)?;
        let on = json!({ "enabled": true });
        tab.call(&tab.session, "Emulation.setFocusEmulationEnabled", on)?;
        // Otherwise a drag would be one of the desktop, with the user's pointer.
        let on = json!({ "enabled": true });
        tab.call(&tab.session, "Input.setInterceptDrags", on)?;
        Ok(tab)
    }

    /// Nothing touches the tab before the website has let it in: whoever looks whether a human is there also looks for tools of developers.
    fn admitted(
        devtools: &Arc<DevTools>,
        target: String,
        is_check: fn(&str) -> bool,
    ) -> Result<Self, String> {
        let until = Instant::now() + ADMISSION;
        let mut since = Instant::now();
        let mut was_check = false;
        loop {
            std::thread::sleep(LOOK);
            let info = json!({ "targetId": target });
            let info = devtools.call(None, "Target.getTargetInfo", info, PATIENCE)?;
            let (title, address) = (
                text(&info["targetInfo"]["title"]),
                text(&info["targetInfo"]["url"]),
            );
            let is_check = is_check(&title);
            was_check |= is_check;
            let is_empty = address.is_empty() || address == EMPTY;
            // Until the page is there, its address is its title, and some never have another one.
            if title.is_empty() || title == EMPTY || is_check {
                since = Instant::now();
            }
            let waited = ADMISSION.saturating_sub(until.saturating_duration_since(Instant::now()));
            let is_untitled = !was_check && !is_empty && waited >= UNTITLED;
            if since.elapsed() >= ADMITTED || is_untitled {
                break;
            }
            if waited >= ADMISSION {
                if is_empty {
                    let _ = devtools.call(
                        None,
                        "Target.closeTarget",
                        json!({ "targetId": target }),
                        PATIENCE,
                    );
                    return Err(SILENT.into());
                }
                break;
            }
        }
        let attached = Self::attached(devtools, None, target);
        // Some tabs answer nothing before their website does.
        let silent = |reason: String| match reason.contains("does not answer") {
            true => SILENT.into(),
            false => reason,
        };
        let mut tab = attached.map_err(silent)?;
        tab.look_at_response()?;
        Ok(tab)
    }

    /// Returns when the page at this address has come. Until the website answers, other tabs show an empty page, which looks like one that is there.
    fn arrived(mut self, address: &str) -> Result<Self, String> {
        let until = Instant::now() + ADMISSION;
        while address != EMPTY && self.look_at_response()? == EMPTY {
            if Instant::now() >= until {
                let target = json!({ "targetId": self.target });
                let _ = (self.devtools).call(None, "Target.closeTarget", target, PATIENCE);
                return Err(SILENT.into());
            }
            self.wait(LOOK);
        }
        Ok(self)
    }

    /// Finds out how the website has answered, and returns where the tab is now.
    fn look_at_response(&mut self) -> Result<String, String> {
        let about = "() => { const [answer] = performance.getEntriesByType('navigation'); return [answer?.responseStatus ?? 0, document.contentType, location.protocol, location.href]; }";
        let about = self.script(&self.page(), about, &[])?;
        if about[2] == "chrome-error:" {
            return Err("the page does not open".into());
        }
        let status = about[0].as_u64().and_then(|status| status.try_into().ok());
        self.response = Response {
            status: status.unwrap_or_default(),
            kind: text(&about[1]),
        };
        Ok(text(&about[3]))
    }

    fn attached(
        devtools: &Arc<DevTools>,
        private: Option<Private>,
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
        let tab = Self {
            devtools: devtools.clone(),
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
            answer: None,
            said: Vec::new(),
            dragged: None,
        };
        tab.prepare(&tab.session)?;
        Ok(tab)
    }

    /// As large as is best for reading.
    fn sized(self) -> Result<Self, String> {
        let mut tab = self;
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

/// Opens a tab and returns its number.
fn created(devtools: &DevTools, address: &str, background: bool) -> Result<String, String> {
    let wanted = json!({ "url": address, "background": background });
    let created = devtools.call(None, "Target.createTarget", wanted, PATIENCE)?;
    Ok(text(&created["targetId"]))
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

pub(super) fn text(value: &Value) -> String {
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
