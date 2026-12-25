"""Puts the pieces of a layout together into one mesh that shows only what can be seen from inside the room."""
import itertools
from dataclasses import dataclass

import bmesh
import bpy
import numpy as np
from furniture import KIT_LAYER, LIGHT_LAYER, OWN, plain_material
from kit import HUNG, PARTS, Kit, Part
from layout import Layout, Screen
from mathutils import Matrix, Vector
from mathutils.bvhtree import BVHTree


@dataclass
class Monitor:
    """A monitor: a rectangle around `middle` that shows along `forward`."""
    name: str
    middle: Vector
    forward: Vector
    size: tuple[float, float]


def kit_monitor(name: str, mesh: bpy.types.Mesh, place: Matrix) -> Monitor:
    corners = [place @ vertex.co for vertex in mesh.vertices]
    forward = (place.to_3x3() @ mesh.polygons[0].normal).normalized()
    upwards = max((high - low for low, high in itertools.permutations(corners, 2)), key=lambda edge: edge.normalized().z).length
    sideways = max((Vector((*(high - low).xy, 0)).length for low, high in itertools.permutations(corners, 2)))
    return Monitor(name, sum(corners, Vector()) / len(corners), forward, (sideways, upwards))


def frame(screen: Screen) -> bpy.types.Mesh:
    """A flat box around a screen, with a slanted rim in front."""
    width, height = screen.size
    rim, depth = 0.05, 0.07
    # The outlines from the back to the picture: how far outside the picture, and how far behind it.
    outlines = [(rim, depth), (rim, 0.01), (rim - 0.012, -0.012), (0.012, -0.012), (0, 0)]
    shape = bmesh.new()
    rings = [
        [shape.verts.new((behind, side * (width / 2 + outside), up * (height / 2 + outside))) for side, up in ((1, -1), (-1, -1), (-1, 1), (1, 1))]
        for outside, behind in outlines
    ]
    for outer, inner in itertools.pairwise(rings):
        for corner in range(4):
            following = (corner + 1) % 4
            shape.faces.new((outer[corner], outer[following], inner[following], inner[corner]))
    shape.faces.new(rings[0][::-1])
    bmesh.ops.recalc_face_normals(shape, faces=shape.faces)
    mesh = bpy.data.meshes.new(f'frame_{screen.name}')
    shape.to_mesh(mesh)
    shape.free()
    # Each face covers a square: the material has no picture, and the light gets its places later.
    for layer in (KIT_LAYER, LIGHT_LAYER):
        places = mesh.uv_layers.new(name=layer).data
        for face in mesh.polygons:
            for corner, place in zip(face.loop_indices, ((0, 0), (1, 0), (1, 1), (0, 1))):
                places[corner].uv = (place[0] + 2 * face.index, place[1])
    mesh.materials.append(plain_material('frame'))
    return mesh


def is_see_through(material: bpy.types.Material) -> bool:
    return 'Alpha' in material.name or 'Glass' in material.name


def assembled(kit: Kit, layout: Layout) -> tuple[bpy.types.Object, list[Monitor]]:
    """All pieces as one object, and the monitors in the order in which Riggy uses them, the one for the settings last. They stay apart because their pictures change."""
    monitors = [
        Monitor(screen.name, screen.matrix.translation, (screen.matrix.to_3x3() @ Vector((-1, 0, 0))).normalized(), tuple(screen.size))
        for screen in layout.screens
    ]
    solids = [(frame(screen), screen.matrix) for screen in layout.screens]
    for piece in layout.pieces:
        if piece.piece in OWN:
            solids.append((OWN[piece.piece](kit), piece.matrix))
            continue
        names = iter(piece.screens)
        for part in PARTS.get(piece.piece, [Part(piece.piece)]):
            mesh, place = kit.mesh(part.piece), piece.matrix @ HUNG.get(piece.piece, Matrix()) @ part.place
            if part.is_screen:
                monitors.append(kit_monitor(next(names), mesh, place))
            else:
                solids.append((mesh, place))
    monitors.sort(key=lambda monitor: [*layout.monitors, layout.settings].index(monitor.name))

    placed = []
    for mesh, place in solids:
        solid = bpy.data.objects.new(mesh.name, mesh.copy())
        solid.data.uv_layers[0].name = KIT_LAYER
        solid.data.uv_layers[1].name = LIGHT_LAYER
        bpy.context.scene.collection.objects.link(solid)
        solid.matrix_world = place
        placed.append(solid)
    bpy.ops.object.select_all(action='DESELECT')
    for solid in placed:
        solid.select_set(True)
    bpy.context.view_layer.objects.active = placed[0]
    bpy.ops.object.join()
    room = bpy.context.view_layer.objects.active
    bpy.ops.object.transform_apply(location=True, rotation=True, scale=True)
    room.name = room.data.name = 'room'
    return room, monitors


def remove_hidden(room: bpy.types.Object, viewpoints: list[Vector]) -> None:
    """Removes what no viewpoint sees, above all the outer sides of the walls. Connected faces stay or go together."""
    mesh = room.data
    solid_slots = {slot for slot, material in enumerate(mesh.materials) if not is_see_through(material)}
    corners = [vertex.co for vertex in mesh.vertices]
    tree = BVHTree.FromPolygons(corners, [face.vertices for face in mesh.polygons if face.material_index in solid_slots])
    points = np.array(viewpoints)

    def is_seen(face: bmesh.types.BMFace) -> bool:
        middle = face.calc_center_median()
        samples = [middle, *(middle.lerp(vertex.co, 0.8) for vertex in face.verts)]
        in_front = (points - np.array(middle)) @ np.array(face.normal) > 0
        for sample in samples:
            start = sample + face.normal * 0.002
            for point in points[in_front]:
                way = Vector(point) - start
                if tree.ray_cast(start, way.normalized(), way.length)[0] is None:
                    return True
        return False

    shape = bmesh.new()
    shape.from_mesh(mesh)
    unvisited, hidden = set(shape.faces), []
    while unvisited:
        island, edge = set(), [unvisited.pop()]
        while edge:
            face = edge.pop()
            island.add(face)
            for neighbour in {other for side in face.edges for other in side.link_faces}:
                if neighbour in unvisited:
                    unvisited.remove(neighbour)
                    edge.append(neighbour)
        if not any(is_seen(face) for face in island):
            hidden.extend(island)
    print(f'{len(hidden)} of {len(shape.faces)} faces cannot be seen')
    bmesh.ops.delete(shape, geom=hidden, context='FACES')
    shape.to_mesh(mesh)
    shape.free()


def lay_out_light(room: bpy.types.Object, texels: int) -> None:
    """Texture coordinates for the baked light. The kit brings some for every piece; together, all pieces need places of their own, large ones for large faces."""
    room.data.uv_layers.active = room.data.uv_layers[LIGHT_LAYER]
    bpy.context.view_layer.objects.active = room
    bpy.ops.object.mode_set(mode='EDIT')
    bpy.ops.mesh.select_all(action='SELECT')
    bpy.ops.uv.average_islands_scale()
    bpy.ops.uv.pack_islands(rotate=True, rotate_method='CARDINAL', margin_method='FRACTION', margin=3 / texels, shape_method='CONCAVE')
    bpy.ops.object.mode_set(mode='OBJECT')


def split_by_material(room: bpy.types.Object) -> list[bpy.types.Object]:
    before = set(bpy.data.objects) - {room}
    bpy.ops.object.select_all(action='DESELECT')
    room.select_set(True)
    bpy.context.view_layer.objects.active = room
    bpy.ops.object.mode_set(mode='EDIT')
    bpy.ops.mesh.select_all(action='SELECT')
    bpy.ops.mesh.separate(type='MATERIAL')
    bpy.ops.object.mode_set(mode='OBJECT')
    parts = [part for part in bpy.data.objects if part not in before and part.type == 'MESH' and part.data.polygons]
    for part in parts:
        used = part.data.materials[part.data.polygons[0].material_index]
        part.name = part.data.name = used.name.removeprefix('kit_').removeprefix('HD_').removesuffix('_Norm').lower()
        part.data.materials.clear()
        part.data.materials.append(used)
    return parts
