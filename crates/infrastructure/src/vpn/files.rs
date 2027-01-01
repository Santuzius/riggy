//! What Riggy has to know from a WireGuard file.

use std::io;
use std::net::{IpAddr, Ipv4Addr};
use std::path::Path;
use std::time::SystemTime;

pub(super) fn changed(file: &Path) -> Option<SystemTime> {
    file.metadata().and_then(|data| data.modified()).ok()
}

/// The computer that the file names for looking up names, which is behind the VPN. Without one a public one will do.
pub(super) fn name_server(file: &Path) -> IpAddr {
    let text = std::fs::read_to_string(file).unwrap_or_default();
    let named = text.lines().find_map(|line| {
        let (name, value) = line.split_once('=')?;
        let is_it = name.trim().eq_ignore_ascii_case("dns");
        is_it
            .then(|| value.split(',').find_map(|part| part.trim().parse().ok()))
            .flatten()
    });
    named.unwrap_or(IpAddr::V4(Ipv4Addr::new(9, 9, 9, 9)))
}

/// What is wrong with this WireGuard file, as far as one look shows it. The reason names nothing that stands in it.
pub(super) fn fault(file: &Path) -> Option<String> {
    let text = match std::fs::read_to_string(file) {
        Ok(text) => text.to_lowercase(),
        Err(err) if err.kind() == io::ErrorKind::NotFound => {
            return Some("the file does not exist".into());
        }
        Err(err) => return Some(format!("the file cannot be read: {err}")),
    };
    let needed = ["[interface]", "privatekey", "[peer]", "endpoint"];
    let is_whole = needed.iter().all(|part| text.contains(part));
    (!is_whole).then(|| "this is no WireGuard file".into())
}
