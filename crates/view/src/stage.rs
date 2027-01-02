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
use riggy_domain::greeting::Scene;
use riggy_domain::look::Look;
use riggy_domain::messages::{Event, Offer, Request};
use riggy_domain::ports::CoreLink;
use riggy_domain::settings::Settings;

use crate::avatar::{AvatarRig, Performance};
use crate::mascot::MascotWindow;
use crate::start;
use crate::window::draw_at;

#[derive(GodotClass)]
#[class(base = Node3D, init)]
struct Stage {
    base: Base<Node3D>,
    link: Option<Box<dyn CoreLink>>,
    #[export]
    avatar: OnEditor<DynGd<Node3D, dyn AvatarRig>>,
    #[export]
    mascot: OnEditor<Gd<MascotWindow>>,
    /// The scene of a mascot that gets a window of its own.
    #[export]
    desktop_mascot: OnEditor<Gd<PackedScene>>,
    /// One stays until it has left the desktop. That of the host is always there, seen or not, since it has the window that Godot opens by itself.
    mascots: BTreeMap<AgentProgram, Performer>,
    programs: Vec<Present>,
    /// None until the core has described the view.
    figures: Option<Vec<AgentProgram>>,
    settings: Option<Box<Settings>>,
    /// Where those stand that greet the user in the setup.
    scene: Scene,
    offer: Option<Box<Offer>>,
    speaker: Option<AgentProgram>,
    /// Which avatar now follows that voice.
    heard_by: Option<AgentProgram>,
    #[init(val = start::is_still())]
    still: bool,
}

#[godot_api]
impl INode3D for Stage {
    fn ready(&mut self) {
        let host = Performer::new(self.avatar.clone(), self.mascot.clone(), None);
        self.mascots.insert(AgentProgram::HOST, host);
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
        let mut rate = 0;
        let mut requests = Vec::new();
        for mascot in self.mascots.values_mut() {
            let (its_rate, changes) = mascot.advance(now, self.still);
            rate = rate.max(its_rate);
            requests.extend(changes);
        }
        self.mascots.retain(|_, mascot| !mascot.is_closed());
        draw_at(rate);
        for request in requests {
            if let Some(link) = &mut self.link
                && let Err(err) = link.send(&request)
            {
                self.leave(&err.to_string());
            }
        }
        if self.mascots.values().all(Performer::is_gone) {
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
            Event::Scene(scene) => {
                self.tell_all(&Event::Scene(scene.clone()));
                self.scene = scene;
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
                let program = program.as_deref();
                self.speaker = spoken
                    .as_ref()
                    .map(|_| program.map_or(AgentProgram::HOST, AgentProgram::for_name));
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
            _ => {}
        }
    }

    fn tell_all(&mut self, event: &Event) {
        for mascot in self.mascots.values_mut() {
            mascot.hear(event);
        }
    }

    fn pass_sound(&mut self, agent: AgentProgram, event: &Event) {
        if let Some(mascot) = self.mascots.get_mut(&agent) {
            mascot.hear(event);
        }
    }

    fn voice_on(&mut self, agent: AgentProgram, on: bool) {
        if let Some(mascot) = self.mascots.get_mut(&agent) {
            mascot.performance.speak(on);
        }
    }

    fn settle_voice(&mut self) {
        let figures = self.figures.as_deref().unwrap_or_default();
        let visible = |agent| figures.contains(&agent) && self.mascots.contains_key(&agent);
        let next = self.speaker.and_then(|agent| {
            if visible(agent) {
                return Some(agent);
            }
            // What an agent that has left said last can be repeated on the Riggy of the host.
            let is_tried = |present: &Present| {
                present.preview && AgentProgram::named(&present.session.name) == Some(agent)
            };
            let host = AgentProgram::HOST;
            (visible(host) && self.programs.iter().any(is_tried)).then_some(host)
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

    /// Opens the mascots that are wanted and lets the others take their leave.
    fn settle(&mut self) {
        let (Some(settings), Some(figures)) = (self.settings.clone(), self.figures.clone()) else {
            return;
        };
        let is_wanted = |agent| figures.contains(&agent);
        for agent in AgentProgram::ALL {
            if is_wanted(agent) && !self.mascots.contains_key(&agent) {
                self.open(agent, &settings);
            }
        }
        for (&agent, mascot) in &mut self.mascots {
            let present = self
                .programs
                .iter()
                .find(|present| shown_by(present) == agent);
            let look = settings.view.look_of(agent);
            // First its bubble opens, in which it then says what it came for.
            mascot.settle(&settings, look, is_wanted(agent), self.still);
            mascot.present(present);
        }
        self.settle_voice();
    }

    fn open(&mut self, agent: AgentProgram, settings: &Settings) {
        let scene = self.desktop_mascot.clone();
        let mut parent = self.to_gd().upcast::<Node>();
        let mut mascot = {
            let _free = self.base_mut();
            Performer::open(agent, &scene, &mut parent)
        };
        mascot.hear(&Event::Settings(Box::new(settings.clone())));
        mascot.hear(&Event::Scene(self.scene.clone()));
        if let Some(offer) = &self.offer {
            mascot.hear(&Event::Offer(offer.clone()));
        }
        self.mascots.insert(agent, mascot);
    }

    /// Without the core there is nothing to show.
    fn leave(&mut self, reason: &str) {
        godot_print!("{reason}");
        self.link = None;
        self.base().get_tree().quit();
    }
}

/// Whose Riggy shows this.
fn shown_by(present: &Present) -> AgentProgram {
    if present.preview {
        AgentProgram::HOST
    } else {
        AgentProgram::for_name(&present.session.name)
    }
}

/// One mascot: the avatar, and how it stands on the desktop.
struct Performer {
    performance: Performance,
    mascot: Gd<MascotWindow>,
    /// Its window if it is not the one that Godot opens by itself.
    window: Option<Gd<Window>>,
}

impl Performer {
    fn new(
        avatar: DynGd<Node3D, dyn AvatarRig>,
        mascot: Gd<MascotWindow>,
        window: Option<Gd<Window>>,
    ) -> Self {
        Self {
            performance: Performance::new(avatar),
            mascot,
            window,
        }
    }

    /// Opens a mascot in a window with its own 3D world. Instantiating the same scene keeps the model and textures shared while lights, poses and speech move separately.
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
        let mut mascot = scene.get_node_as::<MascotWindow>("Mascot");
        mascot.bind_mut().belong_to(agent);
        window.add_child(&scene);
        Self::new(avatar, mascot, Some(window))
    }

    fn is_gone(&self) -> bool {
        self.mascot.bind().is_gone()
    }

    /// Closes its own window once it has left the desktop.
    fn is_closed(&mut self) -> bool {
        let is_gone = self.is_gone();
        match &mut self.window {
            Some(window) if is_gone => {
                window.queue_free();
                true
            }
            _ => false,
        }
    }

    fn present(&mut self, present: Option<&Present>) {
        if self.performance.present(present) {
            self.mascot.bind_mut().present(present);
        }
    }

    fn hear(&mut self, event: &Event) {
        self.mascot.bind_mut().hear(event);
        self.performance.hear(event);
    }

    fn settle(&mut self, settings: &Settings, look: Look, wanted: bool, still: bool) {
        let mut mascot = self.mascot.bind_mut();
        if wanted {
            self.performance.dress(look, still);
            mascot.show(settings);
        } else {
            mascot.leave();
            self.performance.speak(false);
        }
    }

    fn advance(&mut self, now: u64, still: bool) -> (i32, Vec<Request>) {
        let mut mascot = self.mascot.bind_mut();
        let rate = mascot.frame_rate(self.performance.is_lively());
        let colour = self.performance.advance(
            now,
            still || mascot.is_turned(),
            mascot.travel(),
            mascot.noticed(),
            mascot.brightness(),
        );
        if self.performance.is_on_course() {
            mascot.set_off();
        }
        mascot.tint_bubble(colour);
        (rate, mascot.requests())
    }
}

/// The first scene: opens the desktop mascots or the settings.
#[derive(GodotClass)]
#[class(base = Node, init)]
struct Opening {
    base: Base<Node>,
    #[export(file = "*.tscn")]
    desktop: GString,
    #[export(file = "*.tscn")]
    settings: GString,
}

#[godot_api]
impl INode for Opening {
    fn ready(&mut self) {
        let scene = if start::is_for_settings() {
            &self.settings
        } else {
            &self.desktop
        };
        let stage = load::<PackedScene>(scene).instantiate_as::<Node>();
        self.base_mut().add_child(&stage);
    }
}
