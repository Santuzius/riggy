//! Riggy next to its colours. The user can turn it with the right mouse button, as on the desktop and in the room.

use godot::classes::{
    ISubViewportContainer, InputEvent, InputEventMouseButton, InputEventMouseMotion,
    SubViewportContainer,
};
use godot::global::MouseButton;
use godot::obj::DynGd;
use godot::prelude::*;
use riggy_domain::light::SideLight;
use riggy_domain::look::Look;
use riggy_domain::screens::Scheme;

use crate::avatar::{AvatarRig, Studio};
use crate::motion::Turn;

/// How it stands at first, whatever way Riggy looks on the desktop: a little from the side, so that more of its paint can be seen.
const AT_FIRST: Turn = Turn {
    side: -28.0,
    tilt: 0.0,
};

#[derive(GodotClass)]
#[class(base = SubViewportContainer, init)]
pub struct Preview {
    base: Base<SubViewportContainer>,
    #[export]
    avatar: OnEditor<DynGd<Node3D, dyn AvatarRig>>,
    /// Turned by the user.
    #[export]
    figure: OnEditor<Gd<Node3D>>,
    #[export]
    studio: OnEditor<Gd<Studio>>,
    #[init(val = AT_FIRST)]
    turn: Turn,
    /// The user turns Riggy just now.
    is_turned: bool,
}

#[godot_api]
impl ISubViewportContainer for Preview {
    fn ready(&mut self) {
        self.figure.set_basis(self.turn.basis());
    }

    fn gui_input(&mut self, event: Gd<InputEvent>) {
        let event = match event.try_cast::<InputEventMouseMotion>() {
            Ok(motion) if self.is_turned => return self.turn_by(motion.get_relative()),
            Ok(_) => return,
            Err(event) => event,
        };
        if let Ok(button) = event.try_cast::<InputEventMouseButton>()
            && button.get_button_index() == MouseButton::RIGHT
        {
            self.is_turned = button.is_pressed();
            self.avatar.dyn_bind_mut().hold_still(self.is_turned);
        }
    }
}

impl Preview {
    pub fn dress(&mut self, look: &Look) {
        self.avatar.dyn_bind_mut().dress(look);
    }

    /// Goes on fading to the light that Riggy has on the desktop in such surroundings.
    pub fn take_light(&mut self, scheme: Scheme, seen: Option<SideLight>, delta: f32) {
        let mut studio = self.studio.bind_mut();
        studio.go_on(scheme, seen, delta);
        self.avatar.dyn_bind_mut().see_light(studio.brightness());
    }

    fn turn_by(&mut self, pixels: Vector2) {
        self.turn = self.turn.by(pixels);
        self.figure.set_basis(self.turn.basis());
    }
}
