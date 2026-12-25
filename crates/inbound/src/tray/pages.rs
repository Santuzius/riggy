//! How a web page is called in the tray menu.

use riggy_services::Entry;

/// How many characters are shown after the site.
const REST: usize = 50;

/// The site first: the title is whatever the page says, so it must not pass for another site.
pub fn label(entry: &Entry, with_agent: bool) -> String {
    let title: String = entry
        .page
        .title
        .split(|c: char| c.is_whitespace() || !is_harmless(c))
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    let (site, path) = site_and_path(&entry.page.url);
    let rest = if title.is_empty() {
        path.trim_end_matches('/').to_owned()
    } else {
        format!(": {title}")
    };
    let mut label = site.to_owned();
    label.extend(rest.chars().take(REST));
    if rest.chars().count() > REST {
        label.push('…');
    }
    if with_agent {
        label += &format!(" ({})", entry.agent);
    }
    label
}

/// Whether the character leaves the order of the others alone. Some turn the direction of the text, which could make a title look like another site.
fn is_harmless(c: char) -> bool {
    !(c.is_control()
        || matches!(c, '\u{200e}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'))
}

/// The name of the computer in the address, without a user name before it, and what follows up to the parameters.
fn site_and_path(url: &str) -> (&str, &str) {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    let rest = rest.split(['?', '#']).next().unwrap_or(rest);
    let (host, path) = rest.split_at(rest.find(['/', '\\']).unwrap_or(rest.len()));
    let host = host.rsplit_once('@').map_or(host, |(_, host)| host);
    (host.strip_prefix("www.").unwrap_or(host), path)
}

#[cfg(test)]
mod tests {
    use riggy_domain::agent::{ReadPage, ReadingPlace};

    use super::*;

    #[test]
    fn the_site_comes_first_and_long_titles_are_cut() {
        let entry = |url: &str, title: &str| Entry {
            page: ReadPage {
                url: url.into(),
                title: title.into(),
                place: ReadingPlace::AgentBrowser,
            },
            agent: "Codex".into(),
        };
        let shop = entry("https://www.example.org/a?b=c", " My\n orders\u{202e} ");
        assert_eq!(label(&shop, false), "example.org: My orders");
        assert_eq!(label(&shop, true), "example.org: My orders (Codex)");
        let trick = entry("https://bank.example@evil.example:81#x", "");
        assert_eq!(label(&trick, false), "evil.example:81");
        let nameless = entry("https://example.org/a/b/?token=1", "");
        assert_eq!(label(&nameless, false), "example.org/a/b");
        let long = label(&entry("http://a.b", &"ü".repeat(51)), false);
        assert_eq!(long, format!("a.b: {}…", "ü".repeat(48)));
    }
}
