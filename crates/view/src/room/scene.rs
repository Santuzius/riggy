//! What a room brings with it: its monitors, the places of the cameras and those of the Riggies. The names of the nodes are in `doc/room.md`.

use godot::classes::{
    Camera3D, LightmapGi, MeshInstance3D, Node3D, ProjectSettings, RenderingServer,
};
use godot::prelude::*;
use riggy_domain::light::LightCube;

use super::ride::Pose;
use crate::start;

/// Metadata of the room: how strong Riggy's lights are in it, compared with a dark desktop.
const RIGGY_LIGHT: &str = "riggy_light";
/// Metadata of a spot: the light that reaches it from its six sides, as six colours.
const LIGHT: &str = "light";

/// The scene of a room.
pub struct Scene(Gd<Node3D>);

impl Scene {
    /// The room this process was told to show, as a child of `parent`.
    pub fn furnished(mut parent: Gd<Node>) -> Result<Self, String> {
        let room = furnished_room()?;
        parent.add_child(&room);
        if let Some(light) = room.try_get_node_as::<LightmapGi>("Light") {
            // It has no size of its own, so Godot would drop it as soon as the origin of the room is out of sight.
            RenderingServer::singleton().instance_set_ignore_culling(light.get_instance(), true);
        }
        Ok(Self(room))
    }

    /// How strong Riggy's lights are here; 1 is as on a dark desktop.
    pub fn riggy_light(&self) -> f32 {
        if !self.0.has_meta(RIGGY_LIGHT) {
            return 1.0;
        }
        self.0.get_meta(RIGGY_LIGHT).try_to_relaxed().unwrap_or(1.0)
    }

    /// The monitors for agents, the large one first.
    pub fn agent_monitors(&self) -> Vec<Gd<MeshInstance3D>> {
        self.meshes("Monitors")
    }

    pub fn settings_monitor(&self) -> Option<Gd<MeshInstance3D>> {
        self.meshes("Settings").into_iter().next()
    }

    fn meshes(&self, group: &str) -> Vec<Gd<MeshInstance3D>> {
        let Some(group) = self.0.try_get_node_as::<Node>(group) else {
            return Vec::new();
        };
        let nodes = group.get_children();
        let meshes = nodes.iter_shared().filter_map(|node| node.try_cast().ok());
        meshes.collect()
    }

    /// The node with this name in one of the groups.
    fn marked<T: Inherits<Node>>(&self, group: &str, name: &str) -> Option<Gd<T>> {
        self.0.try_get_node_as::<T>(&format!("{group}/{name}"))
    }

    /// The camera for the whole room in a window of this format, width divided by height. A room has one for wide and one for tall windows; the others get something between them.
    pub fn overview(&self, format: f32) -> Option<Pose> {
        let pose = |name| {
            let camera = self.marked::<Camera3D>("Cameras", name)?;
            Some(Pose::of(camera.get_global_transform(), camera.get_fov()))
        };
        let wide = pose("wide")?;
        let tall = pose("tall").unwrap_or(wide);
        Some(wide.towards(tall, tallness(format)))
    }

    /// Where a Riggy floats, also between the places for wide and for tall windows.
    pub fn spot(&self, name: &str, format: f32) -> Option<Spot> {
        let spot = |name: &str| {
            let node = self.marked::<Node3D>("Spots", name)?;
            Some(Spot {
                place: node.get_global_position(),
                light: light_at(&node),
            })
        };
        let wide = spot(name)?;
        let tall = spot(&format!("{name}_tall")).unwrap_or(wide);
        let part = tallness(format);
        Some(Spot {
            place: wide.place.lerp(tall.place, part),
            light: wide.light.towards(tall.light, part),
        })
    }
}

/// A place for a Riggy.
#[derive(Clone, Copy)]
pub struct Spot {
    pub place: Vector3,
    /// What the lamps of the room and everything they light up give there; dark if the room does not say.
    pub light: LightCube,
}

fn light_at(node: &Gd<Node3D>) -> LightCube {
    if !node.has_meta(LIGHT) {
        return LightCube::default();
    }
    let sides = node.get_meta(LIGHT).try_to_relaxed::<PackedColorArray>();
    let sides = sides.unwrap_or_default();
    LightCube(std::array::from_fn(|side| {
        sides
            .get(side)
            .map_or([0.0; 3], |light| [light.r, light.g, light.b])
    }))
}

/// How much a window of this format, width divided by height, is a tall one: 0 from 16:9 on, 1 up to 9:16.
fn tallness(format: f32) -> f32 {
    const WIDE: f32 = 16.0 / 9.0;
    ((WIDE / format).ln() / (WIDE * WIDE).ln()).clamp(0.0, 1.0)
}

/// The scene of the room, from its pack if it has one.
fn furnished_room() -> Result<Gd<Node3D>, String> {
    let room = start::room().ok_or("there is no room to show")?;
    if let Some(pack) = &room.pack {
        // The names of its resources are in a list of the same name as Riggy's own, which Godot then reads anew.
        let loaded = ProjectSettings::singleton()
            .load_resource_pack_ex(pack)
            .replace_files(true)
            .done();
        if !loaded {
            return Err(format!("cannot read the room {pack}"));
        }
    }
    let scene = try_load::<PackedScene>(&room.scene)
        .map_err(|err| format!("cannot open the room: {err}"))?;
    let room = scene.try_instantiate_as::<Node3D>();
    room.ok_or_else(|| "the room is empty".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_window_between_the_two_formats_gets_something_of_both_views() {
        assert_eq!(tallness(16.0 / 9.0), 0.0);
        assert_eq!(tallness(3.0), 0.0);
        assert!((tallness(1.0) - 0.5).abs() < 1e-6);
        assert!((tallness(9.0 / 16.0) - 1.0).abs() < 1e-6);
        assert_eq!(tallness(0.3), 1.0);
    }
}
