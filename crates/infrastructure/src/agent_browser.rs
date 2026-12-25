//! The browser for the agents, which agent-web-renderer starts: an installed one with a profile of its own that listens for DevTools on this computer.

use std::fmt::Write;
use std::process::Stdio;
use std::time::Duration;

use riggy_domain::ports::AgentBrowser;
use riggy_domain::settings::BrowserSettings;

use crate::processes::tools::command;

/// How long the running browser may take to open a tab.
const PATIENCE: Duration = Duration::from_secs(10);

pub struct RenderersBrowser;

impl AgentBrowser for RenderersBrowser {
    fn start(&self, settings: &BrowserSettings) -> Result<(), String> {
        address(settings).map(|_| ())
    }

    fn open(&self, settings: &BrowserSettings, url: &str) -> Result<(), String> {
        let address = format!("http://{}/json/new?{}", address(settings)?, encoded(url));
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_global(Some(PATIENCE))
            .build()
            .into();
        agent
            .put(address)
            .send_empty()
            .map(|_| ())
            .map_err(|err| format!("the agent browser does not open it ({err})"))
    }
}

/// Where the browser listens, as `host:port`. It is started if it does not run, which agent-web-renderer finds out itself, so there is never a second one.
fn address(settings: &BrowserSettings) -> Result<String, String> {
    let output = command(&settings.renderer_with("browser"))?
        .stdin(Stdio::null())
        .output()
        .map_err(|err| err.to_string())?;
    let (told, complaint) = (
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr),
    );
    host(&told).map(str::to_owned).ok_or_else(|| {
        let reason = complaint.lines().last().unwrap_or("it gives no address");
        reason.trim_start_matches("agent-web-renderer: ").into()
    })
}

/// The host and port in the last line, such as `ws://127.0.0.1:9333/devtools/browser/…`.
fn host(told: &str) -> Option<&str> {
    let (_, address) = told.trim().lines().last()?.split_once("ws://")?;
    address.split('/').next().filter(|host| !host.is_empty())
}

/// `url` as the only thing after a question mark; the browser turns it back.
fn encoded(url: &str) -> String {
    url.bytes().fold(String::new(), |mut encoded, byte| {
        if byte.is_ascii_alphanumeric() || b"-._~:/".contains(&byte) {
            encoded.push(byte.into());
        } else {
            let _ = write!(encoded, "%{byte:02X}");
        }
        encoded
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_address_comes_from_the_last_line() {
        let told = "Something else\nws://127.0.0.1:9333/devtools/browser/1-2\n";
        assert_eq!(host(told), Some("127.0.0.1:9333"));
        assert_eq!(host(""), None);
        assert_eq!(host("no browser"), None);
    }

    #[test]
    fn an_address_stays_in_one_piece() {
        assert_eq!(
            encoded("https://a.de/ü?q=1&r=%20#x"),
            "https://a.de/%C3%BC%3Fq%3D1%26r%3D%2520%23x"
        );
    }
}
