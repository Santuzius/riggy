//! Where an avatar lives: on the desktop or in a room.

use godot::classes::display_server::HandleType;
use godot::classes::{DisplayServer, Engine};
use godot::obj::Singleton;
use riggy_domain::agent::Present;
use riggy_domain::messages::{Event, Request};
use riggy_domain::monitors::Content;
use riggy_domain::settings::{View, ViewSettings};

use crate::avatar::{Glow, Noticed, Travel};

/// How often the program looks around, in times per second, while the screen is locked and nothing is drawn.
pub const LOCKED_RATE: i32 = 2;

pub trait Habitat {
    /// Whether this is where the core wants Riggy to be seen.
    fn suits(&self, view: View) -> bool;
    /// Shows Riggy as the user has chosen, also if it was just leaving.
    fn show(&mut self, settings: &ViewSettings);
    /// Riggy is not wanted here any more.
    fn leave(&mut self);
    /// Nothing is left to see.
    fn is_gone(&self) -> bool;
    /// Whether something happens that needs smooth pictures.
    fn frame_rate(&self, lively: bool) -> i32;
    /// The user turns Riggy, whatever it does by itself.
    fn is_turned(&self) -> bool;
    /// How Riggy moves at this moment.
    fn travel(&self) -> Travel;
    /// Where something is that catches its eye if it has nothing else to do.
    fn noticed(&self) -> Option<Noticed> {
        None
    }
    /// How much light is around Riggy; 1 is that of a white screen.
    fn brightness(&self) -> f32;
    /// Riggy looks to where it flies, so it can go there now.
    fn set_off(&mut self);
    /// What the user has changed here, for the core.
    fn requests(&mut self) -> Vec<Request>;
    /// Everything the core reports, for what is no concern of the avatar.
    fn hear(&mut self, _event: &Event) {}
    /// What this avatar's agent last said.
    fn present(&mut self, _present: Option<&Present>) {}
    /// What the monitors show, the large one first.
    fn fill_monitors(&mut self, _contents: &[Content]) {}
    /// Riggy gives off this light.
    fn light_up(&mut self, _glow: Glow) {}
}

/// The X11 number of the first window of this process. None without an X server.
pub fn window_number() -> Option<u32> {
    window_number_for(0)
}

pub fn window_number_for(id: i32) -> Option<u32> {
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
