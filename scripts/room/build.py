"""Builds a room from the kit: `blender -b --factory-startup --python scripts/room/build.py -- KIT LAYOUT TARGET [--draft]`. Called by `scripts/build-room.sh`."""
import argparse
import hashlib
import itertools
import sys
from pathlib import Path

import bpy
import numpy as np
from mathutils import Vector

sys.path.insert(0, str(Path(__file__).parent))
import light
import model
import project
from kit import Kit
from layout import Layout, read_layout

# What the lamps in the kit's textures add to the baked light, compared with their brightness in the picture. The monitors add nothing, since they are only on now and then.
LAMP_STRENGTH = 8.0


def viewpoints() -> list[Vector]:
    """Places all over the room from which something could be seen."""
    return [Vector(place) for place in itertools.product((-0.7, 0.3, 2, 4, 5.7), (-0.4, -2.5, -4.5, -6.5, -8.5, -10.5, -11.7), (0.5, 1.8, 3.6))]


def shape_key(room: bpy.types.Object, layout: Layout, texels: int, samples: int) -> str:
    """Names everything that the baked light depends on."""
    mesh = room.data
    corners, places = np.empty(len(mesh.vertices) * 3, np.float32), np.empty(len(mesh.loops) * 2, np.float32)
    mesh.vertices.foreach_get('co', corners)
    mesh.uv_layers[model.LIGHT_LAYER].uv.foreach_get('vector', places)
    rest = repr((layout.lamps, texels, samples, LAMP_STRENGTH))
    return hashlib.sha256(corners.tobytes() + places.tobytes() + rest.encode()).hexdigest()


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument('kit', type=Path, help='the unpacked kit')
    parser.add_argument('layout', type=Path)
    parser.add_argument('target', type=Path)
    parser.add_argument('--draft', action='store_true', help='small and noisy light, for trying out a layout')
    parser.add_argument('--gpu', action='store_true', help='bake on an NVIDIA graphics card')
    options = parser.parse_args(sys.argv[sys.argv.index('--') + 1:])
    texels, samples = (1024, 48) if options.draft else (2048, 128)

    bpy.ops.wm.read_factory_settings(use_empty=True)
    layout, kit = read_layout(options.layout), Kit(options.kit)
    room, monitors = model.assembled(kit, layout)
    model.remove_hidden(room, viewpoints())
    model.lay_out_light(room, texels)

    for material in room.data.materials:
        surface = material.node_tree.nodes['Principled BSDF']
        if surface.inputs['Emission Color'].is_linked:
            surface.inputs['Emission Strength'].default_value = LAMP_STRENGTH
    light.hang_up(layout.lamps)
    if options.gpu:
        light.use_graphics_card()
    light_at_spots = light.probed([Vector(spot.at) for spot in layout.spots])
    for spot, sides in zip(layout.spots, light_at_spots):
        print('light at', spot.name, sides.round(3).tolist())
    # Cameras, spots and materials of Godot change without a new bake.
    shapes, kept = shape_key(room, layout, texels, samples), options.target / 'light.npz'
    if kept.exists() and (stored := np.load(kept))['key'] == shapes:
        print('the light is the same as before')
        received = stored['light']
    else:
        received = light.baked(room, texels, samples)
        np.savez(kept, key=shapes, light=received)

    target = project.Project(options.target, options.layout.stem)
    light.save_layers(light.as_lightmap(received), target.files / 'light.exr')
    parts = model.split_by_material(room)
    target.model(kit, parts)
    target.light(parts)
    target.scene(parts, layout, monitors, light_at_spots)
    print('triangles', sum(len(polygon.vertices) - 2 for part in parts for polygon in part.data.polygons), 'parts', len(parts))


main()
