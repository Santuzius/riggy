//! Which browsers there are, and what the user has chosen about the one for the agents. The choices are kept in `settings.json` next to the profiles, where agent-web-renderer finds them too.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::{fs, io};

use riggy_domain::agent_browser::{Extension, InstalledBrowser, NONE};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::files::replace;
use crate::processes::tools;

const USUAL_PORT: u16 = 9333;
const STORE: &str = "https://chromewebstore.google.com/detail/";
const UPDATES: &str = "https://clients2.google.com/service/update2/crx";

/// A browser that is built from Chromium.
pub(super) struct Kind {
    pub key: &'static str,
    pub name: &'static str,
    /// What its program may be called.
    commands: &'static [&'static str],
    /// Whether it installs extensions that are named in files of the profile. In Chromium's `chrome_paths.cc` only builds with Chromium's own branding do, so Google Chrome does not. Edge is closed source, but does (tested with version 159).
    installs_extensions: bool,
}

/// In the order in which they are taken if the user has not chosen one.
const KINDS: [Kind; 5] = [
    Kind {
        key: "vivaldi",
        name: "Vivaldi",
        commands: &["vivaldi", "vivaldi-stable"],
        installs_extensions: true,
    },
    Kind {
        key: "chrome",
        name: "Google Chrome",
        commands: &["google-chrome", "google-chrome-stable"],
        installs_extensions: false,
    },
    Kind {
        key: "edge",
        name: "Microsoft Edge",
        commands: &["microsoft-edge", "microsoft-edge-stable"],
        installs_extensions: true,
    },
    Kind {
        key: "brave",
        name: "Brave",
        commands: &["brave", "brave-browser", "brave-browser-stable"],
        installs_extensions: true,
    },
    Kind {
        key: "chromium",
        name: "Chromium",
        commands: &["chromium", "chromium-browser"],
        installs_extensions: true,
    },
];

/// An extension for the agents' profile. All are installed unless the user turns one off.
struct Helper {
    key: &'static str,
    name: &'static str,
    /// Its number in the Chrome Web Store.
    id: &'static str,
    purpose: &'static str,
}

const HELPERS: [Helper; 3] = [
    Helper {
        key: BROWSER_MCP,
        name: "Browser MCP",
        id: "bjfgambnhccakkhmkepdoekmckoijdlc",
        purpose: "lets agents click and type in this browser",
    },
    Helper {
        key: "consent-o-matic",
        name: "Consent-O-Matic",
        id: "mdjildafknihdffpkfmmpnpoiajfjnjd",
        purpose: "answers cookie banners",
    },
    Helper {
        key: "fingerprint-spoofer",
        name: "Fingerprint Spoofer",
        id: "facgnnelgcipeopfbjcajpaibhhdjgcp",
        purpose: "makes it harder to recognise this browser",
    },
];
const BROWSER_MCP: &str = "browser-mcp";

/// Browser MCP's only where it clicks. Where it was installed before, it stays as it is.
fn helpers(with_browser_mcp: bool) -> impl Iterator<Item = &'static Helper> {
    HELPERS
        .iter()
        .filter(move |helper| with_browser_mcp || helper.key != BROWSER_MCP)
}

impl Kind {
    pub fn program(&self) -> Option<PathBuf> {
        let mut commands = self.commands.iter();
        commands.find_map(|command| tools::installed(command.as_ref()))
    }
}

/// The browsers on this computer.
pub(super) fn installed() -> Vec<InstalledBrowser> {
    let present = KINDS.iter().filter(|kind| kind.program().is_some());
    let named = |kind: &Kind| InstalledBrowser {
        key: kind.key.into(),
        name: kind.name.into(),
    };
    present.map(named).collect()
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(default)]
pub(super) struct Choices {
    /// The key of a browser or [`NONE`].
    #[serde(skip_serializing_if = "Option::is_none")]
    pub browser: Option<String>,
    #[serde(skip_serializing_if = "BTreeSet::is_empty")]
    pub extensions_off: BTreeSet<String>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub hidden_from_taskbar: bool,
    #[serde(skip_serializing_if = "is_usual")]
    pub port: u16,
}

#[allow(clippy::trivially_copy_pass_by_ref, reason = "serde wants it so")]
fn is_usual(port: &u16) -> bool {
    *port == USUAL_PORT
}

impl Default for Choices {
    fn default() -> Self {
        Self {
            browser: None,
            extensions_off: BTreeSet::new(),
            hidden_from_taskbar: false,
            port: USUAL_PORT,
        }
    }
}

fn file(config: &Path) -> PathBuf {
    config.join("settings.json")
}

/// What is in the file; nothing if there is none.
fn text(config: &Path) -> Result<String, String> {
    match fs::read_to_string(file(config)) {
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok("{}".into()),
        read => read.map_err(|err| err.to_string()),
    }
}

impl Choices {
    pub fn read(config: &Path) -> Result<Self, String> {
        serde_json::from_str(&text(config)?)
            .map_err(|err| format!("{} is not valid: {err}", file(config).display()))
    }

    /// Writes them next to what else is in the file.
    pub fn write(&self, config: &Path) -> io::Result<()> {
        let mut all: Map<String, Value> =
            serde_json::from_str(&text(config).map_err(io::Error::other)?)?;
        for name in ["browser", "extensions_off", "hidden_from_taskbar", "port"] {
            all.remove(name);
        }
        if let Value::Object(own) = serde_json::to_value(self)? {
            all.extend(own);
        }
        replace(&file(config), &(serde_json::to_string_pretty(&all)? + "\n"))
    }

    /// The chosen browser, or else the first one that is installed. The reason is for an agent.
    pub fn browser(&self) -> Result<&'static Kind, String> {
        let is_there = |kind: &&Kind| kind.program().is_some();
        let Some(key) = &self.browser else {
            let names = KINDS.map(|kind| kind.name).join(", ");
            let first = KINDS.iter().find(is_there);
            return first.ok_or_else(|| format!("none of these is installed: {names}"));
        };
        if key == NONE {
            return Err("the user wants no browser for agents. Only they can change that, in Riggy's settings".into());
        }
        let chosen = KINDS.iter().find(|kind| kind.key == key);
        chosen.filter(is_there).ok_or_else(|| {
            format!("{key}, which the user has chosen for the agents, is not installed")
        })
    }

    pub fn extensions(&self, with_browser_mcp: bool) -> Vec<Extension> {
        let told = |helper: &Helper| Extension {
            key: helper.key.into(),
            name: helper.name.into(),
            purpose: helper.purpose.into(),
            on: !self.extensions_off.contains(helper.key),
        };
        helpers(with_browser_mcp).map(told).collect()
    }

    /// Creates the profile if needed and names the extensions in it. Returns the pages in the store of those that are new if the browser does not install them by itself, so that the user can add them there.
    ///
    /// The files are written for every browser: where they are not read, they tell which pages have been shown, so that an extension the user did not want is not offered with every start.
    pub fn prepare(
        &self,
        browser: &Kind,
        profile: &Path,
        with_browser_mcp: bool,
    ) -> io::Result<Vec<String>> {
        let folder = profile.join("External Extensions");
        fs::create_dir_all(&folder)?;
        fs::write(profile.join("First Run"), "")?;
        let mut new = Vec::new();
        for helper in helpers(with_browser_mcp) {
            let file = folder.join(format!("{}.json", helper.id));
            let is_named = file.exists();
            if self.extensions_off.contains(helper.key) {
                if is_named {
                    fs::remove_file(file)?;
                }
            } else if !is_named {
                fs::write(file, json!({ "external_update_url": UPDATES }).to_string())?;
                new.push(format!("{STORE}{}", helper.id));
            }
        }
        if browser.installs_extensions {
            new.clear();
        }
        Ok(new)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_profile_names_the_extensions_that_are_wanted() {
        let profile = std::env::temp_dir().join(format!("riggy-profile-{}", std::process::id()));
        let _ = fs::remove_dir_all(&profile);
        let named = || {
            let files = fs::read_dir(profile.join("External Extensions")).unwrap();
            files.count()
        };
        let [vivaldi, chrome, ..] = &KINDS;
        let mut choices = Choices::default();
        // Chrome leaves it to the user, who is asked once.
        let pages = choices.prepare(chrome, &profile, false).unwrap();
        assert_eq!((pages.len(), named()), (2, 2));
        assert!(pages[0].starts_with(STORE));
        let again = choices.prepare(chrome, &profile, false).unwrap();
        assert_eq!(again, Vec::<String>::new());
        let by_itself = choices.prepare(vivaldi, &profile, true).unwrap();
        assert_eq!((by_itself.len(), named()), (0, 3));
        choices.extensions_off = [BROWSER_MCP, "consent-o-matic"].map(Into::into).into();
        // Browser MCP is no longer Riggy's business.
        choices.prepare(vivaldi, &profile, false).unwrap();
        assert_eq!(named(), 2);
        fs::remove_dir_all(profile).unwrap();
    }
}
