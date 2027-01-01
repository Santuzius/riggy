//! The window handles and drawing rate shared by the mascot and settings windows.

use godot::classes::display_server::HandleType;
use godot::classes::{DisplayServer, Engine};
use godot::obj::Singleton;

/// The X11 number of this window. None without an X server.
pub fn window_number(id: i32) -> Option<u32> {
    let number = DisplayServer::singleton()
        .window_get_native_handle_ex(HandleType::WINDOW_HANDLE)
        .window_id(id)
        .done();
    u32::try_from(number).ok().filter(|&number| number > 0)
}

/// Draws this many pictures per second from now on.
pub fn draw_at(rate: i32) {
    let mut engine = Engine::singleton();
    if engine.get_max_fps() != rate {
        engine.set_max_fps(rate);
    }
}
