//! An avatar's agent state and the timing of its speech.

use std::collections::VecDeque;

use godot::classes::Node3D;
use godot::obj::DynGd;
use godot::prelude::Color;
use riggy_domain::agent::Present;
use riggy_domain::look::Look;
use riggy_domain::messages::Event;
use riggy_domain::speech::Loudness;

use super::{AvatarRig, Noticed, Travel};

pub struct Performance {
    avatar: DynGd<Node3D, dyn AvatarRig>,
    /// How loud the voice will be; the core knows it a little before it is heard.
    voice: VecDeque<Loudness>,
    present: Option<Present>,
}

impl Performance {
    pub fn new(avatar: DynGd<Node3D, dyn AvatarRig>) -> Self {
        Self {
            avatar,
            voice: VecDeque::new(),
            present: None,
        }
    }

    /// Changes to another program must not restart this avatar's mood or bubble.
    pub fn present(&mut self, present: Option<&Present>) -> bool {
        if self.present.as_ref() == present {
            return false;
        }
        self.present = present.cloned();
        self.avatar.dyn_bind_mut().work_for(present);
        true
    }

    pub fn hear(&mut self, event: &Event) {
        match event {
            Event::Speaking { spoken, .. } => self.speak(spoken.is_some()),
            Event::Loudness { moment, .. } => self.voice.push_back(*moment),
            _ => {}
        }
    }

    pub fn speak(&mut self, speaking: bool) {
        let mut avatar = self.avatar.dyn_bind_mut();
        avatar.speak(speaking);
        if !speaking {
            self.voice.clear();
            avatar.hear_voice(0.0);
        }
    }

    pub fn dress(&mut self, mut look: Look, still: bool) {
        if still {
            look.common.movement = 0.0;
        }
        self.avatar.dyn_bind_mut().dress(&look);
    }

    pub fn is_lively(&self) -> bool {
        self.avatar.dyn_bind().is_lively()
    }

    pub fn is_on_course(&self) -> bool {
        self.avatar.dyn_bind().is_on_course()
    }

    pub fn advance(
        &mut self,
        now: u64,
        still: bool,
        travel: Travel,
        noticed: Option<Noticed>,
        brightness: f32,
    ) -> Color {
        let mut avatar = self.avatar.dyn_bind_mut();
        let mut heard = None;
        while self.voice.front().is_some_and(|voice| voice.at <= now) {
            heard = self.voice.pop_front();
        }
        if let Some(voice) = heard {
            avatar.hear_voice(voice.level);
        }
        avatar.hold_still(still);
        avatar.travel(travel);
        avatar.notice(noticed);
        avatar.see_light(brightness);
        avatar.hologram_colour()
    }
}
