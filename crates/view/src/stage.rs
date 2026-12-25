//! The root of the scene: listens to the core and passes its events on.

use std::collections::VecDeque;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use godot::classes::{INode3D, Node3D};
use godot::obj::DynGd;
use godot::prelude::*;
use riggy_domain::agent::AgentState;
use riggy_domain::messages::{Event, Request};
use riggy_domain::ports::CoreLink;
use riggy_domain::settings::View;
use riggy_domain::speech::Loudness;

use crate::avatar::AvatarRig;
use crate::mascot::MascotWindow;
use crate::start;

#[derive(GodotClass)]
#[class(base = Node3D, init)]
struct Stage {
    base: Base<Node3D>,
    link: Option<Box<dyn CoreLink>>,
    #[export]
    avatar: OnEditor<DynGd<Node3D, dyn AvatarRig>>,
    #[export]
    mascot: OnEditor<Gd<MascotWindow>>,
    /// How loud the voice will be; the core knows it a little before it is heard.
    voice: VecDeque<Loudness>,
    mood: Option<AgentState>,
    speaking: bool,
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
        if self.mascot.bind().is_gone() {
            self.leave("Riggy is not shown any more");
            return;
        }
        self.pass_on_voice();
        let lively = self.speaking || self.mood.is_some_and(|mood| mood != AgentState::Done);
        let (change, turning, travel) = {
            let mut mascot = self.mascot.bind_mut();
            mascot.set_lively(lively);
            (mascot.change(), mascot.is_turning(), mascot.travel())
        };
        let on_course = {
            let mut avatar = self.avatar.dyn_bind_mut();
            avatar.hold_still(turning);
            avatar.travel(travel);
            avatar.is_on_course()
        };
        if on_course {
            self.mascot.bind_mut().set_off();
        }
        if let (Some(change), Some(link)) = (change, &mut self.link)
            && let Err(err) = link.send(&Request::Mascot(change))
        {
            self.leave(&err.to_string());
        }
    }
}

impl Stage {
    fn show(&mut self, event: Event) {
        match event {
            Event::Shown(session) => {
                self.mood = session.map(|session| session.state);
                self.avatar.dyn_bind_mut().show_mood(self.mood);
            }
            Event::View(settings) if settings.shown == View::Off => {
                self.mascot.bind_mut().fly_away();
            }
            Event::View(settings) => {
                self.avatar.dyn_bind_mut().dress(&settings.look);
                self.mascot
                    .bind_mut()
                    .show(&settings.mascot, settings.click_through);
            }
            Event::Speaking(spoken) => {
                self.speaking = spoken.is_some();
                let mut avatar = self.avatar.dyn_bind_mut();
                avatar.speak(self.speaking);
                if !self.speaking {
                    self.voice.clear();
                    avatar.hear_voice(0.0);
                }
            }
            Event::Loudness(loudness) => self.voice.push_back(loudness),
            Event::Refused(_) | Event::Answer(_) | Event::Played | Event::Trying => {}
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
