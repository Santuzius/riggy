"""Reads the pieces and materials of the "Sci-fi Starter Kit" into Blender.

The kit was made for Unity: every piece has its own origin at a corner of the grid, z points up and a wall looks along -x. Blender uses the same axes, so a piece is placed by a shift and a turn around z.
"""
import math
import re
from dataclasses import dataclass, field
from pathlib import Path

import bpy
from mathutils import Matrix

# Blender's importer turns glTF's y upwards into z upwards. The pieces have z upwards already, so this turns them back.
UPRIGHT = Matrix(((1, 0, 0, 0), (0, 0, 1, 0), (0, -1, 0, 0), (0, 0, 0, 1)))

UPSIDE_DOWN = Matrix.Rotation(math.pi, 4, 'Y')
# Pieces that lie in the kit in another way than they hang in a room.
HUNG = {
    'Roof_Squared_01_6x6': UPSIDE_DOWN,
    'Roof_Squared_02_6x6': UPSIDE_DOWN,
    'Roof_Glass_01_6x6': Matrix(((0, 0, -1, 0), (0, 1, 0, 0), (1, 0, 0, 0), (0, 0, 0, 1))),
}


@dataclass
class Part:
    """A piece that belongs to another one, for example the glass of a window."""
    piece: str
    place: Matrix = field(default_factory=Matrix)
    is_screen: bool = False


# The kit's own scene puts these together. Monitors are listed from left to right.
PARTS = {
    'Wall_Console_01_Large': [
        Part('Wall_Console_01_LargeHD_Stuff_02_Norm'),
        Part('Wall_Console_01_Large', is_screen=True),
        Part('Wall_Console_01_LargeHUD_Screen_02', is_screen=True),
        Part('Wall_Console_01_LargeHUD_Screen_01', is_screen=True),
    ],
    'Wall_Console_01_Half': [
        Part('Wall_Console_01_HalfHD_Stuff_02_Norm'),
        Part('Wall_Console_01_Half', is_screen=True),
    ],
    'Porthole_01_Long': [
        Part('Porthole_01_Long'),
        Part('Porthole_01_LongGlass', Matrix.Translation((2, -3, 2))),
    ],
    'Roof_Glass_01_6x6': [
        Part('Roof_Glass_01_6x6'),
        Part('Roof_Glass_01_6x6Glass', Matrix.Translation((0.25, 0, 0))),
    ],
    'Crate_01': [
        Part('Crate_01'),
        Part('Crate_01HD_Stuff_02_Norm', Matrix.Translation((0, 0, 0.5))),
    ],
}


class Kit:
    def __init__(self, folder: Path):
        self.folder = folder / 'Creepy_Cat/Sci-Fi_Starter_Kit'
        self.pieces = {path.stem: path for path in self.folder.glob('Meshes/*/*.glb')}
        self.materials = {path.stem: path for path in self.folder.glob('Materials/**/*.tres')}
        self.meshes = {}

    def mesh(self, name: str) -> bpy.types.Mesh:
        """The mesh of a piece, with the axes of the kit and the materials of this module."""
        if name not in self.meshes:
            before = set(bpy.data.objects)
            bpy.ops.import_scene.gltf(filepath=str(self.pieces[name]))
            imported = [new for new in bpy.data.objects if new not in before]
            solid = next(new for new in imported if new.type == 'MESH')
            mesh = solid.data
            mesh.transform(UPRIGHT)
            mesh.name = name
            for slot, material in enumerate(mesh.materials):
                mesh.materials[slot] = self.material(material.name.split('.')[0])
            for new in imported:
                bpy.data.objects.remove(new)
            self.meshes[name] = mesh
        return self.meshes[name]

    def settings(self, name: str) -> dict[str, str]:
        """The settings of one of the kit's Godot materials, textures as file names."""
        text = self.materials[name].read_text(encoding='utf8')
        textures = {key: path for path, key in re.findall(r'\[ext_resource [^\]]*path="res://([^"]+)" id="([^"]+)"', text)}
        settings = dict(re.findall(r'(\w+) = (ExtResource\("[^"]+"\)|Color\([^)]*\)|\S+)', text.split('[resource]')[1]))
        for key, value in settings.items():
            if reference := re.match(r'ExtResource\("([^"]+)"\)', value):
                settings[key] = textures[reference[1]]
        return settings

    def image(self, path: str, *, is_color: bool) -> bpy.types.Image:
        image = bpy.data.images.load(str(self.folder.parent.parent / path), check_existing=True)
        image.colorspace_settings.name = 'sRGB' if is_color else 'Non-Color'
        image.alpha_mode = 'CHANNEL_PACKED'
        return image

    def material(self, name: str) -> bpy.types.Material:
        """Blender's version of a material of the kit."""
        if made := bpy.data.materials.get(f'kit_{name}'):
            return made
        material = bpy.data.materials.new(f'kit_{name}')
        settings = self.settings(name)
        nodes, links = material.node_tree.nodes, material.node_tree.links
        surface = nodes['Principled BSDF']

        def texture(key: str, *, is_color: bool = False) -> bpy.types.Node:
            node = nodes.new('ShaderNodeTexImage')
            node.image = self.image(settings[key], is_color=is_color)
            return node

        color = [float(part) for part in re.findall(r'[\d.]+', settings.get('albedo_color', '1 1 1 1'))]
        if 'albedo_texture' in settings:
            albedo = texture('albedo_texture', is_color=True)
            tint = nodes.new('ShaderNodeVectorMath')
            tint.operation = 'MULTIPLY'
            tint.inputs[1].default_value = color[:3]
            links.new(albedo.outputs['Color'], tint.inputs[0])
            links.new(tint.outputs[0], surface.inputs['Base Color'])
            if settings.get('transparency', '0') != '0':
                links.new(albedo.outputs['Alpha'], surface.inputs['Alpha'])
        else:
            surface.inputs['Base Color'].default_value = (*color[:3], 1)
        if 'metallic_texture' in settings:
            metal = texture('metallic_texture')
            split = nodes.new('ShaderNodeSeparateColor')
            links.new(metal.outputs['Color'], split.inputs[0])
            links.new(split.outputs[0], surface.inputs['Metallic'])
            links.new(metal.outputs['Alpha'], surface.inputs['Roughness'])
        if 'normal_texture' in settings:
            relief = nodes.new('ShaderNodeNormalMap')
            links.new(texture('normal_texture').outputs['Color'], relief.inputs['Color'])
            links.new(relief.outputs[0], surface.inputs['Normal'])
        if 'emission_texture' in settings:
            links.new(texture('emission_texture', is_color=True).outputs['Color'], surface.inputs['Emission Color'])
            surface.inputs['Emission Strength'].default_value = 1
        else:
            surface.inputs['Emission Color'].default_value = (0, 0, 0, 1)
        return material
