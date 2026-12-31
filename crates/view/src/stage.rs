//! The root of the scene: listens to the core and passes its events on.

use std::collections::{BTreeMap, VecDeque};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use godot::classes::viewport::Msaa;
use godot::classes::window::Flags;
use godot::classes::{INode, INode3D, Node, Node3D, PackedScene, Window};
use godot::obj::DynGd;
use godot::prelude::*;
use riggy_domain::agent::Present;
use riggy_domain::agent_programs::AgentProgram;
use riggy_domain::look::Look;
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
    /// The mascots of the agents beside the first. One stays until it has left the desktop.
    further: BTreeMap<AgentProgram, DesktopPerformer>,
    /// What they show; only connected agents have an entry.
    presents: BTreeMap<AgentProgram, Present>,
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
        for performer in self.further.values_mut() {
            let (its_rate, changes) = performer.actor.advance(now, self.still);
            rate = rate.max(its_rate);
            requests.extend(changes);
        }
        self.further.retain(|_, performer| {
            let is_gone = performer.actor.is_gone();
            if is_gone {
                performer.window.queue_free();
            }
            !is_gone
        });
        draw_at(rate);
        for request in requests {
            if let Some(link) = &mut self.link
                && let Err(err) = link.send(&request)
            {
                self.leave(&err.to_string());
            }
        }
        if first_gone && self.further.is_empty() {
            self.leave("Riggy is not shown any more");
        }
    }
}

impl Stage {
    fn show(&mut self, event: Event) {
        match event {
            Event::Shown(programs) => {
                let desktop = self.desktop_mascot.is_some();
                let mut first = None;
                let mut presents = BTreeMap::new();
                for present in programs {
                    let has_own = desktop && !present.preview;
                    match AgentProgram::further(&present.session.name).filter(|_| has_own) {
                        Some(agent) => drop(presents.insert(agent, present)),
                        None => drop(first.get_or_insert(present)),
                    }
                }
                self.first.present(first.as_ref());
                let changed = !presents.keys().eq(self.presents.keys());
                self.presents = presents;
                if changed {
                    if let Some(Speaker::Further(agent)) = self.speaker
                        && !self.presents.contains_key(&agent)
                    {
                        self.speaker = None;
                    }
                    self.settle_further();
                }
                for (agent, performer) in &mut self.further {
                    performer.actor.present(self.presents.get(agent));
                }
            }
            Event::Settings(settings) => {
                self.tell_all(&Event::Settings(settings.clone()));
                self.settings = Some(settings);
                self.settle();
            }
            Event::Offer(offer) => {
                self.tell_all(&Event::Offer(offer.clone()));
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
                    let agent = program.as_deref().and_then(AgentProgram::further);
                    let agent = agent.filter(|agent| {
                        self.presents.contains_key(agent) && self.further.contains_key(agent)
                    });
                    self.speaker = Some(agent.map_or(Speaker::First, Speaker::Further));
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

    fn tell_all(&mut self, event: &Event) {
        self.first.hear(event);
        for performer in self.further.values_mut() {
            performer.actor.hear(event);
        }
    }

    fn pass_sound(&mut self, event: &Event) {
        match self.speaker {
            Some(Speaker::First) => self.first.hear(event),
            Some(Speaker::Further(agent)) => {
                if let Some(performer) = self.further.get_mut(&agent) {
                    performer.actor.hear(event);
                }
            }
            None => {}
        }
    }

    fn settle(&mut self) {
        if let Some(settings) = &self.settings {
            let look = settings.view.look.clone();
            self.first.settle(settings, look, !self.asleep, self.still);
        }
        self.settle_further();
    }

    /// Opens the mascots of the agents that have come, and lets those go that are not wanted any more.
    fn settle_further(&mut self) {
        let Some(settings) = self.settings.clone() else {
            return;
        };
        let has_mascots = !self.asleep && settings.view.shown == View::Mascot;
        if let Some(scene) = self.desktop_mascot.clone().filter(|_| has_mascots) {
            let missing: Vec<_> = self
                .presents
                .keys()
                .filter(|agent| !self.further.contains_key(agent))
                .copied()
                .collect();
            for agent in missing {
                let mut parent = self.to_gd().upcast::<Node>();
                let mut performer = {
                    let _free = self.base_mut();
                    DesktopPerformer::open(agent, &scene, &mut parent)
                };
                performer.actor.hear(&Event::Settings(settings.clone()));
                if let Some(offer) = &self.offer {
                    performer.actor.hear(&Event::Offer(offer.clone()));
                }
                self.further.insert(agent, performer);
            }
        }
        for (&agent, performer) in &mut self.further {
            let present = self.presents.get(&agent);
            let look = settings.view.look_of(agent);
            let wanted = has_mascots && present.is_some();
            performer.actor.settle(&settings, look, wanted, self.still);
            if wanted {
                performer.actor.present(present);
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

#[derive(Clone, Copy, PartialEq, Eq)]
enum Speaker {
    First,
    Further(AgentProgram),
}

/// The window of a further mascot, which has its own 3D world. Instantiating the same scene keeps
/// the model and textures shared while lights, poses and speech move separately.
struct DesktopPerformer {
    window: Gd<Window>,
    actor: Performer,
}

impl DesktopPerformer {
    fn open(agent: AgentProgram, mascot: &Gd<PackedScene>, parent: &mut Gd<Node>) -> Self {
        let mut window = Window::new_alloc();
        window.set_visible(false);
        window.set_title(&format!("Riggy — {}", agent.name()));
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
        habitat.bind_mut().belong_to(agent);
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

    fn settle(&mut self, settings: &Settings, mut look: Look, wanted: bool, still: bool) {
        let view = &settings.view;
        let mut habitat = self.habitat.dyn_bind_mut();
        if wanted && habitat.suits(view.shown) {
            if still {
                look.movement = 0.0;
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
