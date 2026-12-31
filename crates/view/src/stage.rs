//! The root of the scene: listens to the core and passes its events on.

use std::collections::BTreeMap;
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
use riggy_domain::monitors::room_places;
use riggy_domain::ports::CoreLink;
use riggy_domain::settings::{Settings, View};

use crate::avatar::{AvatarRig, Performance};
use crate::habitat::{Habitat, draw_at};
use crate::mascot::MascotWindow;
use crate::room::RoomWindow;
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
    /// Only the desktop gives the further agents a window of their own.
    #[export]
    desktop_mascot: Option<Gd<PackedScene>>,
    #[init(val = OnReady::manual())]
    first: OnReady<Performer>,
    room: Option<Gd<RoomWindow>>,
    /// The mascots of the agents beside the first. One stays until it has left the desktop.
    further: BTreeMap<AgentProgram, DesktopPerformer>,
    programs: Vec<Present>,
    /// None until the core has described the view.
    figures: Option<Vec<AgentProgram>>,
    settings: Option<Box<Settings>>,
    offer: Option<Box<Offer>>,
    speaker: Option<AgentProgram>,
    /// Which avatar now follows that voice.
    heard_by: Option<AgentProgram>,
    room_second: Option<AgentProgram>,
    #[init(val = start::is_still())]
    still: bool,
}

#[godot_api]
impl INode3D for Stage {
    fn ready(&mut self) {
        self.first
            .init(Performer::new(self.avatar.clone(), self.habitat.clone()));
        self.room = self.habitat.clone().into_gd().try_cast().ok();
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
        if let Some(room) = &mut self.room {
            rate = rate.max(room.bind_mut().advance_second(now, self.still));
        }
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
                self.programs = programs;
                self.settle();
            }
            Event::Figures(figures) => {
                self.figures = Some(figures);
                self.settle();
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
            Event::Speaking {
                ref program,
                ref spoken,
                ..
            } => {
                self.speaker = spoken.as_ref().map(|_| {
                    program
                        .as_deref()
                        .map_or(AgentProgram::ClaudeCode, AgentProgram::for_name)
                });
                self.settle_voice();
                if let Some(agent) = self.heard_by {
                    self.pass_sound(agent, &event);
                }
            }
            Event::Loudness { .. } => {
                if let Some(agent) = self.heard_by {
                    self.pass_sound(agent, &event);
                }
            }
            _ => self.first.hear(&event),
        }
    }

    fn tell_all(&mut self, event: &Event) {
        self.first.hear(event);
        for performer in self.further.values_mut() {
            performer.actor.hear(event);
        }
    }

    fn pass_sound(&mut self, agent: AgentProgram, event: &Event) {
        if agent.is_first() {
            self.first.hear(event);
        } else if let Some(room) = &mut self.room {
            room.bind_mut().hear_second(agent, event);
        } else if let Some(performer) = self.further.get_mut(&agent) {
            performer.actor.hear(event);
        }
    }

    fn voice_on(&mut self, agent: AgentProgram, on: bool) {
        if agent.is_first() {
            self.first.performance.speak(on);
        } else if let Some(room) = &mut self.room {
            room.bind_mut().speak_as(agent, on);
        } else if let Some(performer) = self.further.get_mut(&agent) {
            performer.actor.performance.speak(on);
        }
    }

    fn settle_voice(&mut self) {
        let visible = |agent| {
            self.figures
                .as_ref()
                .is_some_and(|figures| figures.contains(&agent))
                && self.settings.as_ref().is_some_and(|settings| {
                    self.first.habitat.dyn_bind().suits(settings.view.shown)
                })
                && (agent.is_first()
                    || self.room_second == Some(agent)
                    || self.further.contains_key(&agent))
        };
        let next = self.speaker.and_then(|agent| {
            if visible(agent) {
                return Some(agent);
            }
            // Repeating a departed agent can show its state on the first Riggy.
            let first = AgentProgram::ClaudeCode;
            (visible(first)
                && self.programs.iter().any(|present| {
                    present.preview && AgentProgram::named(&present.session.name) == Some(agent)
                }))
            .then_some(first)
        });
        if next != self.heard_by {
            if let Some(agent) = self.heard_by {
                self.voice_on(agent, false);
            }
            self.heard_by = next;
            if let Some(agent) = next {
                self.voice_on(agent, true);
            }
        }
    }

    fn settle(&mut self) {
        let (Some(settings), Some(figures)) = (&self.settings, &self.figures) else {
            return;
        };
        let settings = settings.clone();
        let figures = figures.clone();
        let look = settings.view.look.clone();
        let first = AgentProgram::ClaudeCode;
        if let Some(room) = &mut self.room {
            let wants_room = settings.view.shown.is_room() && !figures.is_empty();
            self.first.settle(&settings, look, wants_room, self.still);
            let [home, _, _] = room_places(&self.programs);
            self.first.present(home);
            let mut room = room.bind_mut();
            room.show_home(wants_room && figures.contains(&first));
            let second = wants_room
                .then(|| figures.iter().copied().find(|agent| !agent.is_first()))
                .flatten();
            let present = second.and_then(|agent| {
                self.programs.iter().find(|present| {
                    !present.preview && AgentProgram::named(&present.session.name) == Some(agent)
                })
            });
            self.room_second = room.show_second(second, present);
            room.dress_second(&settings, self.still);
        } else {
            let home = self.programs.iter().find(|present| {
                present.preview || AgentProgram::further(&present.session.name).is_none()
            });
            self.first.present(home);
            self.first
                .settle(&settings, look, figures.contains(&first), self.still);
            self.settle_further(&settings, &figures);
        }
        self.settle_voice();
    }

    /// Opens the mascots that are wanted and lets the others take their leave.
    fn settle_further(&mut self, settings: &Settings, figures: &[AgentProgram]) {
        let wants_mascots = settings.view.shown == View::Mascot;
        if let Some(scene) = self.desktop_mascot.clone().filter(|_| wants_mascots) {
            for agent in figures.iter().copied().filter(|agent| !agent.is_first()) {
                if self.further.contains_key(&agent) {
                    continue;
                }
                let mut parent = self.to_gd().upcast::<Node>();
                let mut performer = {
                    let _free = self.base_mut();
                    DesktopPerformer::open(agent, &scene, &mut parent)
                };
                performer
                    .actor
                    .hear(&Event::Settings(Box::new(settings.clone())));
                if let Some(offer) = &self.offer {
                    performer.actor.hear(&Event::Offer(offer.clone()));
                }
                self.further.insert(agent, performer);
            }
        }
        for (&agent, performer) in &mut self.further {
            let look = settings.view.look_of(agent);
            let wanted = wants_mascots && figures.contains(&agent);
            performer.actor.settle(settings, look, wanted, self.still);
            if wanted {
                let present = self.programs.iter().find(|present| {
                    !present.preview && AgentProgram::named(&present.session.name) == Some(agent)
                });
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
    performance: Performance,
    habitat: DynGd<Node, dyn Habitat>,
}

impl Performer {
    fn new(avatar: DynGd<Node3D, dyn AvatarRig>, habitat: DynGd<Node, dyn Habitat>) -> Self {
        Self {
            performance: Performance::new(avatar),
            habitat,
        }
    }

    fn is_gone(&self) -> bool {
        self.habitat.dyn_bind().is_gone()
    }

    fn present(&mut self, present: Option<&Present>) {
        if self.performance.present(present) {
            self.habitat.dyn_bind_mut().present(present);
        }
    }

    fn hear(&mut self, event: &Event) {
        let mut habitat = self.habitat.dyn_bind_mut();
        habitat.hear(event);
        if let Event::Monitors(contents) = event {
            habitat.fill_monitors(contents);
        }
        self.performance.hear(event);
    }

    fn settle(&mut self, settings: &Settings, look: Look, wanted: bool, still: bool) {
        let view = &settings.view;
        let mut habitat = self.habitat.dyn_bind_mut();
        if wanted && habitat.suits(view.shown) {
            self.performance.dress(look, still);
            habitat.show(view);
        } else {
            habitat.leave();
            self.performance.speak(false);
        }
    }

    fn advance(&mut self, now: u64, still: bool) -> (i32, Vec<Request>) {
        let mut habitat = self.habitat.dyn_bind_mut();
        let rate = habitat.frame_rate(self.performance.is_lively());
        let glow = self.performance.advance(
            now,
            still || habitat.is_turned(),
            habitat.travel(),
            habitat.noticed(),
            habitat.brightness(),
        );
        if self.performance.is_on_course() {
            habitat.set_off();
        }
        habitat.light_up(glow);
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
