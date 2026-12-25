"""Furniture that the kit does not have, built from simple shapes and painted with the kit's own surfaces, so that it wears like the walls. Metres; like the walls of the kit it looks along -x, z points up."""
import math
from collections.abc import Callable
from dataclasses import dataclass
from typing import NamedTuple

import bmesh
import bpy
from kit import Kit
from mathutils import Matrix, Vector

KIT_LAYER, LIGHT_LAYER = 'UVMap', 'light'

type Bend = Callable[[Vector], Vector]


@dataclass
class Paint:
    """A plain place in a texture of the kit: its lower left corner and its size."""
    material: str
    corner: tuple[float, float] = (0, 0)
    size: tuple[float, float] = (1, 1)


WHITE = Paint('HD_Stuff_02_Norm', (0.035, 0.625), (0.145, 0.15))
RED = Paint('HD_Stuff_02_Norm', (0.236, 0.625), (0.05, 0.15))
METAL = Paint('frame')
LEATHER = Paint('leather')

# How much of the kit's textures a metre covers.
PER_METRE = 0.18


class Plain(NamedTuple):
    """A surface without a texture. `glow` is the colour in which it shines by itself."""
    color: tuple[float, float, float]
    metal: float
    roughness: float
    glow: tuple[float, float, float] = (0, 0, 0)


PLAIN = {
    'frame': Plain((0.03, 0.03, 0.033), 0.5, 0.4),
    'leather': Plain((0.13, 0.133, 0.145), 0.0, 0.45),
    'silver': Plain((0.42, 0.43, 0.45), 0.5, 0.35),
    'power_light': Plain((0.02, 0.02, 0.02), 0.0, 0.5, (0.3, 0.8, 1.0)),
}


def plain_material(name: str) -> bpy.types.Material:
    if made := bpy.data.materials.get(name):
        return made
    material = bpy.data.materials.new(name)
    plain = PLAIN[name]
    surface = material.node_tree.nodes['Principled BSDF']
    surface.inputs['Base Color'].default_value = (*plain.color, 1)
    surface.inputs['Metallic'].default_value = plain.metal
    surface.inputs['Roughness'].default_value = plain.roughness
    # Its glow is far too weak to light the room.
    surface.inputs['Emission Color'].default_value = (0, 0, 0, 1)
    return material


class Furniture:
    """Collects painted shapes in one mesh."""

    def __init__(self, kit: Kit, name: str):
        self.kit, self.name = kit, name
        self.shape = bmesh.new()
        self.places = self.shape.loops.layers.uv.new(KIT_LAYER)
        self.materials = []

    def slot(self, paint: Paint) -> int:
        if paint.material not in self.materials:
            self.materials.append(paint.material)
        return self.materials.index(paint.material)

    def loft(self, rings: list[list[Vector]], paint: Paint, *, is_hoop: bool = False) -> None:
        """A closed skin over rings of points. A ring of one point closes an end, and a hoop has no ends."""
        made = [[self.shape.verts.new(point) for point in ring] for ring in rings]
        faces = []
        for lower, upper in zip(made, made[1:] + made[:1] * is_hoop):
            count = max(len(lower), len(upper))
            for number in range(count):
                corners = [lower[number % len(lower)], lower[(number + 1) % len(lower)], upper[(number + 1) % len(upper)], upper[number % len(upper)]]
                corners = list(dict.fromkeys(corners))
                faces.append(self.shape.faces.new(corners))
        for end in (made[0], made[-1]):
            if len(end) > 1 and not is_hoop:
                faces.append(self.shape.faces.new(end))
        bmesh.ops.recalc_face_normals(self.shape, faces=faces)
        slot = self.slot(paint)
        for face in faces:
            face.smooth, face.material_index = True, slot
            # The texture falls on each face from the side it looks to.
            across, up = max(((1, 2), (0, 2), (0, 1)), key=lambda axes: abs(face.normal[3 - sum(axes)]))
            for axis, side in enumerate((across, up)):
                # Whole faces start again at the other end of the place, and none runs across its edge.
                places = [loop.vert.co[side] * PER_METRE for loop in face.loops]
                shift = max(min(places) // paint.size[axis] * paint.size[axis], max(places) - paint.size[axis])
                for loop, place in zip(face.loops, places):
                    loop[self.places].uv[axis] = paint.corner[axis] + place - shift

    def pad(self, size: tuple[float, float], thickness: float, paint: Paint, bend: Bend, *, dome: float = 0.0, rim: float = 0.4, squareness: float = 5) -> None:
        """A cushion or shell: a rounded rectangle with soft rims. It is made lying flat, x across, y up and z towards the front, and `bend` puts it into place."""
        def outline(squareness: float) -> list[tuple[float, float]]:
            turns = [math.tau * (number + 0.5) / 28 for number in range(28)]
            return [tuple(math.copysign(abs(part) ** (2 / squareness), part) * side / 2 for part, side in ((math.cos(turn), size[0]), (math.sin(turn), size[1]))) for turn in turns]

        soft = thickness * rim
        # From the middle of the back around the rim to the middle of the front: how far inside the outline, and how high.
        rings = [(soft * 2.2, 0.0), (soft * 0.9, 0.0), (soft * 0.25, soft * 0.3), (0, soft), (0, thickness - soft), (soft * 0.25, thickness - soft * 0.3), (soft, thickness)]
        skin = [[Vector((0, 0, 0))]]
        for inside, height in rings:
            shrink = [1 - 2 * inside / side for side in size]
            skin.append([Vector((x * shrink[0], y * shrink[1], height)) for x, y in outline(squareness)])
        for part in (0.84, 0.66, 0.46, 0.24):
            shrink = [(1 - 2 * soft / side) * part for side in size]
            # Rounder towards the middle, so that light glides over it.
            skin.append([Vector((x * shrink[0], y * shrink[1], thickness + dome * (1 - part**2))) for x, y in outline(2 + (squareness - 2) * part)])
        skin.append([Vector((0, 0, thickness + dome))])
        self.loft([[bend(point) for point in ring] for ring in skin], paint)

    def bar(self, path: list[tuple[float, float, float]], width: float, height: float, paint: Paint, *, taper: float = 1.0, side: Vector = Vector((0, 1, 0))) -> None:
        """A flat bar with slanted edges along a path. `side` says where its width goes."""
        points = [Vector(point) for point in path]
        rings = []
        for number, point in enumerate(points):
            along = (points[min(number + 1, len(points) - 1)] - points[max(number - 1, 0)]).normalized()
            up = along.cross(side).normalized()
            across = up.cross(along).normalized()
            size = 1 + (taper - 1) * number / (len(points) - 1)
            wide, high, edge = width / 2 * size, height / 2 * size, min(width, height) * 0.25 * size
            corners = [(wide, high - edge), (wide - edge, high), (edge - wide, high), (-wide, high - edge), (-wide, edge - high), (edge - wide, -high), (wide - edge, -high), (wide, edge - high)]
            rings.append([point + across * a + up * b for a, b in corners])
        self.loft(rings, paint)

    def turned(self, profile: list[tuple[float, float]], paint: Paint, middle: Vector = Vector((0, 0, 0)), *, is_hoop: bool = False) -> None:
        """A shape from the lathe: radius and height from one end to the other, or around a hoop."""
        points = 20
        rings = [[middle + Vector((radius * math.cos(math.tau * n / points), radius * math.sin(math.tau * n / points), height)) for n in range(points)] for radius, height in profile]
        self.loft(rings, paint, is_hoop=is_hoop)

    def mesh(self) -> bpy.types.Mesh:
        mesh = bpy.data.meshes.new(self.name)
        self.shape.to_mesh(mesh)
        self.shape.free()
        for name in self.materials:
            mesh.materials.append(plain_material(name) if name in PLAIN else self.kit.material(name))
        # Soft surfaces, but clear edges.
        mesh.set_sharp_from_angle(angle=math.radians(50))
        lay_out(mesh)
        return mesh


def lay_out(mesh: bpy.types.Mesh) -> None:
    """Places for the baked light, which later get their final size together with those of the room."""
    mesh.uv_layers.active = mesh.uv_layers.new(name=LIGHT_LAYER)
    solid = bpy.data.objects.new('laid_out', mesh)
    bpy.context.scene.collection.objects.link(solid)
    bpy.ops.object.select_all(action='DESELECT')
    solid.select_set(True)
    bpy.context.view_layer.objects.active = solid
    bpy.ops.object.mode_set(mode='EDIT')
    bpy.ops.mesh.select_all(action='SELECT')
    bpy.ops.uv.smart_project(angle_limit=math.radians(70), island_margin=0.01)
    bpy.ops.object.mode_set(mode='OBJECT')
    bpy.data.objects.remove(solid)


# How much higher the seat is than that of a chair for a desk.
RAISED = 0.15


def chair(kit: Kit) -> bpy.types.Mesh:
    """A high swivel chair for a console at which one also stands: white shells, dark cushions, a red stripe down its back and a ring for the feet."""
    made = Furniture(kit, 'chair')
    lean = Matrix.Rotation(math.radians(13), 3, 'Y')
    foot_of_back = Vector((0.2, 0, 0.6))

    def on_back(up: float, front: float) -> Bend:
        """Onto the curved back, `up` metres along it and `front` metres before its shell."""
        def bend(point: Vector) -> Vector:
            across, height, outwards = point.x, point.y + up, point.z + front
            across *= 1.04 - 0.3 * height
            outwards += 1.0 * across**2 + 0.12 * (height - 0.3) ** 2
            return foot_of_back + lean @ Vector((-outwards, -across, height))
        return bend

    def on_seat(ahead: float, above: float) -> Bend:
        """Onto the seat, `ahead` metres before its middle; its front edge falls away."""
        def bend(point: Vector) -> Vector:
            across, along, height = point.x, point.y + ahead, point.z + above
            height += 0.5 * across**2 - 1.4 * max(along - 0.1, 0) ** 2 + 0.05 * along
            return Vector((-along, across, 0.52 + height))
        return bend

    # The back: shell, stripe, three cushions and a headrest.
    made.pad((0.54, 0.7), 0.055, WHITE, on_back(0.31, -0.055), rim=0.45, squareness=4)
    made.pad((0.075, 0.27), 0.02, RED, lambda point: on_back(0.47, -0.05)(Vector((point.x, point.y, -point.z))), squareness=9)
    for up, width, height in ((0.115, 0.45, 0.2), (0.325, 0.45, 0.2), (0.52, 0.42, 0.17)):
        made.pad((width, height), 0.055, LEATHER, on_back(up, -0.004), dome=0.012)
    made.pad((0.3, 0.13), 0.07, LEATHER, on_back(0.75, -0.02), dome=0.01, squareness=4)
    for side in (-0.07, 0.07):
        top, bottom = (on_back(up, -0.02)(Vector((side, 0, 0))) for up in (0.74, 0.6))
        made.bar([bottom, top], 0.018, 0.012, METAL)

    # The seat: shell and two cushions.
    made.pad((0.56, 0.54), 0.06, WHITE, on_seat(0.0, -0.055), rim=0.45, squareness=4)
    made.pad((0.48, 0.27), 0.08, LEATHER, on_seat(-0.105, 0), dome=0.012)
    made.pad((0.48, 0.2), 0.08, LEATHER, on_seat(0.135, 0), dome=0.012)

    # What carries the back and the arms.
    made.bar([(0.02, 0, 0.44), (0.19, 0, 0.44), (0.255, 0, 0.462), (0.282, 0, 0.53), (0.292, 0, 0.66), (0.325, 0, 0.8), (0.342, 0, 0.88)], 0.1, 0.035, METAL)
    for side in (-1, 1):
        made.bar([(0.03, side * 0.2, 0.47), (0.03, side * 0.29, 0.475), (0.035, side * 0.325, 0.52), (0.045, side * 0.33, 0.7), (0.045, side * 0.33, 0.755)], 0.055, 0.026, METAL, side=Vector((1, 0, 0)))
        made.pad((0.075, 0.33), 0.035, LEATHER, lambda point, side=side: Vector((0.01 - point.y, side * 0.33 + point.x, 0.75 + point.z)), dome=0.004)

    for corner in made.shape.verts:
        corner.co.z += RAISED

    # Column, ring for the feet and star.
    top = RAISED + 0.45
    made.turned([(0.085, top), (0.085, top - 0.025), (0.045, top - 0.045), (0.032, top - 0.05), (0.032, 0.4), (0.052, 0.395), (0.052, 0.12), (0.075, 0.105), (0.085, 0.07), (0.07, 0.05)], METAL)
    made.turned([(0.23 + 0.014 * math.cos(turn), 0.33 + 0.014 * math.sin(turn)) for turn in (math.tau * part / 8 for part in range(8))], METAL, is_hoop=True)
    for spoke in range(3):
        turn = Matrix.Rotation(math.tau * spoke / 3 + 0.9, 3, 'Z')
        made.bar([turn @ Vector((0.04, 0, 0.33)), turn @ Vector((0.225, 0, 0.33))], 0.03, 0.014, METAL, side=turn @ Vector((0, 1, 0)))
    for arm in range(5):
        turn = Matrix.Rotation(math.tau * arm / 5 + 0.3, 3, 'Z')
        path = [turn @ Vector(point) for point in ((0.05, 0, 0.088), (0.2, 0, 0.075), (0.35, 0, 0.05))]
        made.bar(path, 0.075, 0.04, WHITE, taper=0.6, side=turn @ Vector((0, 1, 0)))
        made.turned([(0.024, 0.045), (0.032, 0.03), (0.032, 0.004), (0.028, 0)], METAL, turn @ Vector((0.335, 0, 0)))
    return made.mesh()


# What a layout can name besides the pieces of the kit.
OWN = {'Chair': chair}
