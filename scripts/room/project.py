"""Writes the finished room as a small Godot project of its own, which Godot then turns into one pack."""
import itertools
import math
import re
import shutil
from pathlib import Path

import bpy
import numpy as np
from furniture import PLAIN
from kit import Kit
from layout import Lamp, Layout
from mathutils import Matrix, Vector
from model import Monitor

# How bright the lamps of the consoles and the ceiling shine in Godot; 1 is the brightness of white paper in full light.
GLOW = 3.0
# Metal only shows reflections, and baked light has none. Half metal keeps the look and shows the light.
METAL = 0.5
# Blender's axes in Godot's: up is y, and towards the viewer is z.
AXES = Matrix(((1, 0, 0), (0, 0, 1), (0, -1, 0)))
# Riggy is on a layer of its own, so its lamps leave the baked room alone.
RIGGY_LAYER = 2

# Materials with many small lamps.
BLINKING = {'HD_Stuff_02_Norm', 'HD_Stuff_04_Norm'}
SHADERS = Path(__file__).resolve().parent

PROJECT = '''config_version=5

[application]

config/name="Room"
run/main_scene="res://{scene}"

[rendering]

renderer/rendering_method="mobile"
'''
PRESET = '''[preset.0]
name="Linux"
platform="Linux"
runnable=true
export_filter="scenes"
export_files=PackedStringArray("res://{scene}")
include_filter=""
exclude_filter=""
[preset.0.options]
binary_format/architecture="x86_64"
binary_format/embed_pck=false
texture_format/s3tc_bptc=true
texture_format/etc2_astc=false
'''
TEXTURE = '''[remap]

importer="texture"
type="CompressedTexture2D"

[params]

compress/mode=2
compress/high_quality={fine}
compress/normal_map={relief}
mipmaps/generate=true
process/fix_alpha_border=false
detect_3d/compress_to=0
'''
LAYERS = '''[remap]

importer="2d_array_texture"
type="CompressedTexture2DArray"

[params]

compress/mode=2
compress/channel_pack=1
mipmaps/generate=false
slices/horizontal=1
slices/vertical=4
'''
MODEL = '''[remap]

importer="scene"
type="PackedScene"

[params]

meshes/ensure_tangents=true
meshes/generate_lods=false
meshes/create_shadow_meshes=false
meshes/light_baking=1
animation/import=false
materials/extract=0
_subresources={{
"materials": {{
{materials}
}}
}}
'''


def flag(value: bool) -> str:
    return 'true' if value else 'false'


def numbers(*values: float) -> str:
    return ', '.join(f'{value:.5g}' for value in values)


def placed(at: Vector, forward: Vector) -> str:
    """The place of something in Godot that looks along `forward`; cameras and lamps look along -z there."""
    back = -(AXES @ Vector(forward)).normalized()
    right = Vector((0, 1, 0)).cross(back)
    right = right.normalized() if right.length > 1e-4 else Vector((1, 0, 0))
    up = back.cross(right)
    axes = [part for row in zip(right, up, back) for part in row]
    return f'Transform3D({numbers(*axes, *(AXES @ Vector(at)))})'


def numbered_lamps(source: bpy.types.Image, texels: int) -> bpy.types.Image:
    """The glow of a material, with a random number for every lamp in the alpha channel, so that a shader can switch each one by itself."""
    image = source.copy()
    image.scale(texels, texels)
    values = np.empty(texels * texels * 4, np.float32)
    image.pixels.foreach_get(values)
    bpy.data.images.remove(image)
    values = values.reshape(texels, texels, 4)
    lit = values[:, :, :3].max(-1) > 0.08
    # Each lit texel takes over the highest number beside it until every lamp has only one.
    numbers = np.where(lit, np.arange(1, texels * texels + 1).reshape(texels, texels), 0)
    while True:
        spread = numbers.copy()
        for axis, step in itertools.product((0, 1), (1, -1)):
            spread = np.maximum(spread, np.roll(numbers, step, axis))
        spread = np.where(lit, spread, 0)
        if (spread == numbers).all():
            break
        numbers = spread
    lamps, places = np.unique(numbers, return_inverse=True)
    chances = np.random.default_rng(7).uniform(0.1, 1, len(lamps)).astype(np.float32)
    chances[0] = 0
    chance = chances[places].reshape(texels, texels)
    # The dark texels beside a lamp get its number too, since the compressed texture blurs its edge.
    for _ in range(4):
        for axis, step in itertools.product((0, 1), (1, -1)):
            chance = np.where(chance == 0, np.roll(chance, step, axis), chance)
    values[:, :, 3] = np.where(chance == 0, 1, chance)
    numbered = bpy.data.images.new('lamps', texels, texels, alpha=True)
    numbered.alpha_mode = 'CHANNEL_PACKED'
    numbered.pixels.foreach_set(values.ravel())
    return numbered


def save_picture(source: bpy.types.Image, target: Path, texels: int) -> None:
    """Saves a picture as PNG, at most `texels` wide. The source stays as it is."""
    # The copy of a picture that was made here would be empty.
    image = source if source.source == 'GENERATED' else source.copy()
    if image.size[0] > texels:
        image.scale(texels, texels)
    image.file_format = 'PNG'
    image.filepath_raw = str(target)
    image.save()
    bpy.data.images.remove(image)


def extent(parts: list[bpy.types.Object]) -> tuple[Vector, Vector]:
    """The lowest and the highest corner of a box around everything, in Godot's axes."""
    corners = [AXES @ (part.matrix_world @ Vector(corner)) for part in parts for corner in part.bound_box]
    return Vector(map(min, zip(*corners))), Vector(map(max, zip(*corners)))


class Project:
    def __init__(self, folder: Path, room: str):
        self.folder = folder
        # Inside the pack, so that several rooms can be loaded together.
        self.base = f'rooms/{room}'
        self.files = folder / self.base
        self.files.mkdir(parents=True, exist_ok=True)
        self.resources = []

    def resource(self, kind: str, name: str) -> str:
        """Names a file for the scene."""
        self.resources.append(f'[ext_resource type="{kind}" path="res://{self.base}/{name}" id="{name}"]')
        return f'ExtResource("{name}")'

    def texture(self, source: bpy.types.Image, name: str, texels: int, *, is_relief: bool = False, fine: bool = False) -> str:
        target = self.files / f'{name}.png'
        if not target.exists():
            save_picture(source, target, texels)
            (self.files / f'{name}.png.import').write_text(TEXTURE.format(fine=flag(fine), relief=1 if is_relief else 2))
        return target.name

    def surface_texture(self, kit: Kit, settings: dict[str, str], name: str) -> str:
        """Shade, roughness and metal in one picture, as Godot's ORM material reads them."""
        if not (self.files / f'{name}.png').exists():
            texels = 1024

            def channels(key: str) -> np.ndarray:
                image = kit.image(settings[key], is_color=False).copy()
                image.scale(texels, texels)
                values = np.empty(texels * texels * 4, np.float32)
                image.pixels.foreach_get(values)
                bpy.data.images.remove(image)
                return values.reshape(-1, 4)

            metal, shade = channels('metallic_texture'), channels('ao_texture')
            packed = np.column_stack([shade[:, 1], metal[:, 3], metal[:, 0] * METAL, np.ones(len(metal), np.float32)])
            image = bpy.data.images.new(name, texels, texels, is_data=True)
            image.pixels.foreach_set(packed.astype(np.float32).ravel())
            self.texture(image, name, texels)
        return f'{name}.png'

    def material(self, kit: Kit, name: str) -> str:
        """Godot's version of a material of the kit."""
        file, short = name.lower(), name.removesuffix('_Norm').lower()
        if name in BLINKING:
            return self.blinking_material(kit, name, file, short)
        if name in PLAIN:
            plain = PLAIN[name]
            lines = [f'albedo_color = Color({numbers(*plain.color)}, 1)', f'metallic = {plain.metal}', f'roughness = {plain.roughness}']
            if any(plain.glow):
                lines += ['emission_enabled = true', f'emission = Color({numbers(*plain.glow)}, 1)']
            return self.write_material(file, 'StandardMaterial3D', [], lines)
        settings, textures, lines = kit.settings(name), [], []

        def use(setting: str, picture: str) -> None:
            textures.append(picture)
            lines.append(f'{setting} = ExtResource("{picture}")')

        lines.append(f"albedo_color = {settings['albedo_color']}")
        if 'albedo_texture' in settings:
            use('albedo_texture', self.texture(kit.image(settings['albedo_texture'], is_color=True), f'{short}_color', 2048, fine=True))
        if 'normal_texture' in settings:
            lines.append('normal_enabled = true')
            use('normal_texture', self.texture(kit.image(settings['normal_texture'], is_color=False), f'{short}_relief', 2048, is_relief=True))
        if 'emission_texture' in settings:
            lines += ['emission_enabled = true', f'emission_energy_multiplier = {GLOW}']
            use('emission_texture', self.texture(kit.image(settings['emission_texture'], is_color=True), f'{short}_glow', 1024))
        if 'metallic_texture' in settings:
            use('orm_texture', self.surface_texture(kit, settings, f'{short}_surface'))
        if 'Alpha' in name:
            # Grids: hard edges, smoothed by the window's anti-aliasing.
            lines += ['transparency = 2', 'alpha_scissor_threshold = 0.5', 'alpha_antialiasing_mode = 1', 'cull_mode = 2']
        elif 'Glass' in name:
            # Hardly there: the kit's glass catches so much light that no star would shine through.
            lines = ['albedo_color = Color(0.02, 0.03, 0.04, 0.12)', 'transparency = 1', 'roughness = 0.08', 'metallic_specular = 0.6', 'cull_mode = 2']
            textures = []
        return self.write_material(file, 'ORMMaterial3D' if 'metallic_texture' in settings else 'StandardMaterial3D', textures, lines)

    def blinking_material(self, kit: Kit, name: str, file: str, short: str) -> str:
        """A console: some of its lamps go on and off."""
        settings = kit.settings(name)
        glow = f'{short}_glow'
        if not (self.files / f'{glow}.png').exists():
            self.texture(numbered_lamps(kit.image(settings['emission_texture'], is_color=True), 1024), glow, 1024)
        pictures = {
            'color': self.texture(kit.image(settings['albedo_texture'], is_color=True), f'{short}_color', 2048),
            'relief': self.texture(kit.image(settings['normal_texture'], is_color=False), f'{short}_relief', 2048, is_relief=True),
            'surface': self.surface_texture(kit, settings, f'{short}_surface'),
            'glow': f'{glow}.png',
        }
        shutil.copy(SHADERS / 'console.gdshader', self.files)
        used = [f'[ext_resource type="Texture2D" path="res://{self.base}/{picture}" id="{picture}"]' for picture in pictures.values()]
        lines = [f'shader_parameter/{key} = ExtResource("{picture}")' for key, picture in pictures.items()]
        tint = re.findall(r'[\d.]+', settings['albedo_color'])[0]
        text = '\n'.join([
            '[gd_resource type="ShaderMaterial" format=3]', '', f'[ext_resource type="Shader" path="res://{self.base}/console.gdshader" id="shader"]', *used, '',
            '[resource]', 'shader = ExtResource("shader")', *lines, f'shader_parameter/tint = {tint}', f'shader_parameter/strength = {GLOW}', '',
        ])
        (self.files / f'{file}.tres').write_text(text)
        return f'{file}.tres'

    def write_material(self, file: str, kind: str, textures: list[str], lines: list[str]) -> str:
        used = [f'[ext_resource type="Texture2D" path="res://{self.base}/{picture}" id="{picture}"]' for picture in textures]
        text = '\n'.join([f'[gd_resource type="{kind}" format=3]', '', *used, '', '[resource]', *lines, ''])
        (self.files / f'{file}.tres').write_text(text)
        return f'{file}.tres'

    def model(self, kit: Kit, parts: list[bpy.types.Object]) -> None:
        bpy.ops.object.select_all(action='DESELECT')
        entries = []
        for part in parts:
            part.select_set(True)
            material = part.data.materials[0]
            path = f"res://{self.base}/{self.material(kit, material.name.removeprefix('kit_'))}"
            entries.append(f'"{material.name}": {{\n"use_external/enabled": true,\n"use_external/path": "{path}"\n}}')
        bpy.ops.export_scene.gltf(
            filepath=str(self.files / 'room.glb'),
            use_selection=True,
            export_materials='EXPORT',
            export_image_format='NONE',
            export_animations=False,
            export_tangents=False,
        )
        (self.files / 'room.glb.import').write_text(MODEL.format(materials=',\n'.join(entries)))

    def light(self, parts: list[bpy.types.Object]) -> None:
        """What Godot itself saves after baking."""
        (self.files / 'light.exr.import').write_text(LAYERS)
        users = ', '.join(f'NodePath("../Model/{part.name}"), Rect2(0, 0, 1, 1), 0, -1' for part in parts)
        (self.files / 'light.tres').write_text(
            f'[gd_resource type="LightmapGIData" format=3]\n\n[ext_resource type="CompressedTexture2DArray" path="res://{self.base}/light.exr" id="light"]\n\n[resource]\n'
            f'lightmap_textures = Array[TextureLayered]([ExtResource("light")])\nuses_spherical_harmonics = true\nuser_data = [{users}]\n_uses_packed_directional = true\n'
        )

    def scene(self, parts: list[bpy.types.Object], layout: Layout, monitors: list[Monitor]) -> None:
        """The room with everything Riggy has to know about it: its cameras, monitors and spots are nodes with names."""
        nodes, shapes = [], []

        def node(name: str, kind: str, parent: str, *lines: str) -> None:
            nodes.append('\n'.join([f'[node name="{name}" type="{kind}" parent="{parent}"]', *lines, '']))

        nodes.append(f'[node name="Model" parent="." instance={self.resource("PackedScene", "room.glb")}]\n')
        node('Light', 'LightmapGI', '.', f'light_data = {self.resource("LightmapGIData", "light.tres")}')
        low, high = extent(parts)
        size = high - low
        node(
            'Reflections', 'ReflectionProbe', '.',
            f'transform = Transform3D(1, 0, 0, 0, 1, 0, 0, 0, 1, {numbers(*((low + high) / 2))})',
            f'size = Vector3({numbers(*size)})',
            f'origin_offset = Vector3({numbers(0, 2 - (low.y + high.y) / 2, 0)})',
            'box_projection = true', 'interior = true', 'cull_mask = 1', 'ambient_mode = 2', f'ambient_color = Color({numbers(*layout.ambient)}, 1)', 'ambient_color_energy = 1.0',
        )
        for group in ('Cameras', 'Monitors', 'Settings', 'Spots', 'Lamps'):
            node(group, 'Node3D', '.')
        for camera in layout.cameras:
            node(camera.name, 'Camera3D', 'Cameras', f'transform = {placed(camera.at, Vector(camera.to) - Vector(camera.at))}', f'fov = {camera.height}', 'near = 0.05', 'far = 100.0')
        for spot in layout.spots:
            node(spot.name, 'Marker3D', 'Spots', f'transform = {placed(spot.at, Vector(spot.to) - Vector(spot.at))}')
        for monitor in monitors:
            shapes.append(f'[sub_resource type="QuadMesh" id="{monitor.name}"]\nsize = Vector2({numbers(*monitor.size)})\n')
            # Riggy gives them their glass. A quad looks along +z, and a hair in front of its frame.
            node(
                monitor.name, 'MeshInstance3D', 'Settings' if monitor.name == layout.settings else 'Monitors',
                f'transform = {placed(monitor.middle + monitor.forward * 0.004, -monitor.forward)}',
                f'mesh = SubResource("{monitor.name}")', 'cast_shadow = 0', 'gi_mode = 0',
            )
        for number, lamp in enumerate(layout.lamps):
            node(f'Lamp{number + 1}', 'OmniLight3D', 'Lamps', *live_lamp(lamp))
        text = '\n'.join(['[gd_scene format=3]', '', *self.resources, '', *shapes, '[node name="Room" type="Node3D"]', '', *nodes])
        (self.files / 'room.tscn').write_text(text)
        scene = f'{self.base}/room.tscn'
        (self.folder / 'project.godot').write_text(PROJECT.format(scene=scene))
        (self.folder / 'export_presets.cfg').write_text(PRESET.format(scene=scene))


def live_lamp(lamp: Lamp) -> list[str]:
    """Shines on Riggy as brightly as the lamp shone on the baked room: a white surface at distance d in front of it has the brightness watts / (π² d²)."""
    return [
        f'transform = {placed(lamp.at, Vector((0, 1, 0)))}',
        f'light_color = Color({numbers(*lamp.color)}, 1)',
        f'light_energy = {lamp.watts / math.pi**2:.3f}',
        # Hard highlights would look like a spotlight.
        'light_specular = 0.4',
        'light_bake_mode = 0',
        f'light_cull_mask = {RIGGY_LAYER}',
        'omni_range = 14',
        'omni_attenuation = 2',
    ]
