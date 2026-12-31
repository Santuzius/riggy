//! Where Riggy keeps its files, after the [XDG base directories](https://specifications.freedesktop.org/basedir-spec/latest/).

use std::path::PathBuf;

/// Riggy's folder in the one the session keeps for its running programs, or a folder of this user in the temporary folder where there is none.
pub fn runtime() -> PathBuf {
    let of_session = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from);
    match of_session.or_else(usual_runtime) {
        Some(dir) => dir.join("riggy"),
        None => std::env::temp_dir().join(format!(
            "riggy-{}",
            std::env::var("USER").unwrap_or_default()
        )),
    }
}

/// Where systemd puts `XDG_RUNTIME_DIR`. Codex starts MCP servers without that variable, and they have to find the same core as everyone else.
fn usual_runtime() -> Option<PathBuf> {
    let folder = PathBuf::from(format!("/run/user/{}", rustix::process::getuid().as_raw()));
    folder.is_dir().then_some(folder)
}

/// The folder an XDG variable names, or `fallback` in the user's home.
fn xdg(variable: &str, fallback: &str) -> PathBuf {
    std::env::var_os(variable)
        .map(PathBuf::from)
        .filter(|folder| folder.is_absolute())
        .unwrap_or_else(|| std::env::home_dir().unwrap_or_default().join(fallback))
}

/// The path as a shell reads it, since the user writes it by hand: `~/` is their home.
pub fn in_home(path: &str) -> PathBuf {
    match (path.strip_prefix("~/"), std::env::home_dir()) {
        (Some(rest), Some(home)) => home.join(rest),
        _ => path.into(),
    }
}

/// The desktop's folder for settings, by default `~/.config`; Riggy's own are in `riggy` inside it.
pub fn config() -> PathBuf {
    xdg("XDG_CONFIG_HOME", ".config")
}

/// The desktop's folder for the data of programs, by default `~/.local/share`.
pub fn data() -> PathBuf {
    xdg("XDG_DATA_HOME", ".local/share")
}

/// Riggy's folder for logs, by default `~/.local/state/riggy`.
pub fn state() -> PathBuf {
    xdg("XDG_STATE_HOME", ".local/state").join("riggy")
}

/// Riggy's folder for what it can find out again, by default `~/.cache/riggy`.
pub fn cache() -> PathBuf {
    xdg("XDG_CACHE_HOME", ".cache").join("riggy")
}

/// The socket the core listens on: `RIGGY_SOCKET`, or `riggy.sock` in [`runtime`].
pub fn socket() -> PathBuf {
    std::env::var_os("RIGGY_SOCKET")
        .map(PathBuf::from)
        .unwrap_or_else(|| runtime().join("riggy.sock"))
}
