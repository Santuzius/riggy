//! The port where the agent browser answers over HTTP.

use std::time::Duration;

use serde::Deserialize;

/// How long the browser may take to open or close a tab.
pub(super) const PATIENCE: Duration = Duration::from_secs(10);
/// How long it may take to say that it is there.
const GREETING: Duration = Duration::from_secs(2);

#[derive(Clone, Copy)]
pub(super) struct Port(pub u16);

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Version {
    web_socket_debugger_url: String,
}

/// A tab, or something else that DevTools can look into.
#[derive(Deserialize)]
pub(super) struct Target {
    pub id: String,
    pub url: String,
    #[serde(rename = "type")]
    kind: String,
}

impl Port {
    pub fn url(self, path: &str) -> String {
        format!("http://127.0.0.1:{}/json/{path}", self.0)
    }

    /// The address of the running browser's DevTools; none if it does not run.
    pub fn address(self) -> Option<String> {
        let mut answer = agent(GREETING).get(self.url("version")).call().ok()?;
        let version: Version = answer.body_mut().read_json().ok()?;
        Some(version.web_socket_debugger_url)
    }

    /// The open tabs, the one used last before the others.
    pub fn pages(self) -> Result<Vec<Target>, ureq::Error> {
        let mut answer = agent(PATIENCE).get(self.url("list")).call()?;
        let mut targets: Vec<Target> = answer.body_mut().read_json()?;
        targets.retain(|target| target.kind == "page");
        Ok(targets)
    }

    /// The number and the address of each tab with a page in it.
    pub fn open_pages(self) -> Result<Vec<(String, String)>, ureq::Error> {
        let pages = self.pages()?.into_iter();
        let pages = pages.filter(|page| !is_empty(&page.url));
        Ok(pages.map(|page| (page.id, page.url)).collect())
    }

    /// Opens a page in a new tab.
    pub fn open(self, url: &str) -> Result<Target, ureq::Error> {
        // The browser takes this apart again.
        let url: String = (url.bytes())
            .map(|byte| {
                if byte.is_ascii_alphanumeric() || b"-._~:/".contains(&byte) {
                    char::from(byte).to_string()
                } else {
                    format!("%{byte:02X}")
                }
            })
            .collect();
        let address = self.url(&format!("new?{url}"));
        let mut answer = agent(PATIENCE).put(address).send_empty()?;
        answer.body_mut().read_json()
    }

    pub fn activate(self, page: &Target) -> Result<(), ureq::Error> {
        self.ask(&format!("activate/{}", page.id))
    }

    pub fn close(self, page: &Target) -> Result<(), ureq::Error> {
        self.ask(&format!("close/{}", page.id))
    }

    fn ask(self, path: &str) -> Result<(), ureq::Error> {
        agent(PATIENCE).get(self.url(path)).call().map(drop)
    }
}

fn agent(patience: Duration) -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(patience))
        // It runs on this computer.
        .proxy(None)
        .build()
        .into()
}

/// Whether this is the address of an empty tab or a start page, under the names of the different browsers. Pages of extensions count too, since some open one by themselves when they are new.
fn is_empty(url: &str) -> bool {
    const STARTS: [&str; 4] = [
        "newtab",
        "new-tab-page",
        "vivaldi-webui/startpage",
        "startpage",
    ];
    let own = ["chrome://", "edge://", "brave://", "vivaldi://"];
    let own = own.iter().find_map(|scheme| url.strip_prefix(scheme));
    url.is_empty()
        || url.starts_with("about:blank")
        || url.starts_with("chrome-extension://")
        || url.starts_with("https://ntp.msn.com/")
        || own.is_some_and(|page| STARTS.iter().any(|start| page.starts_with(start)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn start_pages_are_empty() {
        for url in [
            "",
            "about:blank",
            "chrome://newtab/",
            "vivaldi://vivaldi-webui/startpage?section=Speed-dials",
            "https://ntp.msn.com/edge/ntp?locale=de",
            "chrome-extension://mdjildafknihdffpkfmmpnpoiajfjnjd/options.html",
        ] {
            assert!(is_empty(url), "{url}");
        }
        for url in ["https://a.org", "chrome://settings", "http://newtab/"] {
            assert!(!is_empty(url), "{url}");
        }
    }
}
