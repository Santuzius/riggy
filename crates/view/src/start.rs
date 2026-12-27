//! Where the view's process starts: the only place that chooses adapters.

use riggy_domain::messages::Client;
use riggy_domain::ports::{CoreLink, DesktopLight, LinkClosed, Pointer, WindowManager};
use riggy_infrastructure::core_socket::CoreSocket;
use riggy_infrastructure::files::{folders, rooms};
use riggy_infrastructure::processes::view::SETTINGS_VARIABLE;
use riggy_infrastructure::window_manager::{self, KWinLight, KWinPointer, X11Desktop};

/// The options with which Godot opens no window or the editor.
const WITHOUT_MASCOT: [&str; 4] = ["--headless", "--import", "--editor", "-e"];

pub fn before_window() {
    let without_mascot =
        std::env::args().any(|argument| WITHOUT_MASCOT.contains(&argument.as_str()));
    // The user has asked for a room or the settings and wants to use them.
    if !without_mascot && room().is_none() && !is_for_settings() {
        open_without_focus();
    }
}

/// Must be called before a window opens that the user has not asked for just now.
pub fn open_without_focus() {
    window_manager::open_without_focus();
}

pub fn core_link() -> Result<Box<dyn CoreLink>, LinkClosed> {
    CoreSocket::connected(&folders::socket(), Client::View)
        .map(|link| Box::new(link) as Box<dyn CoreLink>)
}

/// Makes Riggy stand still in its default pose, so that test pictures can be compared.
const STILL_VARIABLE: &str = "RIGGY_STILL";

pub fn is_still() -> bool {
    std::env::var_os(STILL_VARIABLE).is_some()
}

/// Whether this process shows nothing but the settings.
pub fn is_for_settings() -> bool {
    std::env::var_os(SETTINGS_VARIABLE).is_some()
}

pub fn settings_link() -> Result<Box<dyn CoreLink>, LinkClosed> {
    CoreSocket::connected(&folders::socket(), Client::Settings)
        .map(|link| Box::new(link) as Box<dyn CoreLink>)
}

pub fn window_manager() -> Box<dyn WindowManager> {
    Box::new(X11Desktop::new(&folders::runtime()))
}

pub fn desktop_light() -> Box<dyn DesktopLight> {
    Box::new(KWinLight::new())
}

pub fn pointer() -> Box<dyn Pointer> {
    Box::new(KWinPointer::new(&folders::runtime()))
}

/// Where the room of this process comes from.
pub struct Room {
    /// The file Godot has to read before; none for a scene of Riggy's own.
    pub pack: Option<String>,
    pub scene: String,
}

/// The room to show; without one this process shows the mascot.
pub fn room() -> Option<Room> {
    let named = rooms::named_room()?;
    let path = named.to_string_lossy().into_owned();
    if rooms::is_scene(&named) {
        return Some(Room {
            pack: None,
            scene: path,
        });
    }
    // A pack is called like the folder it holds.
    let name = named.file_stem()?.to_string_lossy();
    Some(Room {
        scene: format!("res://rooms/{name}/room.tscn"),
        pack: Some(path),
    })
}
