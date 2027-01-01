//! Opens a tab, or takes one over, and gets it ready.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use riggy_domain::reading::{PART_HEIGHT, PART_WIDTH};
use serde_json::json;

use super::{LOOK, PATIENCE, Response, Tab, text};
use crate::web_pages::browser::Browser;
use crate::web_pages::devtools::DevTools;

/// High, since long lists load as much as fits in.
const HEIGHT: u32 = 2000;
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

/// What makes a tab independent of all others.
pub(super) struct Private {
    pub(super) context: String,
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
    pub(super) fn prepare(&self, session: &str) -> Result<(), String> {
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
}

/// Opens a tab and returns its number.
fn created(devtools: &DevTools, address: &str, background: bool) -> Result<String, String> {
    let wanted = json!({ "url": address, "background": background });
    let created = devtools.call(None, "Target.createTarget", wanted, PATIENCE)?;
    Ok(text(&created["targetId"]))
}
