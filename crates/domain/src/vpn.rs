//! The user's VPNs, through which Riggy can reach websites that block this computer.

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
            VpnUse::Always if !files.is_empty() => vpns.collect(),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_ways_follow_the_choice_of_the_user() {
        let mut vpn = VpnSettings::default();
        assert_eq!(vpn.ways(true), [Way::Direct]);
        vpn.usage = VpnUse::Always;
        assert_eq!(vpn.ways(false), [Way::Direct]);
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
