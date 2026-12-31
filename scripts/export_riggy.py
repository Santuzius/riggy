"""Exports Riggy's model for Godot: `blender -b assets/avatars/riggy/riggy.blend --python scripts/export_riggy.py`.

Everything that moves becomes an object of its own that turns around its origin. The blend file stays as it is. Materials go along by name only, Godot has its own.
"""
from pathlib import Path

import bmesh
import bpy
import numpy as np
from mathutils import Matrix, Vector

TARGET = Path(__file__).resolve().parent.parent / 'godot/avatars/riggy/riggy.glb'
ROOT = 'riggy'


def corners(mesh: bpy.types.Mesh) -> np.ndarray:
    positions = np.empty(len(mesh.vertices) * 3, np.float32)
    mesh.vertices.foreach_get('co', positions)
    return positions.reshape(-1, 3)


def islands(mesh: bpy.types.Mesh) -> list[np.ndarray]:
    """The vertex indices of each connected piece. Vertices at the same place count as one, since seams split them."""
    _, places = np.unique(corners(mesh).round(4), axis=0, return_inverse=True)
    places = places.ravel()
    owners = np.arange(places.max() + 1)

    def owner(place: int) -> int:
        while owners[place] != place:
            owners[place] = owners[owners[place]]
            place = owners[place]
        return place

    for edge in mesh.edges:
        first, second = (owner(places[vertex]) for vertex in edge.vertices)
        owners[first] = second
    pieces = np.array([owner(place) for place in places])
    return [np.flatnonzero(pieces == piece) for piece in np.unique(pieces)]


def part(source: bpy.types.Object, name: str, vertices: np.ndarray) -> bpy.types.Object:
    """A copy of the object with only these vertices."""
    copy = source.copy()
    copy.data = source.data.copy()
    copy.name = copy.data.name = name
    bpy.context.scene.collection.objects.link(copy)
    kept = np.zeros(len(copy.data.vertices), bool)
    kept[vertices] = True
    cut = bmesh.new()
    cut.from_mesh(copy.data)
    bmesh.ops.delete(cut, geom=[vertex for vertex in cut.verts if not kept[vertex.index]], context='VERTS')
    cut.to_mesh(copy.data)
    cut.free()
    return copy


def split(name: str, part_name) -> list[bpy.types.Object]:
    """Replaces an object by parts. `part_name` names the part a piece belongs to, given the corners of the piece."""
    source = bpy.data.objects[name]
    positions = corners(source.data)
    groups = {}
    for piece in islands(source.data):
        groups.setdefault(part_name(positions[piece]), []).append(piece)
    parts = [part(source, new_name, np.concatenate(pieces)) for new_name, pieces in sorted(groups.items())]
    bpy.data.objects.remove(source)
    return parts


def side(piece: np.ndarray) -> str:
    """Riggy looks along -y, so its left is at positive x."""
    return 'left' if piece[:, 0].mean() > 0 else 'right'


def antenna_part(piece: np.ndarray) -> str:
    is_rod = piece[:, 2].max() > 0.5
    return f'antenna_{side(piece)}' if is_rod else 'antenna_mounts'


def turn_around(moved: bpy.types.Object, pivot: np.ndarray) -> None:
    """Moves the origin to `pivot`. The parts are neither turned nor scaled, so shifting is enough."""
    offset = Vector(pivot.tolist())
    moved.data.transform(Matrix.Translation(-offset))
    moved.location += offset


def attach(child: str, parent: str) -> None:
    child, parent = bpy.data.objects[child], bpy.data.objects[parent]
    place = child.matrix_world.copy()
    child.parent = parent
    child.matrix_parent_inverse.identity()
    child.matrix_basis = parent.matrix_world.inverted() @ place


def joined(handle: str) -> None:
    """Makes one object of all meshes below the empty object `handle`, since they move together. Empty objects below it stay: they mark places."""
    handle = bpy.data.objects[handle]
    meshes = [child for child in handle.children_recursive if child.type == 'MESH']
    for mesh in meshes:
        # Vertices keep their places in the space of the handle.
        mesh.data = mesh.data.copy()
        mesh.data.transform(handle.matrix_world.inverted() @ mesh.matrix_world)
        mesh.parent = handle
        mesh.matrix_parent_inverse.identity()
        mesh.matrix_basis.identity()
    bpy.context.view_layer.update()
    with bpy.context.temp_override(active_object=meshes[0], selected_editable_objects=meshes):
        bpy.ops.object.join()
    meshes[0].name = meshes[0].data.name = f'{handle.name}_parts'


for antenna in split('antennas', antenna_part):
    if antenna.name != 'antenna_mounts':
        positions = corners(antenna.data)
        turn_around(antenna, positions[positions[:, 2] < positions[:, 2].min() + 0.02].mean(0))
for wing in split('wings', lambda piece: f'wing_{side(piece)}'):
    positions = corners(wing.data)
    turn_around(wing, positions[positions[:, 1] > positions[:, 1].max() - 0.03].mean(0))
bpy.context.view_layer.update()

# The eyelids turn around the middle of the body, where their origin already is, and take their hinges along.
attach('hinge_upper', 'lid_upper')
attach('hinge_lower', 'lid_lower')

# The camera in the middle of its way. Godot moves it.
bpy.context.scene['focus'] = 0.5
for moving in ('camera_ring', 'camera_tube'):
    bpy.data.objects[moving].animation_data_clear()
bpy.data.objects['camera_ring'].rotation_euler.y = 0
bpy.context.view_layer.update()

# Give the focus scale its own material so Godot can colour it separately from the fixed index.
scale = bpy.data.objects['camera_scale'].material_slots[0]
scale.material = scale.material.copy()
scale.material.name = 'camera_scale'

for moving in ('camera_ring', 'camera_tube', 'camera_fixed'):
    joined(moving)
# Of each projector only the place is left from which its light comes.
for number in range(3):
    holder, source = (bpy.data.objects[f'{name}_{number}'] for name in ('projector', 'light_source'))
    attach(source.name, 'camera_ring')
    bpy.data.objects.remove(holder)
    source.name = f'projector_{number}'
    source.rotation_mode = 'XYZ'
    source.rotation_euler = (0, 0, 0)

for exported in bpy.data.objects:
    exported.select_set(exported.name == ROOT or exported in bpy.data.objects[ROOT].children_recursive)
bpy.ops.export_scene.gltf(
    filepath=str(TARGET),
    use_selection=True,
    export_materials='EXPORT',
    export_image_format='NONE',
    export_animations=False,
    export_yup=True,
)
for exported in bpy.context.selected_objects:
    print('PART', exported.name, [round(value, 3) for value in exported.matrix_world.translation])
