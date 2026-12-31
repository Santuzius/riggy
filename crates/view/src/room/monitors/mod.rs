//! The monitors of a room. One of them is for the settings and always on. Of the others, one for which nobody has anything is switched off. The others keep their picture until the core gives them another one, so a picture is drawn only once.

mod screen;
mod session;

use godot::classes::{MeshInstance3D, Texture2D};
use godot::prelude::*;
use riggy_domain::agent_programs::AgentProgram;
use riggy_domain::monitors::Content;
use riggy_domain::settings::ViewSettings;

use self::screen::{Screen, Shown};
pub use self::screen::{Shine, Style};
use super::surface::{Surface, first_hit};

pub struct Monitors {
    agents: Vec<Screen>,
    settings: Option<Screen>,
    style: Style,
    contents: Vec<Content>,
    colours: [Color; AgentProgram::ALL.len()],
}

impl Monitors {
    /// Those for the agents are off, the one for the settings comes on.
    pub fn new(
        agents: Vec<Gd<MeshInstance3D>>,
        settings: Option<Gd<MeshInstance3D>>,
        style: Style,
        painter: &mut Gd<Node>,
    ) -> Self {
        let new = |mesh| Screen::new(mesh, &style.picture);
        let agents = agents.into_iter().filter_map(new).collect();
        let mut settings = settings.and_then(new);
        if let Some(screen) = &mut settings {
            screen.show(Some(Shown::Settings), &style, painter);
        }
        Self {
            agents,
            settings,
            style,
            contents: Vec::new(),
            colours: [Color::BLACK; AgentProgram::ALL.len()],
        }
    }

    /// All of them; their numbers begin with those for the agents.
    fn screens(&self) -> impl Iterator<Item = &Screen> {
        self.agents.iter().chain(&self.settings)
    }

    pub fn surfaces(&self) -> Vec<Surface> {
        self.screens().map(Screen::surface).collect()
    }

    pub fn agent_surfaces(&self) -> impl Iterator<Item = Surface> + '_ {
        self.agents.iter().map(Screen::surface)
    }

    /// Whether this monitor has something to show.
    pub fn is_on(&self, number: usize) -> bool {
        self.screens().nth(number).is_some_and(Screen::is_on)
    }

    /// The monitor that a ray meets first, if it has something to show.
    pub fn hit(&self, from: Vector3, along: Vector3) -> Option<usize> {
        first_hit(&self.surfaces(), from, along).filter(|&number| self.is_on(number))
    }

    /// Gives every monitor for agents its content and switches the others off. The pictures appear a moment later; `painter` holds them until then.
    pub fn fill(&mut self, contents: &[Content], painter: &mut Gd<Node>) {
        self.contents = contents.to_vec();
        self.redraw(painter);
    }

    /// The ring on each monitor takes the hologram colour of its agent.
    pub fn dress(&mut self, view: &ViewSettings, painter: &mut Gd<Node>) {
        self.colours = AgentProgram::ALL.map(|agent| {
            let colour = if agent.is_first() {
                view.look.holo_color
            } else {
                view.look_of(agent).holo_color
            };
            let [r, g, b] = colour.channels();
            Color::from_rgb(r, g, b)
        });
        self.redraw(painter);
    }

    fn redraw(&mut self, painter: &mut Gd<Node>) {
        for (number, screen) in self.agents.iter_mut().enumerate() {
            let shown = self.contents.get(number).map(|content| {
                let program = match content {
                    Content::Nobody => AgentProgram::ClaudeCode,
                    Content::Session(session) => {
                        AgentProgram::named(&session.name).unwrap_or(AgentProgram::ClaudeCode)
                    }
                };
                let colour = AgentProgram::ALL
                    .iter()
                    .position(|&agent| agent == program)
                    .map(|index| self.colours[index]);
                Shown::Agent {
                    content: content.clone(),
                    colour,
                }
            });
            screen.show(shown, &self.style, painter);
        }
    }

    /// The number of the monitor for the settings.
    pub fn settings(&self) -> Option<usize> {
        self.settings.as_ref().map(|_| self.agents.len())
    }

    /// Shows this on the monitor for the settings, or its gear wheel.
    pub fn show_settings(&mut self, picture: Option<Gd<Texture2D>>) {
        if let Some(screen) = &mut self.settings {
            match picture {
                Some(picture) => screen.show_live(&picture, &self.style),
                None => screen.show_gear(&self.style),
            }
        }
    }

    /// Shows the same as before in this style. The monitor for the settings gets its gear wheel.
    pub fn restyle(&mut self, style: Style, painter: &mut Gd<Node>) {
        self.style = style;
        for screen in self.agents.iter_mut().chain(&mut self.settings) {
            screen.restyle(&self.style, painter);
        }
    }

    /// Puts pictures on the monitors as soon as they are drawn, and switches monitors on and off. Called once for every picture of the room, `delta` seconds after the last one.
    pub fn go_on(&mut self, delta: f32) {
        for screen in self.agents.iter_mut().chain(&mut self.settings) {
            screen.go_on(&self.style, delta);
        }
    }

    /// Whether a picture is on its way or a monitor comes on or goes off.
    pub fn is_changing(&self) -> bool {
        self.screens().any(Screen::is_changing)
    }
}
