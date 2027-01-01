//! Plugins: what Riggy has to know of single websites to read them well. Each is a folder with a description, `plugin.toml`, and scripts that run only inside the page.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use regex::Regex;
use riggy_domain::reading::Manners;
use serde::Deserialize;

use crate::packs::{Origin, Pack, Release, Source};

const DESCRIPTION: &str = "plugin.toml";
/// What every script gets as its second argument.
pub(super) const TOOLS: &str = include_str!("scripts/tools.js");
/// How many different hints of one plugin are worth a note.
const MOST_HINTS: usize = 3;

/// Whose signature counts on the plugins that Riggy fetches.
const KEY: &str = include_str!("plugins.pub");

/// The plugins that Riggy fetches into `folder`, from a repository of their own.
pub fn pack(folder: PathBuf) -> Pack {
    let origin = Origin {
        key: "plugins",
        name: "the plugins",
        source: Source::Riggy(Release {
            address: "https://github.com/Santuzius/riggy-plugins/releases/download/plugins".into(),
            format: 1,
            ending: ".tar.zst",
            signer: KEY.into(),
        }),
        is_needless: || false,
        // One that cannot be used must not keep the others from coming or going; its fault is told with each page.
        trial: Arc::new(|_| Ok(())),
        runs: false,
    };
    Pack::new(origin, None, folder)
}

#[derive(Clone, Debug, Deserialize)]
#[serde(try_from = "String")]
struct Pattern(Regex);

impl TryFrom<String> for Pattern {
    type Error = regex::Error;

    fn try_from(pattern: String) -> Result<Self, Self::Error> {
        Regex::new(&pattern).map(Self)
    }
}

/// What a website needs to be read.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Plugin {
    pub name: String,
    /// Domains, to which their subdomains belong.
    #[serde(default)]
    websites: Vec<String>,
    /// Websites under any other domain are told by this in their HTML.
    #[serde(default)]
    marks: Vec<Pattern>,
    /// The fewest seconds between two pages.
    #[serde(default)]
    pause: u32,
    /// All its websites count as one, and the next page waits until the one before is read.
    #[serde(default)]
    one_at_a_time: bool,
    #[serde(default)]
    pages: Vec<Kind>,
    #[serde(default)]
    hints: Vec<Hint>,
}

/// A kind of page, which needs something of its own.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Kind {
    /// What follows the domain, beginning with `/`. Every page if it is missing.
    address: Option<Pattern>,
    /// Open it in the agent browser at once.
    #[serde(default)]
    agent_browser: bool,
    /// What the address gets at its end unless it is there, such as `all=true`.
    add: Option<String>,
    /// An element without which the page is not there yet, as a CSS selector.
    pub wait_for: Option<String>,
    /// What to click, one after the other, as CSS selectors.
    #[serde(default)]
    pub press: Vec<String>,
    /// What is no part of the page, as CSS selectors.
    #[serde(default)]
    pub leave_out: Vec<String>,
    /// The name of a file with a function in JavaScript that returns the text.
    script: Option<String>,
    /// What is in that file.
    #[serde(skip)]
    pub source: Option<String>,
}

/// What a page of any other website has to do with this one.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Hint {
    /// What is in the HTML of such a page.
    found: Pattern,
    /// A place that fits this, too, does not count.
    unless: Option<Pattern>,
    /// For the agent. `$1` stands for the first group of `found`.
    text: String,
}

impl Plugin {
    /// `file` returns what is in a file of its folder.
    fn read(file: &dyn Fn(&str) -> Result<String, String>) -> Result<Self, String> {
        let read = |name: &str| file(name).map_err(|reason| format!("{name}: {reason}"));
        let description = read(DESCRIPTION)?;
        let plugin = toml::from_str(&description);
        let mut plugin: Self = plugin.map_err(|err| {
            let line = err.span().map_or(0, |span| {
                description[..span.start].matches('\n').count() + 1
            });
            format!("{DESCRIPTION}, line {line}: {}", err.message())
        })?;
        for kind in &mut plugin.pages {
            let Some(name) = &kind.script else { continue };
            if name.contains(['/', '\\']) {
                return Err(format!("{name} has to be a file next to {DESCRIPTION}"));
            }
            kind.source = Some(read(name)?);
        }
        Ok(plugin)
    }

    fn is_for(&self, host: &str) -> bool {
        self.websites.iter().any(|website| {
            let rest = host.strip_suffix(website.as_str());
            rest.is_some_and(|rest| rest.is_empty() || rest.ends_with('.'))
        })
    }

    /// The first kind that fits what follows the domain.
    fn kind(&self, path: &str) -> Option<&Kind> {
        self.pages.iter().find(|kind| {
            let address = kind.address.as_ref();
            address.is_none_or(|Pattern(address)| address.is_match(path))
        })
    }
}

/// A plugin with its kind of page that fits.
#[derive(Clone, Copy)]
pub(super) struct Fitting<'a> {
    pub plugin: &'a Plugin,
    pub kind: &'a Kind,
}

/// The plugins as they are at the moment.
pub(super) struct Plugins {
    all: Vec<Plugin>,
    /// Why some cannot be used.
    pub faults: Vec<String>,
}

impl Plugins {
    /// Those in these folders. One takes the place of another with the same name in a folder before. They are read anew each time, so that whoever writes one sees at once what it does.
    pub fn present(folders: &[PathBuf]) -> Self {
        let mut by_folder = HashMap::new();
        let mut faults = Vec::new();
        let entries = folders.iter().flat_map(std::fs::read_dir).flatten();
        for entry in entries.flatten() {
            let folder = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') || !folder.is_dir() {
                continue;
            }
            let file = |name: &str| {
                std::fs::read_to_string(folder.join(name)).map_err(|err| err.to_string())
            };
            match Plugin::read(&file) {
                Ok(plugin) => drop(by_folder.insert(name, plugin)),
                Err(reason) => faults.push(format!("the plugin {name} cannot be used: {reason}")),
            }
        }
        let mut all: Vec<_> = by_folder.into_iter().collect();
        all.sort_by(|(one, _), (other, _)| one.cmp(other));
        Self {
            all: all.into_iter().map(|(_, plugin)| plugin).collect(),
            faults,
        }
    }

    /// The one for the website of this address, whatever the page.
    fn by_address(&self, address: &str) -> Option<(&Plugin, String)> {
        let (host, path) = split(address)?;
        let plugin = self.all.iter().find(|plugin| plugin.is_for(&host))?;
        Some((plugin, path))
    }

    pub fn manners(&self, address: &str) -> Manners {
        let Some((plugin, path)) = self.by_address(address) else {
            return Manners::default();
        };
        Manners {
            shared_by: plugin.one_at_a_time.then(|| plugin.name.clone()),
            pause: Duration::from_secs(plugin.pause.into()),
            in_agent_browser: plugin.kind(&path).is_some_and(|kind| kind.agent_browser),
        }
    }

    /// The address with what its plugin wants to have in it.
    pub fn completed(&self, address: &str) -> String {
        let added = self.by_address(address).and_then(|(plugin, path)| {
            let added = plugin.kind(&path)?.add.as_ref()?;
            let name = added.split('=').next().unwrap_or_default();
            let mut known = path.split(['?', '&']).skip(1);
            let is_there = known.any(|part| part.split('=').next() == Some(name));
            (!is_there).then_some(added)
        });
        let Some(added) = added else {
            return address.into();
        };
        let (rest, place) = match address.split_once('#') {
            Some((rest, place)) => (rest, format!("#{place}")),
            None => (address, String::new()),
        };
        let sign = if rest.contains('?') { '&' } else { '?' };
        format!("{rest}{sign}{added}{place}")
    }

    /// Whether the website is known by its address.
    pub fn is_known(&self, address: &str) -> bool {
        self.by_address(address).is_some()
    }

    /// What fits a page by its address, or else by its HTML.
    pub fn fitting(&self, address: &str, html: &str) -> Option<Fitting<'_>> {
        if let Some((plugin, path)) = self.by_address(address) {
            let kind = plugin.kind(&path)?;
            return Some(Fitting { plugin, kind });
        }
        let (_, path) = split(address)?;
        self.all.iter().find_map(|plugin| {
            // First the address, which is quicker.
            let kind = plugin.kind(&path).filter(|_| !plugin.marks.is_empty())?;
            let marks = &mut plugin.marks.iter();
            let is_marked = marks.any(|Pattern(mark)| mark.is_match(html));
            is_marked.then_some(Fitting { plugin, kind })
        })
    }

    /// What a page says about other websites that have a plugin.
    pub fn hints(&self, address: &str, html: &str) -> Vec<String> {
        let host = split(address).map(|(host, _)| host).unwrap_or_default();
        let others = self.all.iter().filter(|plugin| !plugin.is_for(&host));
        let mut hints = Vec::new();
        for plugin in others {
            let mut own: Vec<String> = Vec::new();
            for hint in &plugin.hints {
                for found in hint.found.0.captures_iter(html) {
                    let unless = hint.unless.as_ref();
                    if unless.is_some_and(|Pattern(unless)| unless.is_match(&found[0])) {
                        continue;
                    }
                    let mut text = String::new();
                    found.expand(&hint.text, &mut text);
                    if own.len() < MOST_HINTS && !own.contains(&text) {
                        own.push(text);
                    }
                }
            }
            hints.extend(own);
        }
        hints
    }
}

/// The domain of an address in small letters, and what follows it up to a `#`, at least `/`.
fn split(address: &str) -> Option<(String, String)> {
    let (_, rest) = address.split_once("://")?;
    let rest = rest.split('#').next().unwrap_or_default();
    let (host, path) = rest.split_at(rest.find(['/', '?']).unwrap_or(rest.len()));
    let host = host.rsplit('@').next().unwrap_or_default();
    let host = host.split(':').next().unwrap_or_default();
    let slash = if path.starts_with('/') { "" } else { "/" };
    Some((host.to_ascii_lowercase(), format!("{slash}{path}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHOP: &str = r#"
name = "Shop"
websites = ["shop.de", "shop.at"]
marks = ['cdn\.shop\.com']
pause = 2
one_at_a_time = true

[[pages]]
address = '^/thing'
agent_browser = true
add = "all=true"

[[pages]]
address = '^/(\?.*)?$'
script = "list.js"

[[hints]]
found = '//(\w+)\.shop\.(de|at)'
unless = '//www\.'
text = "More at https://$1.shop.$2/"
"#;

    fn plugin(description: &str) -> Result<Plugin, String> {
        Plugin::read(&|name| match name {
            DESCRIPTION => Ok(description.into()),
            "list.js" => Ok("() => 1".into()),
            _ => Err("it is missing".into()),
        })
    }

    fn plugins() -> Plugins {
        Plugins {
            all: vec![plugin(SHOP).unwrap()],
            faults: Vec::new(),
        }
    }

    #[test]
    fn a_website_is_told_by_its_address_or_by_its_html() {
        let plugins = plugins();
        let has_script = |address, html| {
            let fitting = plugins.fitting(address, html);
            fitting.map(|fitting| fitting.kind.source.is_some())
        };
        assert_eq!(has_script("https://www.Shop.de", ""), Some(true));
        assert_eq!(has_script("https://shop.at:443/?a#b", ""), Some(true));
        assert_eq!(has_script("https://shop.at/thing/1", ""), Some(false));
        assert_eq!(has_script("https://shop.at/other", "cdn.shop.com"), None);
        assert_eq!(has_script("https://myshop.de/", ""), None);
        assert_eq!(
            has_script("https://myshop.de/", "//cdn.shop.com/a"),
            Some(true)
        );
    }

    #[test]
    fn a_website_says_how_fast_it_may_be_read() {
        let plugins = plugins();
        let thing = plugins.manners("https://shop.at/thing");
        assert_eq!(thing.shared_by.as_deref(), Some("Shop"));
        assert_eq!(thing.pause, Duration::from_secs(2));
        assert!(thing.in_agent_browser);
        assert!(!plugins.manners("https://shop.at/").in_agent_browser);
        assert_eq!(plugins.manners("https://other.org"), Manners::default());
    }

    #[test]
    fn an_address_gets_what_its_plugin_wants() {
        let plugins = plugins();
        for (address, completed) in [
            ("https://shop.de/thing", "https://shop.de/thing?all=true"),
            (
                "https://shop.de/thing?a#b",
                "https://shop.de/thing?a&all=true#b",
            ),
            (
                "https://shop.de/thing?all=no",
                "https://shop.de/thing?all=no",
            ),
            ("https://shop.de/", "https://shop.de/"),
            ("https://other.org/thing", "https://other.org/thing"),
        ] {
            assert_eq!(plugins.completed(address), completed);
        }
    }

    #[test]
    fn other_pages_lead_to_a_website_with_a_plugin() {
        let plugins = plugins();
        let html = "//www.shop.de //a.shop.de //b.shop.at //a.shop.de //c.shop.de //d.shop.de";
        assert_eq!(
            plugins.hints("https://other.org", html),
            ["a.shop.de", "b.shop.at", "c.shop.de"].map(|shop| format!("More at https://{shop}/"))
        );
        assert!(plugins.hints("https://shop.de", html).is_empty());
    }

    #[test]
    fn a_fault_in_a_plugin_says_where_it_is() {
        for (description, reason) in [
            (
                "name = \"A\"\nwebsite = []",
                "plugin.toml, line 2: unknown field `website`",
            ),
            (
                "name = \"A\"\nmarks = ['(']",
                "plugin.toml, line 2: regex parse error",
            ),
            (
                "name = \"A\"\n[[pages]]\nscript = \"no.js\"",
                "no.js: it is missing",
            ),
            (
                "name = \"A\"\n[[pages]]\nscript = \"../a.js\"",
                "../a.js has to be a file next",
            ),
        ] {
            let fault = plugin(description).unwrap_err();
            assert!(fault.starts_with(reason), "{fault}");
        }
    }

    #[test]
    fn the_users_own_plugin_takes_the_place_of_another() {
        let root = std::env::temp_dir().join(format!("riggy-plugins-{}", std::process::id()));
        let [fetched, own] = ["fetched", "own"].map(|folder| root.join(folder));
        for (folder, description) in [
            (
                fetched.join("shop"),
                "name = \"Shop\"\nwebsites = [\"a.org\"]",
            ),
            (
                fetched.join("other"),
                "name = \"Other\"\nwebsites = [\"b.org\"]",
            ),
            (own.join("shop"), "name = \"Mine\"\nwebsites = [\"c.org\"]"),
        ] {
            std::fs::create_dir_all(&folder).unwrap();
            std::fs::write(folder.join(DESCRIPTION), description).unwrap();
        }
        std::fs::create_dir_all(own.join("broken")).unwrap();
        let plugins = Plugins::present(&[fetched, root.join("missing"), own]);
        let known = ["a", "b", "c"].map(|name| plugins.is_known(&format!("https://{name}.org")));
        assert_eq!(known, [false, true, true]);
        assert!(plugins.faults[0].starts_with("the plugin broken cannot be used: plugin.toml: "));
        std::fs::remove_dir_all(root).unwrap();
    }
}
