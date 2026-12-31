//! Where Riggy keeps its files, after the [XDG base directories](https://specifications.freedesktop.org/basedir-spec/latest/).

use std::path::PathBuf;

/// `$XDG_RUNTIME_DIR/riggy`, or a folder of this user in the temporary folder where no session sets it.
pub fn runtime() -> PathBuf {
    match std::env::var_os("XDG_RUNTIME_DIR") {
        Some(dir) => PathBuf::from(dir).join("riggy"),
        None => std::env::temp_dir().join(format!(
            "riggy-{}",
            std::env::var("USER").unwrap_or_default()
        )),
    }
}

/// The folder an XDG variable names, or `fallback` in the user's home.
fn xdg(variable: &str, fallback: &str) -> PathBuf {
    std::env::var_os(variable)
        .map(PathBuf::from)
        .filter(|folder| folder.is_absolute())
        .unwrap_or_else(|| std::env::home_dir().unwrap_or_default().join(fallback))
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
