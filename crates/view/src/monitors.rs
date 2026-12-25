//! The monitors of a room. One of them is for the settings and always on. Of the others, one for which nobody has anything is switched off. The others keep their picture until the core gives them another one, so a picture is drawn only once.

use std::f32::consts::PI;

use godot::classes::image::Interpolation;
use godot::classes::light_3d::Param;
use godot::classes::sub_viewport::UpdateMode;
use godot::classes::{
    IPanelContainer, ImageTexture, Label, MeshInstance3D, PanelContainer, QuadMesh, ShaderMaterial,
    SpotLight3D, SubViewport,
};
use godot::prelude::*;
use riggy_domain::agent::{AgentSession, AgentState};
use riggy_domain::monitors::Content;

use crate::ride::Surface;

/// The pixels of a picture from top to bottom. Its scene is laid out for the same height.
const LINES: f32 = 900.0;
/// For how many pictures of the room Godot gets to lay out and draw a new picture.
const DRAWING: u8 = 3;

/// How many seconds a monitor takes to come on and to go dark.
const COMING_ON: f32 = 0.7;
const GOING_DARK: f32 = 0.2;

/// Monitors are on a layer of their own, so that the light of Riggy's hologram leaves no spot on their glass.
const MONITOR_LAYER: u32 = 4;

/// The light of a monitor starts this far behind it, compared with its height, so that it spreads as from a surface instead of from a point.
const BEHIND: f32 = 0.35;
const LIGHT_ANGLE: f32 = 78.0;
/// How far its light reaches, in metres.
const LIGHT_REACH: f32 = 7.0;
/// The part of the waiting picture that shines in Riggy's colour, and the light of the rest.
const RING_SHARE: f32 = 0.05;
const WAITING_GROUND: Color = Color::from_rgb(0.003, 0.02, 0.04);
/// The average light of the gear wheel and its ground.
const GEAR_LIGHT: Color = Color::from_rgb(0.02, 0.09, 0.12);

pub struct Monitors {
    screens: Vec<Screen>,
    /// Drawn for every session, as large as its monitor.
    session: Gd<PackedScene>,
    /// The glass of a monitor with a picture, and of one that waits for an agent.
    picture: Gd<ShaderMaterial>,
    waiting: Gd<ShaderMaterial>,
    /// The colour of Riggy's hologram.
    glow: Color,
}

#[derive(Clone, PartialEq)]
enum Shown {
    Agent(Content),
    Settings,
}

struct Screen {
    surface: Surface,
    mesh: Gd<MeshInstance3D>,
    glass: Gd<ShaderMaterial>,
    /// What it casts on the room and on Riggy.
    light: Gd<SpotLight3D>,
    /// How bright the picture is on average.
    average: Color,
    shows: Option<Shown>,
    /// The next picture, and how long it still takes.
    drawn: Option<(Gd<SubViewport>, u8)>,
    /// 0 is off and 1 is on.
    power: f32,
}

impl Monitors {
    /// The monitors below `parent`, in their order there. All of them are off.
    pub fn below(
        parent: &Gd<Node>,
        session: Gd<PackedScene>,
        picture: Gd<ShaderMaterial>,
        waiting: Gd<ShaderMaterial>,
    ) -> Self {
        let meshes = parent.get_children();
        let meshes = meshes.iter_shared();
        let screens = meshes
            .filter_map(|node| Screen::on(node.try_cast().ok()?, &picture))
            .collect();
        Self {
            screens,
            session,
            picture,
            waiting,
            glow: Color::BLACK,
        }
    }

    pub fn surfaces(&self) -> Vec<Surface> {
        self.screens.iter().map(|screen| screen.surface).collect()
    }

    /// Adds the monitor for the settings, which shows a gear wheel from now on.
    pub fn add_settings(&mut self, mesh: Gd<MeshInstance3D>, gear: &Gd<ShaderMaterial>) {
        if let Some(mut screen) = Screen::on(mesh, gear) {
            let mut glass = screen.glass.clone();
            glass.set_shader_parameter("format", &screen.format().to_variant());
            screen.shows = Some(Shown::Settings);
            screen.cover(glass, GEAR_LIGHT);
            self.screens.push(screen);
        }
    }

    /// Whether this monitor has something to show.
    pub fn is_on(&self, number: usize) -> bool {
        let screen = self.screens.get(number);
        screen.is_some_and(|screen| screen.shows.is_some())
    }

    /// Gives every monitor for agents its content and switches the others off. The pictures appear a moment later; `painter` holds them until then.
    pub fn fill(&mut self, contents: &[Content], painter: &mut Gd<Node>) {
        let contents = contents.iter().map(Some).chain(std::iter::repeat(None));
        let screens = self.screens.iter_mut();
        let screens = screens.filter(|screen| screen.shows != Some(Shown::Settings));
        for (screen, content) in screens.zip(contents) {
            let shows = content.cloned().map(Shown::Agent);
            if screen.shows == shows {
                continue;
            }
            screen.shows = shows;
            if let Some((mut old, _)) = screen.drawn.take() {
                old.queue_free();
            }
            match content {
                // The last picture fades away.
                None => {}
                Some(Content::Waiting) => screen.wait(&self.waiting, self.glow),
                Some(Content::Session(session)) => screen.draw(&self.session, session, painter),
            }
        }
    }

    /// Riggy's hologram has another colour now.
    pub fn take_over(&mut self, glow: Color) {
        self.glow = glow;
        for screen in &mut self.screens {
            if screen.shows == Some(Shown::Agent(Content::Waiting)) {
                screen.wait_in(glow);
            }
        }
    }

    /// Puts pictures on the monitors as soon as they are drawn, and switches monitors on and off. Called once for every picture of the room, `delta` seconds after the last one.
    pub fn go_on(&mut self, delta: f32) {
        for screen in &mut self.screens {
            screen.finish(&self.picture);
            screen.switch(delta);
        }
    }

    /// Whether a picture is on its way or a monitor comes on or goes off.
    pub fn is_changing(&self) -> bool {
        let changes = |screen: &Screen| screen.drawn.is_some() || screen.power != screen.goal();
        self.screens.iter().any(changes)
    }
}

impl Screen {
    fn on(mut mesh: Gd<MeshInstance3D>, picture: &Gd<ShaderMaterial>) -> Option<Self> {
        let quad = mesh.get_mesh()?.try_cast::<QuadMesh>().ok()?;
        let size = quad.get_size();
        let glass = own(picture);
        mesh.set_surface_override_material(0, &glass);
        mesh.set_layer_mask(MONITOR_LAYER);
        let mut light = SpotLight3D::new_alloc();
        // A lamp shines along -z, a monitor along +z.
        light.set_transform(Transform3D::new(
            Basis::from_axis_angle(Vector3::UP, PI),
            Vector3::BACK * (-BEHIND * size.y),
        ));
        light.set_param(Param::SPOT_ANGLE, LIGHT_ANGLE);
        light.set_param(Param::RANGE, LIGHT_REACH);
        // As real light: at twice the distance a quarter is left.
        light.set_param(Param::ATTENUATION, 2.0);
        light.set_param(Param::SPECULAR, 0.3);
        light.hide();
        mesh.add_child(&light);
        Some(Self {
            surface: Surface {
                place: mesh.get_global_transform(),
                size,
            },
            mesh,
            glass,
            light,
            average: Color::BLACK,
            shows: None,
            drawn: None,
            power: 0.0,
        })
    }

    fn format(&self) -> f32 {
        self.surface.size.x / self.surface.size.y
    }

    fn cover(&mut self, mut glass: Gd<ShaderMaterial>, average: Color) {
        glass.set_shader_parameter("power", &self.power.to_variant());
        self.mesh.set_surface_override_material(0, &glass);
        self.glass = glass;
        self.average = average;
        self.shine();
    }

    fn wait(&mut self, waiting: &Gd<ShaderMaterial>, glow: Color) {
        let mut glass = own(waiting);
        glass.set_shader_parameter("format", &self.format().to_variant());
        self.cover(glass, Color::BLACK);
        self.wait_in(glow);
    }

    fn wait_in(&mut self, glow: Color) {
        self.glass.set_shader_parameter("light", &glow.to_variant());
        self.average = WAITING_GROUND + glow.srgb_to_linear() * RING_SHARE;
        self.shine();
    }

    fn draw(&mut self, scene: &Gd<PackedScene>, session: &AgentSession, painter: &mut Gd<Node>) {
        let mut canvas = SubViewport::new_alloc();
        canvas.set_size(Vector2i::new((LINES * self.format()) as i32, LINES as i32));
        canvas.set_disable_3d(true);
        canvas.set_update_mode(UpdateMode::ALWAYS);
        let mut picture = scene.instantiate_as::<SessionPicture>();
        picture.bind_mut().describe(session);
        canvas.add_child(&picture);
        painter.add_child(&canvas);
        self.drawn = Some((canvas, DRAWING));
    }

    /// Takes over the next picture once it is drawn.
    fn finish(&mut self, glass: &Gd<ShaderMaterial>) {
        let Some((canvas, left)) = &mut self.drawn else {
            return;
        };
        *left = left.saturating_sub(1);
        if *left > 0 {
            return;
        }
        let picture = canvas.get_texture().and_then(|texture| texture.get_image());
        canvas.queue_free();
        self.drawn = None;
        let Some(mut picture) = picture else {
            return;
        };
        let average = average(&picture);
        // Seen from the side, small writing would flicker without them.
        picture.generate_mipmaps();
        let Some(texture) = ImageTexture::create_from_image(&picture) else {
            return;
        };
        let mut glass = own(glass);
        glass.set_shader_parameter("picture", &texture.to_variant());
        self.cover(glass, average);
    }

    fn goal(&self) -> f32 {
        // It stays dark until it has its first picture.
        let is_drawing_first = self.drawn.is_some() && self.power == 0.0;
        f32::from(u8::from(self.shows.is_some() && !is_drawing_first))
    }

    fn switch(&mut self, delta: f32) {
        let goal = self.goal();
        if self.power == goal {
            return;
        }
        self.power = if goal > self.power {
            (self.power + delta / COMING_ON).min(goal)
        } else {
            (self.power - delta / GOING_DARK).max(goal)
        };
        self.glass
            .set_shader_parameter("power", &self.power.to_variant());
        self.shine();
    }

    /// Lets it cast as much light as a surface of its size and brightness.
    fn shine(&mut self) {
        let Color { r, g, b, .. } = self.average;
        let strongest = r.max(g).max(b);
        let area = self.surface.size.x * self.surface.size.y;
        let energy = strongest * area / PI * self.power;
        self.light.set_visible(energy > 0.001);
        if energy > 0.001 {
            let colour = Color::from_rgb(r / strongest, g / strongest, b / strongest);
            self.light.set_color(colour.linear_to_srgb());
            self.light.set_param(Param::ENERGY, energy);
        }
    }
}

/// A material for one monitor alone.
fn own(material: &Gd<ShaderMaterial>) -> Gd<ShaderMaterial> {
    material.duplicate_resource().cast()
}

/// The average light of a picture.
fn average(picture: &Gd<godot::classes::Image>) -> Color {
    let mut small = picture.duplicate_resource().cast::<godot::classes::Image>();
    small
        .resize_ex(8, 8)
        .interpolation(Interpolation::TRILINEAR)
        .done();
    let texels = (0..64).map(|number| small.get_pixel(number % 8, number / 8).srgb_to_linear());
    texels.fold(Color::BLACK, |sum, texel| sum + texel) * (1.0 / 64.0)
}

/// The picture for an agent's session. How it looks is in `rooms/session.tscn`.
#[derive(GodotClass)]
#[class(base = PanelContainer, init)]
struct SessionPicture {
    base: Base<PanelContainer>,
    #[export]
    name_label: OnEditor<Gd<Label>>,
    #[export]
    state_label: OnEditor<Gd<Label>>,
    #[export]
    text_label: OnEditor<Gd<Label>>,
    /// What has the colour of the state.
    #[export]
    accents: Array<Gd<godot::classes::CanvasItem>>,
    #[export]
    working: Color,
    #[export]
    question: Color,
    #[export]
    plan: Color,
    #[export]
    done: Color,
}

#[godot_api]
impl IPanelContainer for SessionPicture {}

impl SessionPicture {
    fn describe(&mut self, session: &AgentSession) {
        let (state, colour) = match session.state {
            AgentState::Working => ("Working", self.working),
            AgentState::Question => ("Has a question", self.question),
            AgentState::Plan => ("Plan ready", self.plan),
            AgentState::Done => ("Done", self.done),
        };
        self.name_label.set_text(&session.name);
        self.state_label.set_text(state);
        self.text_label.set_text(&session.text);
        for mut accent in self.accents.iter_shared() {
            accent.set_self_modulate(colour);
        }
    }
}
