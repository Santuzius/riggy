//! What the user can choose about the browser for the agents. The choices are kept next to its profiles, where agent-web-renderer finds them too, since agents use that browser without Riggy as well.

use serde::{Deserialize, Serialize};

/// The key of the choice to have no agent browser.
pub const NONE: &str = "none";

/// The choices there are on this computer, and what the user has chosen.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BrowserChoices {
    /// Those that are installed.
    pub browsers: Vec<InstalledBrowser>,
    /// The key of the chosen one or [`NONE`]. Without a choice agents get the first one.
    pub browser: Option<String>,
    pub extensions: Vec<Extension>,
    /// None where a window cannot be kept out of the taskbar.
    pub hidden_from_taskbar: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstalledBrowser {
    pub key: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Extension {
    pub key: String,
    pub name: String,
    /// Goes on after the name, such as "answers cookie banners".
    pub purpose: String,
    pub on: bool,
}

impl BrowserChoices {
    /// The key of what counts: a browser, which may have been removed since, or [`NONE`]. No key if there is nothing to choose from.
    pub fn in_use(&self) -> Option<&str> {
        let first = || self.browsers.first().map(|browser| browser.key.as_str());
        self.browser.as_deref().or_else(first)
    }

    pub fn has(&self, key: &str) -> bool {
        self.browsers.iter().any(|browser| browser.key == key)
    }
}

/// What the user chooses.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BrowserChange {
    /// The key of a browser, or [`NONE`].
    Use(String),
    Extension {
        key: String,
        on: bool,
    },
    HideFromTaskbar(bool),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn without_a_choice_the_first_browser_counts() {
        let mut choices = BrowserChoices::default();
        assert_eq!(choices.in_use(), None);
        choices.browsers = ["vivaldi", "edge"]
            .map(|key| InstalledBrowser {
                key: key.into(),
                name: key.into(),
            })
            .into();
        assert_eq!(choices.in_use(), Some("vivaldi"));
        choices.browser = Some(NONE.into());
        assert_eq!(choices.in_use(), Some(NONE));
        assert!(choices.has("edge") && !choices.has(NONE));
    }
}
