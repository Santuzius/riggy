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

/// The socket the core listens on: `RIGGY_SOCKET`, or `riggy.sock` in [`runtime`].
pub fn socket() -> PathBuf {
    std::env::var_os("RIGGY_SOCKET")
        .map(PathBuf::from)
        .unwrap_or_else(|| runtime().join("riggy.sock"))
}
