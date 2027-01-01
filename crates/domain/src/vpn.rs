//! The user's VPNs, through which Riggy can reach websites that block this computer.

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
}
