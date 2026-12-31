//! The root of the scene: listens to the core and passes its events on.

use std::collections::VecDeque;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use godot::classes::viewport::Msaa;
use godot::classes::window::Flags;
use godot::classes::{INode, INode3D, Node, Node3D, PackedScene, Window};
use godot::obj::DynGd;
use godot::prelude::*;
use riggy_domain::agent::Present;
use riggy_domain::agent_programs::AgentProgram;
use riggy_domain::messages::{Event, Offer, Request};
use riggy_domain::ports::CoreLink;
use riggy_domain::settings::{Settings, View};
use riggy_domain::speech::Loudness;

use crate::avatar::AvatarRig;
use crate::habitat::{Habitat, draw_at};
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
    habitat: OnEditor<DynGd<Node, dyn Habitat>>,
    /// The room leaves this empty and still shows the most recent agent.
    #[export]
    desktop_mascot: Option<Gd<PackedScene>>,
    #[init(val = OnReady::manual())]
    first: OnReady<Performer>,
    second: Option<DesktopPerformer>,
    codex: Option<Present>,
    settings: Option<Box<Settings>>,
    offer: Option<Box<Offer>>,
    asleep: bool,
    speaker: Option<Speaker>,
    #[init(val = start::is_still())]
    still: bool,
}

#[godot_api]
impl INode3D for Stage {
    fn ready(&mut self) {
        self.first
            .init(Performer::new(self.avatar.clone(), self.habitat.clone()));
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
        let now = SystemTime::now().duration_since(UNIX_EPOCH);
        let now = now.map_or(0, |time| time.as_millis() as u64);
        let (mut rate, mut requests) = self.first.advance(now, self.still);
        let first_gone = self.first.is_gone();
        if let Some(second) = &mut self.second {
            let (second_rate, changes) = second.actor.advance(now, self.still);
            rate = rate.max(second_rate);
            requests.extend(changes);
            if second.actor.is_gone() {
                second.window.queue_free();
                self.second = None;
            }
        }
        draw_at(rate);
        for request in requests {
            if let Some(link) = &mut self.link
                && let Err(err) = link.send(&request)
            {
                self.leave(&err.to_string());
            }
        }
        if first_gone && self.second.is_none() {
            self.leave("Riggy is not shown any more");
        }
    }
}

impl Stage {
    fn show(&mut self, event: Event) {
        match event {
            Event::Shown(programs) => {
                let desktop = self.desktop_mascot.is_some();
                let has_second = |present: &&Present| {
                    desktop && !present.preview && is_codex(&present.session.name)
                };
                let first = programs.iter().find(|present| !has_second(present));
                let codex = programs.iter().find(has_second);
                let changed = self.codex.is_some() != codex.is_some();
                self.codex = codex.cloned();
                self.first.present(first);
                if changed {
                    if codex.is_none() && self.speaker == Some(Speaker::Second) {
                        self.speaker = None;
                    }
                    self.settle_second();
                }
                if let Some(second) = &mut self.second {
                    second.actor.present(codex);
                }
            }
            Event::Settings(settings) => {
                let event = Event::Settings(settings.clone());
                self.first.hear(&event);
                if let Some(second) = &mut self.second {
                    second.actor.hear(&event);
                }
                self.settings = Some(settings);
                self.settle();
            }
            Event::Offer(offer) => {
                let event = Event::Offer(offer.clone());
                self.first.hear(&event);
                if let Some(second) = &mut self.second {
                    second.actor.hear(&event);
                }
                self.offer = Some(offer);
            }
            Event::Asleep(asleep) => {
                self.first.hear(&event);
                self.asleep = asleep;
                self.settle();
            }
            Event::Speaking {
                ref program,
                ref spoken,
                ..
            } => {
                if spoken.is_some() {
                    let codex = self.codex.is_some()
                        && self.second.is_some()
                        && program.as_deref().is_some_and(is_codex);
                    self.speaker = Some(if codex {
                        Speaker::Second
                    } else {
                        Speaker::First
                    });
                }
                self.pass_sound(&event);
                if spoken.is_none() {
                    self.speaker = None;
                }
            }
            Event::Loudness { .. } => self.pass_sound(&event),
            _ => self.first.hear(&event),
        }
    }

    fn pass_sound(&mut self, event: &Event) {
        match self.speaker {
            Some(Speaker::First) => self.first.hear(event),
            Some(Speaker::Second) => {
                if let Some(second) = &mut self.second {
                    second.actor.hear(event);
                }
            }
            None => {}
        }
    }

    fn settle(&mut self) {
        if let Some(settings) = &self.settings {
            self.first.settle(settings, !self.asleep, self.still, false);
        }
        self.settle_second();
    }

    fn settle_second(&mut self) {
        let Some(settings) = &self.settings else {
            return;
        };
        let wanted = !self.asleep && settings.view.shown == View::Mascot && self.codex.is_some();
        let entering = self.second.is_none() && wanted;
        if entering && let Some(scene) = self.desktop_mascot.clone() {
            let settings_event = Event::Settings(settings.clone());
            let mut parent = self.to_gd().upcast::<Node>();
            let mut second = {
                let _free = self.base_mut();
                DesktopPerformer::open(&scene, &mut parent)
            };
            second.actor.hear(&settings_event);
            if let Some(offer) = &self.offer {
                second.actor.hear(&Event::Offer(offer.clone()));
            }
            self.second = Some(second);
        }
        if let (Some(second), Some(settings)) = (&mut self.second, &self.settings) {
            second.actor.settle(settings, wanted, self.still, true);
            if entering {
                second.actor.present(self.codex.as_ref());
            }
        }
    }

    /// Without the core there is nothing to show.
    fn leave(&mut self, reason: &str) {
        godot_print!("{reason}");
        self.link = None;
        self.base().get_tree().quit();
    }
}

fn is_codex(program: &str) -> bool {
    AgentProgram::named(program) == Some(AgentProgram::Codex)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Speaker {
    First,
    Second,
}

/// The second window has its own 3D world. Instantiating the same scene keeps
/// the model and textures shared while lights, poses and speech move separately.
struct DesktopPerformer {
    window: Gd<Window>,
    actor: Performer,
}

impl DesktopPerformer {
    fn open(mascot: &Gd<PackedScene>, parent: &mut Gd<Node>) -> Self {
        let mut window = Window::new_alloc();
        window.set_visible(false);
        window.set_title("Riggy — Codex");
        window.set_size(Vector2i::new(32, 32));
        window.set_flag(Flags::BORDERLESS, true);
        window.set_flag(Flags::ALWAYS_ON_TOP, true);
        window.set_flag(Flags::TRANSPARENT, true);
        window.set_flag(Flags::MOUSE_PASSTHROUGH, true);
        window.set_transparent_background(true);
        window.set_use_hdr_2d(true);
        window.set_msaa_3d(Msaa::MSAA_4X);
        window.set_use_own_world_3d(true);
        parent.add_child(&window);
        start::open_without_focus();
        window.show();

        let scene = mascot.instantiate_as::<Node3D>();
        let avatar = scene
            .get_node_as::<Node3D>("Riggy")
            .try_dynify()
            .expect("Riggy implements AvatarRig");
        let mut habitat = scene.get_node_as::<MascotWindow>("Mascot");
        habitat.bind_mut().for_codex();
        let actor = Performer::new(avatar, habitat.into_dyn().upcast());
        window.add_child(&scene);
        Self { window, actor }
    }
}

struct Performer {
    avatar: DynGd<Node3D, dyn AvatarRig>,
    habitat: DynGd<Node, dyn Habitat>,
    /// How loud the voice will be; the core knows it a little before it is heard.
    voice: VecDeque<Loudness>,
    present: Option<Present>,
}

impl Performer {
    fn new(avatar: DynGd<Node3D, dyn AvatarRig>, habitat: DynGd<Node, dyn Habitat>) -> Self {
        Self {
            avatar,
            habitat,
            voice: VecDeque::new(),
            present: None,
        }
    }

    fn is_gone(&self) -> bool {
        self.habitat.dyn_bind().is_gone()
    }

    fn present(&mut self, present: Option<&Present>) {
        // Changes to another program must not restart this avatar's mood or bubble.
        if self.present.as_ref() != present {
            self.present = present.cloned();
            self.habitat.dyn_bind_mut().present(present);
            self.avatar.dyn_bind_mut().work_for(present);
        }
    }

    fn hear(&mut self, event: &Event) {
        self.habitat.dyn_bind_mut().hear(event);
        match event {
            Event::Monitors(contents) => self.habitat.dyn_bind_mut().fill_monitors(contents),
            Event::Speaking { spoken, .. } => self.speak(spoken.is_some()),
            Event::Loudness { moment, .. } => self.voice.push_back(*moment),
            _ => {}
        }
    }

    fn speak(&mut self, speaking: bool) {
        let mut avatar = self.avatar.dyn_bind_mut();
        avatar.speak(speaking);
        if !speaking {
            self.voice.clear();
            avatar.hear_voice(0.0);
        }
    }

    fn settle(&mut self, settings: &Settings, wanted: bool, still: bool, codex: bool) {
        let view = &settings.view;
        let mut habitat = self.habitat.dyn_bind_mut();
        if wanted && habitat.suits(view.shown) {
            let mut look = view.look.clone();
            if still {
                look.movement = 0.0;
            }
            if codex {
                look.holo_color = view.codex_color;
            }
            self.avatar.dyn_bind_mut().dress(&look);
            habitat.show(view);
        } else {
            habitat.leave();
            drop(habitat);
            self.speak(false);
        }
    }

    fn advance(&mut self, now: u64, still: bool) -> (i32, Vec<Request>) {
        let mut habitat = self.habitat.dyn_bind_mut();
        let mut avatar = self.avatar.dyn_bind_mut();
        let mut heard = None;
        while self.voice.front().is_some_and(|voice| voice.at <= now) {
            heard = self.voice.pop_front();
        }
        if let Some(voice) = heard {
            avatar.hear_voice(voice.level);
        }
        let rate = habitat.frame_rate(avatar.is_lively());
        avatar.hold_still(still || habitat.is_turned());
        avatar.travel(habitat.travel());
        avatar.notice(habitat.noticed());
        avatar.see_light(habitat.brightness());
        if avatar.is_on_course() {
            habitat.set_off();
        }
        habitat.light_up(avatar.glow());
        (rate, habitat.requests())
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
