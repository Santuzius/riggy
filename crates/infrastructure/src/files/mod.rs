//! What Riggy keeps in files, and where.

use std::io;
use std::path::Path;

pub mod agents;
pub mod folders;
pub mod rooms;
pub mod settings;

/// Writes the file in one step, so that a crash or a full disk leaves the old one. Who may read it stays as it is.
pub(crate) fn replace(file: &Path, text: &str) -> io::Result<()> {
    if let Some(folder) = file.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let new = file.with_added_extension("new");
    std::fs::write(&new, text)?;
    if let Ok(present) = std::fs::metadata(file) {
        std::fs::set_permissions(&new, present.permissions())?;
    }
    std::fs::rename(new, file)
}
