//! What Riggy keeps in files, and where.

use std::fs::{DirBuilder, OpenOptions, Permissions};
use std::io::{self, Write};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::Path;

pub mod agents;
pub mod folders;
pub mod messages;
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

/// Only this user can enter a folder that holds a password.
pub(crate) fn private_folder(folder: &Path) -> io::Result<()> {
    DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(folder)?;
    let data = std::fs::symlink_metadata(folder)?;
    if !data.is_dir() || data.uid() != std::fs::metadata("/proc/self")?.uid() {
        return Err(io::Error::other(
            "the private folder does not belong to this user",
        ));
    }
    if data.mode() & 0o777 != 0o700 {
        std::fs::set_permissions(folder, Permissions::from_mode(0o700))?;
    }
    Ok(())
}

/// Writes a password file in one step, with private permissions before any text is written.
pub(crate) fn replace_private(file: &Path, text: &str) -> io::Result<()> {
    let new = file.with_added_extension("new");
    match std::fs::remove_file(&new) {
        Ok(()) => {}
        Err(err) if err.kind() == io::ErrorKind::NotFound => {}
        Err(err) => return Err(err),
    }
    let mut opened = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&new)?;
    opened.write_all(text.as_bytes())?;
    std::fs::rename(new, file)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_password_file_is_private_even_before_it_replaces_the_old_file() {
        let folder = std::env::temp_dir().join(format!("riggy-private-{}", std::process::id()));
        private_folder(&folder).unwrap();
        let mode = |path: &Path| path.metadata().unwrap().mode() & 0o777;
        assert_eq!(mode(&folder), 0o700);

        let file = folder.join("settings");
        std::fs::create_dir(&file).unwrap();
        assert!(replace_private(&file, "password").is_err());
        assert_eq!(mode(&file.with_added_extension("new")), 0o600);
        std::fs::remove_dir(&file).unwrap();
        std::fs::write(&file, "previous").unwrap();
        std::fs::set_permissions(&file, Permissions::from_mode(0o644)).unwrap();
        replace_private(&file, "password").unwrap();
        assert_eq!(mode(&file), 0o600);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "password");

        std::fs::set_permissions(&folder, Permissions::from_mode(0o755)).unwrap();
        private_folder(&folder).unwrap();
        assert_eq!(mode(&folder), 0o700);
        std::fs::remove_dir_all(folder).unwrap();
    }
}
