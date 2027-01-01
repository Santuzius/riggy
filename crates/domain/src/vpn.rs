//! The user's VPNs, through which Riggy can reach websites that block this computer.

use std::collections::BTreeMap;
use std::net::IpAddr;

use serde::{Deserialize, Serialize};

/// What goes through the VPNs. It concerns only Riggy's own tools, never the system or other programs.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct VpnSettings {
    /// The WireGuard files of a provider, each for one of its servers. When one does not help, the next is tried.
    pub files: Vec<String>,
    /// When they are used.
    #[serde(rename = "use")]
    pub usage: VpnUse,
    /// Which VPN each website uses in the browser with the user's sign-ins.
    pub signed_in: BTreeMap<String, String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum VpnUse {
    /// Once the user has agreed to it for a task.
    #[default]
    Ask,
    /// By itself, where this computer is blocked.
    WhenBlocked,
    /// For everything. Nothing goes out without a VPN then, even if none of them works.
    Always,
}

/// What to tell agents when the user's VPN choice leaves no way out.
pub const NO_FILES_IN_ALWAYS: &str = "The user set VPN use to Always but named no WireGuard file. They can change this on the VPN page in Riggy's settings.";

/// How something on the internet is reached.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way<'a> {
    Direct,
    /// Through the VPN of this WireGuard file.
    Vpn(&'a str),
}

impl VpnSettings {
    /// The files that the user has named.
    pub fn files(&self) -> Vec<&str> {
        let files = self.files.iter().map(|file| file.trim());
        files.filter(|file| !file.is_empty()).collect()
    }

    /// The public host names as Chromium understands them, with the files the user chose.
    pub fn signed_in_sites(&self) -> BTreeMap<String, &str> {
        self.signed_in
            .iter()
            .filter_map(|(address, file)| Some((signed_in_host(address)?, file.trim())))
            .collect()
    }

    /// The chosen file, if it is still named. A named site with no file must stay unreachable.
    pub fn signed_in_file(&self, address: &str) -> Option<Option<&str>> {
        let host = site_host(address)?;
        let sites = self.signed_in_sites();
        let name = matching_site(&host, sites.keys().map(String::as_str))?;
        let file = sites[name];
        Some(self.files().contains(&file).then_some(file))
    }

    /// The ways to try, one after the other, for as long as something blocks. `is_agreed`: the user has said yes for this task.
    pub fn ways(&self, is_agreed: bool) -> Vec<Way<'_>> {
        let files = self.files();
        let vpns = files.iter().map(|file| Way::Vpn(file));
        match self.usage {
            VpnUse::Always => vpns.collect(),
            VpnUse::Ask if !is_agreed => vec![Way::Direct],
            _ => std::iter::once(Way::Direct).chain(vpns).collect(),
        }
    }
}

/// A host name the user can add to the agent browser's VPN list.
pub fn signed_in_host(address: &str) -> Option<String> {
    let host = site_host(address)?;
    let valid = host.len() <= 253
        && host.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
        });
    valid.then_some(host)
}

/// The public host in a web address or a bare host name. IP literals are left out.
pub fn site_host(address: &str) -> Option<String> {
    let address = address.trim();
    let url = if address.contains("://") {
        url::Url::parse(address)
    } else {
        url::Url::parse(&format!("https://{address}"))
    }
    .ok()?;
    if !matches!(url.scheme(), "http" | "https" | "ws" | "wss") {
        return None;
    }
    let url::Host::Domain(host) = url.host()? else {
        return None;
    };
    let host = host.trim_end_matches('.');
    (!host.is_empty() && !is_near(host)).then(|| host.to_owned())
}

/// The name that applies to this host, with a more specific name taking priority.
pub fn matching_site<'a>(host: &str, sites: impl Iterator<Item = &'a str>) -> Option<&'a str> {
    sites
        .filter(|&site| {
            host == site
                || host
                    .strip_suffix(site)
                    .is_some_and(|prefix| prefix.ends_with('.'))
        })
        .max_by_key(|site| site.len())
}

pub const REOPEN_AGENT_BROWSER: &str =
    "The VPN website list changed. Ask the user to close the agent browser once, then try again";
pub const CHOOSE_SIGNED_IN_VPN: &str =
    "Ask the user to choose a VPN for this website on the VPN page in Riggy's settings";

/// What to call the VPN of this file. The user knows it by that, and the rest of the path concerns nobody.
pub fn vpn_name(file: &str) -> &str {
    let name = file.trim().rsplit('/').next().unwrap_or_default();
    name.strip_suffix(".conf").unwrap_or(name)
}

/// Whether this is the name or the number of a computer in the user's own network, or of this one. No VPN leads there.
pub fn is_near(host: &str) -> bool {
    let host = host.trim_matches(['[', ']']).trim_end_matches('.');
    if host.is_empty() {
        return false;
    }
    match host.parse::<IpAddr>() {
        Ok(IpAddr::V4(number)) => {
            number.is_loopback() || number.is_private() || number.is_link_local()
        }
        Ok(IpAddr::V6(number)) => {
            number.is_loopback() || number.is_unique_local() || number.is_unicast_link_local()
        }
        Err(_) => {
            let last = host.rsplit_once('.').map(|(_, last)| last);
            last.is_none_or(|last| {
                ["localhost", "local", "lan", "internal", "home"]
                    .iter()
                    .any(|name| last.eq_ignore_ascii_case(name))
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn computers_nearby_are_told_from_websites() {
        let near = [
            "localhost",
            "127.0.0.1",
            "192.168.178.1",
            "[::1]",
            "fd00::1",
            "nas",
            "printer.local",
        ];
        for host in near {
            assert!(is_near(host), "{host}");
        }
        for host in [
            "",
            "example.org",
            "9.9.9.9",
            "2620:fe::fe",
            "local.example.org",
        ] {
            assert!(!is_near(host), "{host}");
        }
    }

    #[test]
    fn the_ways_follow_the_choice_of_the_user() {
        let mut vpn = VpnSettings::default();
        assert_eq!(vpn.ways(true), [Way::Direct]);
        vpn.usage = VpnUse::Always;
        assert!(vpn.ways(false).is_empty());
        vpn.files = vec!["a.conf".into(), " ".into(), "b.conf".into()];
        let (a, b) = (Way::Vpn("a.conf"), Way::Vpn("b.conf"));
        assert_eq!(vpn.ways(false), [a, b]);
        vpn.usage = VpnUse::WhenBlocked;
        assert_eq!(vpn.ways(false), [Way::Direct, a, b]);
        vpn.usage = VpnUse::Ask;
        assert_eq!(vpn.ways(false), [Way::Direct]);
        assert_eq!(vpn.ways(true), [Way::Direct, a, b]);
    }

    #[test]
    fn a_vpn_is_called_like_its_file() {
        assert_eq!(vpn_name("~/vpn/proton-us.conf"), "proton-us");
        assert_eq!(vpn_name("proton"), "proton");
    }

    #[test]
    fn signed_in_sites_choose_the_most_specific_available_file() {
        let vpn = VpnSettings {
            files: vec!["a.conf".into(), " b.conf ".into()],
            signed_in: [
                ("https://EXAMPLE.org/path", "a.conf"),
                ("child.example.org", "b.conf"),
                ("broken.child.example.org", "gone.conf"),
                ("https://printer.local", "a.conf"),
                ("9.9.9.9", "a.conf"),
                ("*.example.net", "a.conf"),
            ]
            .map(|(site, file)| (site.into(), file.into()))
            .into(),
            ..VpnSettings::default()
        };
        assert_eq!(vpn.signed_in_sites().len(), 3);
        assert_eq!(
            vpn.signed_in_file("https://example.org/a"),
            Some(Some("a.conf"))
        );
        assert_eq!(
            vpn.signed_in_file("https://a.child.EXAMPLE.org./"),
            Some(Some("b.conf"))
        );
        assert_eq!(vpn.signed_in_file("broken.child.example.org"), Some(None));
        assert_eq!(vpn.signed_in_file("otherexample.org"), None);
        assert_eq!(
            signed_in_host("bücher.example"),
            Some("xn--bcher-kva.example".into())
        );
        assert_eq!(signed_in_host("https://localhost./"), None);
    }
}
