"""Makes the monitor of the rooms from the original model: `blender -b --factory-startup --python scripts/slim_display.py -- interactive_display_on.glb`.

The original (see `assets/rooms/display/CREDITS.md`) has 86,000 triangles, most of them in sockets, antennas and a housing that nobody sees on a wall. What is left looks along -x like the walls of a room, with the middle of its picture at the origin and z upwards.
"""
import math
import sys
from pathlib import Path

import bmesh
import bpy
from mathutils import Matrix, Vector

TARGET = Path(__file__).resolve().parent.parent / 'assets/rooms/display/display.glb'

PICTURE = 'Object_6'
# The front of the frame ends this far behind the origin of the original; the housing begins there.
BACK = -0.0254
# The parts at the front. A room gives each its material by its name.
FRAME = ['Object_4']
BUTTON = ['Object_8']
RING = ['Object_10']


def joined(names: list[str]) -> bmesh.types.BMesh:
    """Parts of the original in one shape, in the axes of the room."""
    shape = bmesh.new()
    for name in names:
        part = bpy.data.objects[name]
        mesh = part.data.copy()
        mesh.transform(part.matrix_world)
        shape.from_mesh(mesh)
    bmesh.ops.remove_doubles(shape, verts=shape.verts, dist=1e-5)
    return shape


def without_housing(shape: bmesh.types.BMesh) -> None:
    """Leaves the front of the frame and closes its back with one plate."""
    hidden = [face for face in shape.faces if min(vertex.co.x for vertex in face.verts) < BACK - 0.0005 or max(vertex.co.x for vertex in face.verts) < BACK + 0.0005]
    bmesh.ops.delete(shape, geom=hidden, context='FACES')
    ends = [(min(vertex.co[axis] for vertex in shape.verts), max(vertex.co[axis] for vertex in shape.verts)) for axis in (1, 2)]
    corners = [shape.verts.new((BACK, ends[0][side], ends[1][up])) for side, up in ((0, 0), (0, 1), (1, 1), (1, 0))]
    shape.faces.new(corners)


def without_sockets(shape: bmesh.types.BMesh, openings: list[bmesh.types.BMesh]) -> None:
    """Removes the three sockets in the rim and makes its flat front anew. `openings` are the things that stay visible in it."""
    front = max(vertex.co.x for vertex in shape.verts)
    flat = [face for face in shape.faces if face.normal.x > 0.99 and face.calc_center_median().x > front - 0.0005]
    bmesh.ops.delete(shape, geom=flat, context='FACES')
    # What stood in the holes has lost its connection to the frame.
    lost = [face for face in shape.faces if all(1.38 < vertex.co.y < 1.76 and -1.17 < vertex.co.z < -1.12 for vertex in face.verts)]
    bmesh.ops.delete(shape, geom=lost, context='FACES')
    edges = [edge for edge in shape.edges if edge.is_boundary and all(vertex.co.x > front - 0.0005 for vertex in edge.verts)]
    filled = bmesh.ops.triangle_fill(shape, edges=edges, use_beauty=True, use_dissolve=False, normal=(1, 0, 0))['geom']

    def is_open(face: bmesh.types.BMFace) -> bool:
        """Whether the middle of a face lies before the picture or the button."""
        middle = face.calc_center_median()
        for opening in openings:
            ends = [(min(vertex.co[axis] for vertex in opening.verts), max(vertex.co[axis] for vertex in opening.verts)) for axis in (1, 2)]
            if all(low < middle[axis] < high for axis, (low, high) in zip((1, 2), ends)):
                return True
        return False

    bmesh.ops.delete(shape, geom=[face for face in filled if isinstance(face, bmesh.types.BMFace) and is_open(face)], context='FACES')


def solid(name: str, shape: bmesh.types.BMesh, place: Matrix) -> bpy.types.Object:
    bmesh.ops.dissolve_limit(shape, angle_limit=math.radians(3), verts=shape.verts, edges=shape.edges)
    bmesh.ops.triangulate(shape, faces=shape.faces)
    shape.transform(place)
    mesh = bpy.data.meshes.new(name)
    shape.to_mesh(mesh)
    for layer in list(mesh.uv_layers):
        mesh.uv_layers.remove(layer)
    mesh.materials.clear()
    for face in mesh.polygons:
        face.material_index = 0
    mesh.validate()
    # The frame has large flat faces beside narrow slanted ones, over which soft shading would smear.
    mesh.shade_flat() if name == 'frame' else mesh.set_sharp_from_angle(angle=math.radians(35))
    made = bpy.data.objects.new(name, mesh)
    bpy.context.scene.collection.objects.link(made)
    print(name, len(mesh.polygons), 'triangles')
    return made


def main() -> None:
    bpy.ops.wm.read_factory_settings(use_empty=True)
    bpy.ops.import_scene.gltf(filepath=sys.argv[sys.argv.index('--') + 1])
    picture = joined([PICTURE])
    corners = [vertex.co for vertex in picture.verts]
    middle = sum(corners, Vector()) / len(corners)
    # The original looks along +x.
    place = Matrix.Rotation(math.pi, 4, 'Z') @ Matrix.Translation(-middle)
    frame = joined(FRAME)
    without_housing(frame)
    button, ring = joined(BUTTON), joined(RING)
    without_sockets(frame, [picture, ring])
    made = [
        solid('picture', picture, place),
        solid('frame', frame, place),
        solid('silver', button, place),
        solid('power_light', ring, place),
    ]
    bpy.ops.object.select_all(action='DESELECT')
    for part in made:
        part.select_set(True)
    TARGET.parent.mkdir(exist_ok=True)
    bpy.ops.export_scene.gltf(filepath=str(TARGET), use_selection=True, export_texcoords=False, export_materials='NONE', export_animations=False)


main()
