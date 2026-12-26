"""Bakes the light of a room with Cycles into the four pictures that Godot's directional lightmaps consist of."""
import math
import subprocess
import tempfile
from pathlib import Path

import bpy
import numpy as np
from layout import Lamp
from mathutils import Matrix, Vector

# How far the three slanted directions lean away from the surface.
SLANT = math.radians(50)
DIRECTIONS = [(1, 0, 0)] + [(math.cos(SLANT), math.sin(SLANT) * math.cos(turn), math.sin(SLANT) * math.sin(turn)) for turn in (0, math.tau / 3, 2 * math.tau / 3)]


def hang_up(lamps: list[Lamp]) -> None:
    for lamp in lamps:
        light = bpy.data.lights.new('lamp', 'AREA')
        light.energy, light.color = lamp.watts, lamp.color
        light.shape = 'RECTANGLE'
        light.size, light.size_y = lamp.size
        placed = bpy.data.objects.new('lamp', light)
        bpy.context.scene.collection.objects.link(placed)
        aim = Vector(lamp.to) - Vector(lamp.at)
        placed.matrix_world = Matrix.Translation(lamp.at) @ aim.to_track_quat('-Z', 'Y').to_matrix().to_4x4()


def receiver() -> tuple[bpy.types.NodeTree, bpy.types.Node]:
    """A white, matt surface that leans by the numbers in its `Direction`: along the normal, and along two axes beside it."""
    tree = bpy.data.node_groups.new('receiver', 'ShaderNodeTree')
    tree.interface.new_socket('Shader', in_out='OUTPUT', socket_type='NodeSocketShader')
    nodes, links = tree.nodes, tree.links

    def vector(operation: str, *inputs, output: int = 0):
        node = nodes.new('ShaderNodeVectorMath')
        node.operation = operation
        for socket, value in zip([each for each in node.inputs if each.enabled], inputs):
            if isinstance(value, bpy.types.NodeSocket):
                links.new(value, socket)
            else:
                socket.default_value = value
        return [each for each in node.outputs if each.enabled][output]

    normal = nodes.new('ShaderNodeNewGeometry').outputs['Normal']
    direction = nodes.new('ShaderNodeCombineXYZ')
    split = nodes.new('ShaderNodeSeparateXYZ')
    links.new(direction.outputs[0], split.inputs[0])
    # The same axes as in `beside`.
    first = vector('NORMALIZE', vector('CROSS_PRODUCT', (0.36, 0.48, 0.8), normal))
    second = vector('CROSS_PRODUCT', normal, first)
    parts = [vector('SCALE', axis, split.outputs[number]) for number, axis in enumerate((normal, first, second))]
    leaning = vector('NORMALIZE', vector('ADD', vector('ADD', parts[0], parts[1]), parts[2]))
    matt = nodes.new('ShaderNodeBsdfDiffuse')
    matt.inputs['Color'].default_value = (1, 1, 1, 1)
    links.new(leaning, matt.inputs['Normal'])
    links.new(matt.outputs[0], nodes.new('NodeGroupOutput').inputs[0])
    return tree, direction


def beside(normals: np.ndarray) -> tuple[np.ndarray, np.ndarray]:
    """Two axes at right angles to each normal."""
    first = np.cross(np.array((0.36, 0.48, 0.8), np.float32), normals)
    first /= np.maximum(np.linalg.norm(first, axis=-1, keepdims=True), 1e-6)
    return first, np.cross(normals, first)


def receive(room: bpy.types.Object, tree: bpy.types.NodeTree, target: bpy.types.Image) -> None:
    """Lets every surface measure the light that falls on it, and still reflect it to the others as its material does."""
    for material in room.data.materials:
        nodes, links = material.node_tree.nodes, material.node_tree.links
        output = next(node for node in nodes if node.type == 'OUTPUT_MATERIAL')
        look = output.inputs['Surface'].links[0].from_socket
        switch, measuring, measured = nodes.new('ShaderNodeMixShader'), nodes.new('ShaderNodeLightPath'), nodes.new('ShaderNodeGroup')
        measured.node_tree = tree
        links.new(measuring.outputs['Is Camera Ray'], switch.inputs[0])
        links.new(look, switch.inputs[1])
        links.new(measured.outputs[0], switch.inputs[2])
        links.new(switch.outputs[0], output.inputs['Surface'])
        picture = nodes.new('ShaderNodeTexImage')
        picture.image = target
        nodes.active = picture


def pixels(image: bpy.types.Image) -> np.ndarray:
    values = np.empty(len(image.pixels), np.float32)
    image.pixels.foreach_get(values)
    return values.reshape(image.size[1], image.size[0], 4)[:, :, :3]


def without_noise(picture: np.ndarray) -> np.ndarray:
    """Intel's Open Image Denoise reads and writes PFM: a short header, then the rows from the bottom up."""
    height, width, _ = picture.shape
    with tempfile.TemporaryDirectory() as folder:
        noisy, clean = Path(folder, 'noisy.pfm'), Path(folder, 'clean.pfm')
        header = f'PF\n{width} {height}\n-1.0\n'.encode()
        noisy.write_bytes(header + picture.astype('<f4').tobytes())
        subprocess.run(['oidnDenoise', '--hdr', noisy, '-o', clean], check=True, stdout=subprocess.DEVNULL)
        return np.frombuffer(clean.read_bytes()[len(header):], '<f4').reshape(picture.shape)


def use_graphics_card() -> None:
    """Bakes on an NVIDIA card. The Blender of nixpkgs has to compile its renderer for it first, see `doc/room.md`."""
    preferences = bpy.context.preferences.addons['cycles'].preferences
    preferences.compute_device_type = 'CUDA'
    preferences.get_devices()
    for device in preferences.devices:
        device.use = device.type == 'CUDA'
    bpy.context.scene.cycles.device = 'GPU'


def prepare(samples: int) -> None:
    scene = bpy.context.scene
    scene.render.engine = 'CYCLES'
    scene.cycles.samples = samples
    scene.cycles.use_adaptive_sampling = False
    scene.cycles.max_bounces = 6
    scene.cycles.sample_clamp_indirect = 5


def probed(places: list[Vector]) -> list[np.ndarray]:
    """The light that reaches each place from its six sides, in the order of Godot's axes: +x, -x, +y, -y, +z, -z. Tiny white cubes measure it."""
    half = 0.01
    sides = [Vector(side) for side in ((1, 0, 0), (-1, 0, 0), (0, 0, 1), (0, 0, -1), (0, -1, 0), (0, 1, 0))]
    corners, faces = [], []
    for place in places:
        for side in sides:
            across = side.orthogonal().normalized()
            along = side.cross(across)
            faces.append(range(len(corners), len(corners) + 4))
            corners += [place + half * (side + right * across + up * along) for right, up in ((-1, -1), (1, -1), (1, 1), (-1, 1))]
    mesh = bpy.data.meshes.new('probes')
    mesh.from_pydata(corners, [], faces)
    white = bpy.data.materials.new('probe')
    white.use_nodes = True
    nodes = white.node_tree.nodes
    nodes.clear()
    matt = nodes.new('ShaderNodeBsdfDiffuse')
    matt.inputs['Color'].default_value = (1, 1, 1, 1)
    white.node_tree.links.new(matt.outputs[0], nodes.new('ShaderNodeOutputMaterial').inputs['Surface'])
    mesh.materials.append(white)
    mesh.color_attributes.active_color = mesh.color_attributes.new('light', 'FLOAT_COLOR', 'CORNER')
    cubes = bpy.data.objects.new('probes', mesh)
    bpy.context.scene.collection.objects.link(cubes)

    prepare(samples=2048)
    bpy.ops.object.select_all(action='DESELECT')
    cubes.select_set(True)
    bpy.context.view_layer.objects.active = cubes
    bpy.ops.object.bake(type='DIFFUSE', pass_filter={'DIRECT', 'INDIRECT'}, target='VERTEX_COLORS')
    light = np.empty(len(mesh.loops) * 4, np.float32)
    mesh.color_attributes['light'].data.foreach_get('color', light)
    bpy.data.objects.remove(cubes)
    return list(light.reshape(len(places), len(sides), 4, 4)[..., :3].mean(2))


def baked(room: bpy.types.Object, texels: int, samples: int) -> np.ndarray:
    """The light on every texel: an even part and, for x, y and z of Blender, how much brighter it is from that side."""
    scene = bpy.context.scene
    prepare(samples)
    scene.render.bake.margin = 8
    scene.render.bake.margin_type = 'EXTEND'
    scene.render.use_persistent_data = True
    target = bpy.data.images.new('light', texels, texels, float_buffer=True, is_data=True)
    tree, direction = receiver()
    receive(room, tree, target)
    bpy.ops.object.select_all(action='DESELECT')
    room.select_set(True)
    bpy.context.view_layer.objects.active = room

    scene.cycles.samples = 1
    bpy.ops.object.bake(type='NORMAL', normal_space='OBJECT', use_clear=True)
    normals = pixels(target) * 2 - 1
    normals /= np.maximum(np.linalg.norm(normals, axis=-1, keepdims=True), 1e-6)

    scene.cycles.samples = samples
    received = []
    for lean in DIRECTIONS:
        for socket, value in zip(direction.inputs, lean):
            socket.default_value = value
        bpy.ops.object.bake(type='DIFFUSE', pass_filter={'DIRECT', 'INDIRECT'}, use_clear=True)
        received.append(without_noise(pixels(target)))
        print('baked direction', len(received), 'of', len(DIRECTIONS), flush=True)

    # Four measurements give the four unknowns: light = even + side · direction.
    straight, slanted = received[0], np.stack(received[1:])
    along_normal = (straight - slanted.mean(0)) / (1 - math.cos(SLANT))
    even = straight - along_normal
    turns = np.array([0, math.tau / 3, 2 * math.tau / 3], np.float32)
    along_first, along_second = (2 / 3 / math.sin(SLANT) * np.tensordot(factors, slanted, 1) for factors in (np.cos(turns), np.sin(turns)))
    first, second = beside(normals)
    sides = [along_normal * normals[:, :, axis, None] + along_first * first[:, :, axis, None] + along_second * second[:, :, axis, None] for axis in range(3)]
    return np.stack([even, *sides])


def as_lightmap(light: np.ndarray) -> np.ndarray:
    """Godot's layers: the even light, then y, z and x of its own axes as a share of it, stored from 0 to 1 (`scene_forward_mobile.glsl`)."""
    even, x, y, z = light
    # A surface that is lit from the side only would have less than no light on its other side.
    even = np.maximum(even, np.sqrt(x**2 + y**2 + z**2) * 0.7).clip(1e-4)
    shares = [side / (4 * even) for side in (z, -y, x)]
    return np.stack([even, *(np.clip(share, -0.5, 0.5) + 0.5 for share in shares)])


def save_layers(layers: np.ndarray, path: Path) -> None:
    """The layers below each other in one OpenEXR picture. Blender counts rows from the bottom up."""
    stacked = np.concatenate(layers[::-1])
    height, width, _ = stacked.shape
    image = bpy.data.images.new('layers', width, height, float_buffer=True, is_data=True)
    image.pixels.foreach_set(np.dstack([stacked, np.ones((height, width), np.float32)]).astype(np.float32).ravel())
    image.file_format = 'OPEN_EXR'
    image.filepath_raw = str(path)
    image.save()
