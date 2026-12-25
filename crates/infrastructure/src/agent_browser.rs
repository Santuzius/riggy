//! The browser for the agents, which agent-web-renderer finds, starts and brings to the front: an installed one with a profile of its own.

use std::process::Stdio;

use riggy_domain::ports::AgentBrowser;
use riggy_domain::settings::BrowserSettings;

use crate::processes::tools::command;

pub struct RenderersBrowser;

impl AgentBrowser for RenderersBrowser {
    fn is_installed(&self, settings: &BrowserSettings) -> bool {
        command(&settings.renderer_with("browser")).is_ok()
    }

    /// Whether it runs already is agent-web-renderer's business, so there is never a second one, whoever starts it.
    fn start(&self, settings: &BrowserSettings) -> Result<(), String> {
        run(settings, &[])
    }

    fn show(&self, settings: &BrowserSettings, url: Option<&str>) -> Result<(), String> {
        let arguments: Vec<_> = std::iter::once("show").chain(url).collect();
        run(settings, &arguments)
    }
}

/// Runs `agent-web-renderer browser` with `arguments`.
fn run(settings: &BrowserSettings, arguments: &[&str]) -> Result<(), String> {
    let output = command(&settings.renderer_with("browser"))?
        .args(arguments)
        .stdin(Stdio::null())
        .output()
        .map_err(|err| err.to_string())?;
    if output.status.success() {
        Ok(())
    } else {
        Err(reason(&String::from_utf8_lossy(&output.stderr)))
    }
}

/// The last line of its complaint, without its name.
fn reason(complaint: &str) -> String {
    let line = complaint.trim().lines().last();
    line.unwrap_or("agent-web-renderer gives no reason")
        .trim_start_matches("agent-web-renderer: ")
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_reason_is_the_last_line_without_the_name() {
        let complaint = "Something else\nagent-web-renderer: no browser is installed\n";
        assert_eq!(reason(complaint), "no browser is installed");
        assert_eq!(reason(""), "agent-web-renderer gives no reason");
    }

    #[test]
    fn a_failure_is_told_and_a_missing_program_too() {
        let with = |renderer: &[&str]| BrowserSettings {
            renderer: renderer.iter().map(|&word| word.into()).collect(),
            ..BrowserSettings::default()
        };
        // The shell gets "browser", "show" and the address as arguments of the script.
        let script = r#"test "$*" = "show https://example.org" || { echo "$*" >&2; exit 1; }"#;
        let shell = with(&["sh", "-c", script]);
        let shown = RenderersBrowser.show(&shell, Some("https://example.org"));
        assert_eq!(shown, Ok(()));
        assert_eq!(RenderersBrowser.show(&shell, None), Err("show".to_owned()));
        let missing = with(&["riggy-has-no-such-program"]);
        assert!(!RenderersBrowser.is_installed(&missing));
        assert!(RenderersBrowser.start(&missing).is_err());
    }
}
