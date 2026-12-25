"""The monitors that do not belong to the kit, made from the model in `assets/rooms/display`."""
import math
from pathlib import Path

import bpy
from furniture import KIT_LAYER, lay_out, plain_material

SOURCE = Path(__file__).resolve().parents[2] / 'assets/rooms/display/display.glb'

# How far the picture reaches under the rim, so that no gap shows between them.
OVERLAP = 0.004


def loaded() -> dict[str, bpy.types.Mesh]:
    """The parts of the model by name."""
    before = set(bpy.data.objects)
    bpy.ops.import_scene.gltf(filepath=str(SOURCE))
    parts = {}
    for part in [new for new in bpy.data.objects if new not in before]:
        if part.type == 'MESH':
            part.data.transform(part.matrix_world)
            parts[part.name.split('.')[0]] = part.data
        bpy.data.objects.remove(part)
    return parts


def display(name: str, size: tuple[float, float]) -> bpy.types.Mesh:
    """A display around a picture of this size, with the picture's middle at the origin. Only the straight parts of the frame get longer: everything beside the middle moves as a whole, so rim and button keep their shape."""
    parts = loaded()
    corners = [vertex.co for vertex in parts.pop('picture').vertices]
    original = [max(corner[axis] for corner in corners) - min(corner[axis] for corner in corners) for axis in (1, 2)]
    scale = min(wanted / width for wanted, width in zip(size, original))
    longer = [(wanted - width * scale) / 2 for wanted, width in zip(size, original)]
    solids = []
    for part, mesh in parts.items():
        for vertex in mesh.vertices:
            vertex.co *= scale
            for axis, shift in zip((1, 2), longer):
                # The button sits in the middle and stays there.
                if abs(vertex.co[axis]) > 0.1 * scale:
                    vertex.co[axis] += math.copysign(shift, vertex.co[axis])
        mesh.materials.clear()
        mesh.materials.append(plain_material(part))
        mesh.uv_layers.new(name=KIT_LAYER)
        lay_out(mesh)
        solids.append(bpy.data.objects.new(part, mesh))
        bpy.context.scene.collection.objects.link(solids[-1])
    bpy.ops.object.select_all(action='DESELECT')
    for solid in solids:
        solid.select_set(True)
    bpy.context.view_layer.objects.active = solids[0]
    bpy.ops.object.join()
    whole = solids[0].data
    bpy.data.objects.remove(solids[0])
    # What is left over would keep its name from the parts of the finished room.
    for mesh in parts.values():
        if mesh != whole:
            bpy.data.meshes.remove(mesh)
    whole.name = name
    return whole
