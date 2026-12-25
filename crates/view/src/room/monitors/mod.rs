//! The monitors of a room. One of them is for the settings and always on. Of the others, one for which nobody has anything is switched off. The others keep their picture until the core gives them another one, so a picture is drawn only once.

mod screen;
mod session;

use godot::classes::MeshInstance3D;
use godot::prelude::*;
use riggy_domain::monitors::Content;

pub use self::screen::Style;
use self::screen::{Screen, Shown};
use super::surface::{Surface, first_hit};

pub struct Monitors {
    agents: Vec<Screen>,
    settings: Option<Screen>,
    style: Style,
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
        }
    }

    /// All of them; their numbers begin with those for the agents.
    fn screens(&self) -> impl Iterator<Item = &Screen> {
        self.agents.iter().chain(&self.settings)
    }

    fn screens_mut(&mut self) -> impl Iterator<Item = &mut Screen> {
        self.agents.iter_mut().chain(&mut self.settings)
    }

    pub fn surfaces(&self) -> Vec<Surface> {
        self.screens().map(Screen::surface).collect()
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
        let contents = contents.iter().map(Some).chain(std::iter::repeat(None));
        for (screen, content) in self.agents.iter_mut().zip(contents) {
            screen.show(content.cloned().map(Shown::Agent), &self.style, painter);
        }
    }

    /// Riggy's hologram has another colour now.
    pub fn take_over(&mut self, glow: Color) {
        self.style.glow = glow;
        for screen in self.screens_mut() {
            screen.take_over(glow);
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
