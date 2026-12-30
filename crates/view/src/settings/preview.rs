//! Riggy next to its colours. The user can turn it with the right mouse button, as on the desktop and in the room.

use godot::classes::{
    Camera3D, ISubViewportContainer, InputEvent, InputEventMouseButton, InputEventMouseMotion,
    SubViewportContainer,
};
use godot::global::MouseButton;
use godot::obj::DynGd;
use godot::prelude::*;
use riggy_domain::look::Look;

use crate::avatar::AvatarRig;
use crate::motion::Turn;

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
    camera: OnEditor<Gd<Camera3D>>,
    turn: Turn,
    /// The user turns Riggy just now.
    is_turned: bool,
}

#[godot_api]
impl ISubViewportContainer for Preview {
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

    fn turn_by(&mut self, pixels: Vector2) {
        self.turn = self.turn.by(pixels);
        // The camera looks from the side, and up and down is meant as the user sees it.
        let camera = self.camera.get_basis();
        let turned = camera * self.turn.basis() * camera.inverse();
        self.figure.set_basis(turned);
    }
}
