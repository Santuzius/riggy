//! The root of the scene: listens to the core and passes its events on.

use std::collections::VecDeque;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use godot::classes::{INode, INode3D, Node, Node3D, PackedScene};
use godot::obj::DynGd;
use godot::prelude::*;
use riggy_domain::agent::Present;
use riggy_domain::messages::Event;
use riggy_domain::ports::CoreLink;
use riggy_domain::settings::ViewSettings;
use riggy_domain::speech::Loudness;

use crate::avatar::AvatarRig;
use crate::habitat::Habitat;
use crate::start;

#[derive(GodotClass)]
#[class(base = Node3D, init)]
struct Stage {
    base: Base<Node3D>,
    link: Option<Box<dyn CoreLink>>,
    #[export]
    avatar: OnEditor<DynGd<Node3D, dyn AvatarRig>>,
    #[export]
    habitat: OnEditor<DynGd<Node, dyn Habitat>>,
    /// How loud the voice will be; the core knows it a little before it is heard.
    voice: VecDeque<Loudness>,
    speaking: bool,
    present: Option<Present>,
    /// None until the core has told them.
    settings: Option<ViewSettings>,
    /// Riggy sleeps, so it is not shown whatever the settings say.
    asleep: bool,
    /// For test pictures: Riggy does not move by itself.
    #[init(val = start::is_still())]
    still: bool,
}

#[godot_api]
impl INode3D for Stage {
    fn ready(&mut self) {
        match start::core_link() {
            Ok(link) => self.link = Some(link),
            Err(err) => self.leave(&err.to_string()),
        }
    }

    fn process(&mut self, _delta: f64) {
        while let Some(link) = &mut self.link {
            match link.event(Duration::ZERO) {
                Ok(Some(event)) => self.show(event),
                Ok(None) => break,
                Err(err) => self.leave(&err.to_string()),
            }
        }
        if self.habitat.dyn_bind().is_gone() {
            self.leave("Riggy is not shown any more");
            return;
        }
        self.pass_on_voice();
        let mut habitat = self.habitat.dyn_bind_mut();
        let mut avatar = self.avatar.dyn_bind_mut();
        habitat.set_lively(avatar.is_lively());
        avatar.hold_still(self.still || habitat.is_turned());
        avatar.travel(habitat.travel());
        avatar.notice(habitat.noticed());
        avatar.see_light(habitat.brightness());
        if avatar.is_on_course() {
            habitat.set_off();
        }
        habitat.light_up(avatar.glow());
        let requests = habitat.requests();
        drop((habitat, avatar));
        for request in requests {
            if let Some(link) = &mut self.link
                && let Err(err) = link.send(&request)
            {
                self.leave(&err.to_string());
            }
        }
    }
}

impl Stage {
    fn show(&mut self, event: Event) {
        // Changes to another program must not restart this avatar's mood or bubble.
        if let Event::Shown(programs) = &event {
            if self.present.as_ref() == programs.first() {
                return;
            }
            self.present = programs.first().cloned();
        }
        self.habitat.dyn_bind_mut().hear(&event);
        match event {
            Event::Shown(present) => self.avatar.dyn_bind_mut().work_for(present.first()),
            Event::Settings(settings) => {
                let mut settings = settings.view;
                if self.still {
                    settings.look.movement = 0.0;
                }
                self.settings = Some(settings);
                self.settle();
            }
            Event::Asleep(asleep) => {
                self.asleep = asleep;
                self.settle();
            }
            Event::Monitors(contents) => self.habitat.dyn_bind_mut().fill_monitors(&contents),
            Event::Speaking { spoken, .. } => {
                self.speaking = spoken.is_some();
                let mut avatar = self.avatar.dyn_bind_mut();
                avatar.speak(self.speaking);
                if !self.speaking {
                    self.voice.clear();
                    avatar.hear_voice(0.0);
                }
            }
            Event::Loudness { moment, .. } => self.voice.push_back(moment),
            _ => {}
        }
    }

    /// Shows Riggy as the settings want it, or lets it go.
    fn settle(&mut self) {
        let Some(settings) = &self.settings else {
            return;
        };
        let mut habitat = self.habitat.dyn_bind_mut();
        if habitat.suits(settings.shown) && !self.asleep {
            self.avatar.dyn_bind_mut().dress(&settings.look);
            habitat.show(settings);
        } else {
            habitat.leave();
        }
    }

    /// Lets the avatar hear what is played at this moment.
    fn pass_on_voice(&mut self) {
        let now = SystemTime::now().duration_since(UNIX_EPOCH);
        let now = now.map_or(0, |time| time.as_millis() as u64);
        let mut heard = None;
        while self.voice.front().is_some_and(|voice| voice.at <= now) {
            heard = self.voice.pop_front();
        }
        if let Some(voice) = heard {
            self.avatar.dyn_bind_mut().hear_voice(voice.level);
        }
    }

    /// Without the core there is nothing to show.
    fn leave(&mut self, reason: &str) {
        godot_print!("{reason}");
        self.link = None;
        self.base().get_tree().quit();
    }
}

/// The first scene: opens the one with the place where Riggy is wanted, or the settings.
#[derive(GodotClass)]
#[class(base = Node, init)]
struct Opening {
    base: Base<Node>,
    #[export(file = "*.tscn")]
    desktop: GString,
    #[export(file = "*.tscn")]
    room: GString,
    #[export(file = "*.tscn")]
    settings: GString,
}

#[godot_api]
impl INode for Opening {
    fn ready(&mut self) {
        let scene = if start::is_for_settings() {
            &self.settings
        } else if start::room().is_some() {
            &self.room
        } else {
            &self.desktop
        };
        let stage = load::<PackedScene>(scene).instantiate_as::<Node>();
        self.base_mut().add_child(&stage);
    }
}
