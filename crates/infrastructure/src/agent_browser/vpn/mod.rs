//! The named websites of a running agent browser, and their shared loopback SOCKS port.

use std::collections::BTreeSet;
use std::io;
use std::net::{Ipv4Addr, TcpListener};
use std::path::Path;
use std::sync::{Arc, Mutex};

use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use riggy_domain::vpn::{
    CHOOSE_SIGNED_IN_VPN, REOPEN_AGENT_BROWSER, VpnSettings, VpnUse, matching_site, site_host,
};
use serde::{Deserialize, Serialize};

use super::port::Port;
use crate::files::{private_folder, replace_private};
use crate::vpn::{SiteGate, Vpns, free_listener};

const FILE: &str = "vpn/browser";

#[derive(Default)]
pub(super) struct Routing {
    live: Arc<Mutex<VpnSettings>>,
    vpns: Option<Arc<Vpns>>,
    gate: Mutex<Option<SiteGate>>,
}

#[derive(Serialize, Deserialize)]
pub(super) struct Launch {
    pub(super) browser: String,
    port: u16,
    sites: BTreeSet<String>,
}

impl Launch {
    fn read(cache: &Path) -> Option<Self> {
        let text = std::fs::read(cache.join(FILE)).ok()?;
        serde_json::from_slice(&text).ok()
    }

    pub(super) fn write(&self, cache: &Path) -> io::Result<()> {
        private_folder(&cache.join("vpn"))?;
        replace_private(&cache.join(FILE), &serde_json::to_string(self)?)
    }

    pub(super) fn arguments(&self) -> [String; 3] {
        let sites = serde_json::to_string(&self.sites).expect("host names are strings");
        let port = self.port;
        let script = format!(
            r#"function FindProxyForURL(url, host) {{
    host = host.toLowerCase().replace(/\.+$/, "");
    var sites = {sites};
    for (var i = 0; i < sites.length; i++) {{
        var site = sites[i];
        if (host === site || host.slice(-(site.length + 1)) === "." + site)
            return "SOCKS5 127.0.0.1:{port}";
    }}
    return "DIRECT";
}}"#
        );
        let script = BASE64_STANDARD.encode(script);
        let rules: Vec<_> = self
            .sites
            .iter()
            .flat_map(|site| {
                [
                    format!("MAP {site} ~NOTFOUND"),
                    format!("MAP *.{site} ~NOTFOUND"),
                    format!("MAP {site}. ~NOTFOUND"),
                    format!("MAP *.{site}. ~NOTFOUND"),
                ]
            })
            .collect();
        [
            format!("--proxy-pac-url=data:application/x-ns-proxy-autoconfig;base64,{script}"),
            format!("--host-resolver-rules={}", rules.join(",")),
            "--force-webrtc-ip-handling-policy=disable_non_proxied_udp".into(),
        ]
    }
}

impl Routing {
    pub(super) fn with_vpns(vpns: Arc<Vpns>) -> Self {
        Self {
            vpns: Some(vpns),
            ..Self::default()
        }
    }

    pub(super) fn keep(
        &self,
        settings: &VpnSettings,
        cache: &Path,
        port: impl FnOnce() -> Option<Port>,
    ) {
        self.live.lock().unwrap().clone_from(settings);
        if self.vpns.is_none() {
            return;
        }
        if let Some(launch) = Launch::read(cache)
            && !self
                .gate
                .lock()
                .unwrap()
                .as_ref()
                .is_some_and(|gate| gate.port == launch.port)
            && port().and_then(Port::address).as_deref() == Some(&launch.browser)
        {
            let _ = self.restored(&launch);
        }
    }

    /// The new browser gets its own port. When the core is absent the reservation lasts until the launch is recorded.
    pub(super) fn prepare(&self) -> io::Result<Option<(Launch, Option<TcpListener>)>> {
        let mut gate = self.gate.lock().unwrap();
        *gate = None;
        let sites: BTreeSet<_> = self
            .live
            .lock()
            .unwrap()
            .signed_in_sites()
            .into_keys()
            .collect();
        if sites.is_empty() {
            return Ok(None);
        }
        let listener = free_listener().map_err(io::Error::other)?;
        let launch = Launch {
            browser: String::new(),
            port: listener.local_addr()?.port(),
            sites,
        };
        let reservation = match &self.vpns {
            Some(vpns) => {
                *gate = Some(self.listening(listener, &launch, vpns)?);
                None
            }
            None => Some(listener),
        };
        Ok(Some((launch, reservation)))
    }

    /// Checks the route of an explicit navigation in this running browser.
    pub(super) fn check(&self, cache: &Path, browser: &str, address: &str) -> Result<(), String> {
        self.checked(cache, browser, address, None)
    }

    pub(super) fn check_read(
        &self,
        cache: &Path,
        browser: &str,
        address: &str,
        requested: bool,
    ) -> Result<(), String> {
        self.checked(cache, browser, address, Some(requested))
    }

    fn checked(
        &self,
        cache: &Path,
        browser: &str,
        address: &str,
        read: Option<bool>,
    ) -> Result<(), String> {
        let live = self.live.lock().unwrap();
        if live.usage == VpnUse::Always
            && let Some(requested) = read
        {
            if !requested {
                return Err("The user set VPN use to Always. The agent browser is only available for explicit reads of websites they assigned to a VPN".into());
            }
            if live.signed_in_file(address).is_none() {
                return Err(CHOOSE_SIGNED_IN_VPN.into());
            }
        }
        let Some(host) = site_host(address) else {
            return Ok(());
        };
        let launch = Launch::read(cache).filter(|launch| launch.browser == browser);
        let sites = live.signed_in_sites();
        let now = matching_site(&host, sites.keys().map(String::as_str));
        let before = launch
            .as_ref()
            .and_then(|launch| matching_site(&host, launch.sites.iter().map(String::as_str)));
        if now != before {
            return Err(REOPEN_AGENT_BROWSER.into());
        }
        let Some(name) = now else {
            return Ok(());
        };
        if !live.files().contains(&sites[name]) {
            return Err(CHOOSE_SIGNED_IN_VPN.into());
        }
        drop(live);
        if let Some(launch) = launch {
            self.restored(&launch)?;
        }
        Ok(())
    }

    fn restored(&self, launch: &Launch) -> Result<(), String> {
        let Some(vpns) = &self.vpns else {
            return Err("Start Riggy to open this website through its VPN".into());
        };
        let mut gate = self.gate.lock().unwrap();
        if gate.as_ref().is_some_and(|gate| gate.port == launch.port) {
            return Ok(());
        }
        let fault = |err: io::Error| {
            format!(
                "The agent browser's VPN port is unavailable: {err}. Ask the user to close the agent browser once"
            )
        };
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, launch.port)).map_err(fault)?;
        *gate = Some(self.listening(listener, launch, vpns).map_err(fault)?);
        Ok(())
    }

    fn listening(
        &self,
        listener: TcpListener,
        launch: &Launch,
        vpns: &Arc<Vpns>,
    ) -> io::Result<SiteGate> {
        let live = self.live.clone();
        let vpns = vpns.clone();
        let launched = launch.sites.clone();
        SiteGate::new(listener, move |host| {
            let file = chosen_file(&live.lock().unwrap(), &launched, host)?;
            vpns.used(&file).ok()
        })
    }
}

/// A changed list cannot send a connection through a different entry in the running browser.
fn chosen_file(settings: &VpnSettings, launched: &BTreeSet<String>, host: &str) -> Option<String> {
    if !host
        .bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || b"-._".contains(&byte))
    {
        return None;
    }
    let host = site_host(host)?;
    let before = matching_site(&host, launched.iter().map(String::as_str))?;
    let sites = settings.signed_in_sites();
    let now = matching_site(&host, sites.keys().map(String::as_str))?;
    let file = sites[now];
    (before == now && settings.files().contains(&file)).then(|| file.to_owned())
}

#[cfg(test)]
mod tests;
