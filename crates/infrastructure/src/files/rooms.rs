//! The pack with the room. It is not part of the source code, so a build may come without it.

use std::path::{Path, PathBuf};

/// Tells the view which room to show; on the command line it names a room for the core.
pub const VARIABLE: &str = "RIGGY_ROOM";

/// The room Riggy has, if there is one: that of [`VARIABLE`], or the one that lies next to `riggy`.
pub fn own_room() -> Option<PathBuf> {
    let beside = || {
        let program = std::env::current_exe().ok()?;
        Some(program.with_file_name("rooms").join("control_deck.pck"))
    };
    named_room()
        .or_else(beside)
        .filter(|room| is_scene(room) || room.exists())
}

/// The room this process was told to show.
pub fn named_room() -> Option<PathBuf> {
    std::env::var_os(VARIABLE)
        .filter(|room| !room.is_empty())
        .map(PathBuf::from)
}

/// A scene inside Riggy's own files instead of a pack, for tests.
pub fn is_scene(room: &Path) -> bool {
    room.starts_with("res:")
}
