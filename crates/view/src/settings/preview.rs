//! Riggy next to its colours.

use godot::classes::{ISubViewportContainer, SubViewportContainer};
use godot::obj::DynGd;
use godot::prelude::*;
use riggy_domain::look::Look;

use crate::avatar::AvatarRig;

#[derive(GodotClass)]
#[class(base = SubViewportContainer, init)]
pub struct Preview {
    base: Base<SubViewportContainer>,
    #[export]
    avatar: OnEditor<DynGd<Node3D, dyn AvatarRig>>,
}

#[godot_api]
impl ISubViewportContainer for Preview {}

impl Preview {
    pub fn dress(&mut self, look: &Look) {
        self.avatar.dyn_bind_mut().dress(look);
    }
}
