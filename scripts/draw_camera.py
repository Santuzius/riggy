"""Draws the textures of Riggy's camera, its lenses and its turned metal: `blender -b --python scripts/draw_camera.py`."""
from pathlib import Path

import bpy
import numpy as np

TEXTURES = Path(__file__).resolve().parent.parent / 'assets/avatars/riggy/textures/riggy'
OVERSAMPLING = 4


class Disc:
    """A picture made of rings. Radii are parts of the disc's radius, angles are degrees counted from the right, against the clock."""

    def __init__(self, size: int, radius: float, background: tuple):
        """`radius` is a part of the picture's width."""
        self.size = size
        samples = size * OVERSAMPLING
        axis = ((np.arange(samples) + 0.5) / samples - 0.5) / radius
        x, y = np.meshgrid(axis, axis)
        self.x, self.y = x, y
        self.radii = np.hypot(x, y)
        self.angles = np.degrees(np.arctan2(y, x)) % 360
        self.pixels = np.ones((samples, samples, 3)) * background

    def paint(self, amounts: np.ndarray, color: tuple):
        amounts = np.clip(amounts, 0, 1)[..., None]
        self.pixels = self.pixels * (1 - amounts) + np.array(color) * amounts

    def ring(self, inner: float, outer: float, color: tuple, start: float = 0, length: float = 360, amount: float = 1):
        inside = (self.radii >= inner) & (self.radii < outer) & ((self.angles - start) % 360 <= length)
        self.paint(inside * amount, color)

    def grooves(self, inner: float, outer: float, count: int, strength: float):
        phases = (self.radii - inner) / (outer - inner) * count * 2 * np.pi
        inside = (self.radii >= inner) & (self.radii < outer)
        self.pixels *= (1 + strength * np.sin(phases) * inside)[..., None]

    def glow(self, x: float, y: float, width: float, height: float, color: tuple, limit: float, amount: float = 1):
        falloffs = np.exp(-((self.x - x) / width) ** 2 - ((self.y - y) / height) ** 2)
        self.paint(falloffs * (self.radii < limit) * amount, color)

    def save(self, name: str):
        blocks = self.pixels.reshape(self.size, OVERSAMPLING, self.size, OVERSAMPLING, 3).mean(axis=(1, 3))
        pixels = np.ones((self.size, self.size, 4), np.float32)
        pixels[..., :3] = np.clip(blocks, 0, 1)
        image = bpy.data.images.new(name, self.size, self.size)
        image.pixels.foreach_set(pixels.ravel())
        image.filepath_raw = str(TEXTURES / name)
        image.file_format = 'PNG'
        image.save()


def draw_main_lens():
    """Coated glass, and behind it an iris of nine blades around the opening."""
    blades = 9
    disc = Disc(512, 0.49, (0.02, 0.022, 0.028))
    disc.ring(0.0, 1.0, (0.035, 0.038, 0.048))
    # The opening has as many corners as there are blades. Each blade goes on along one of its sides.
    step = 360 / blades
    turns = np.radians((disc.angles + step / 2) % step - step / 2)
    sides = disc.radii * np.cos(turns)
    disc.paint((disc.radii < 0.80) * 1.0, (0.28, 0.295, 0.32))
    for blade in range(blades):
        angle = np.radians(blade * step)
        away = disc.x * np.cos(angle) + disc.y * np.sin(angle)
        along = disc.y * np.cos(angle) - disc.x * np.sin(angle)
        on_edge = (np.abs(away - 0.34) < 0.006) & (along > -0.13) & (disc.radii < 0.80)
        shade = np.clip(1 - (away - 0.34) / 0.16, 0, 1) * (away > 0.34) * (along > -0.13) * (disc.radii < 0.80)
        disc.paint(shade * 0.45, (0.0, 0.0, 0.0))
        disc.paint(on_edge * 0.8, (0.56, 0.58, 0.62))
    disc.paint((sides < 0.335) * 1.0, (0.006, 0.006, 0.008))
    disc.ring(0.80, 0.83, (0.012, 0.012, 0.015))
    disc.grooves(0.84, 1.0, 5, 0.5)
    # The coating shimmers in two weak colours.
    disc.glow(-0.30, 0.34, 0.34, 0.20, (0.24, 0.18, 0.42), 0.80, 0.6)
    disc.glow(0.32, -0.38, 0.30, 0.16, (0.09, 0.28, 0.28), 0.80, 0.6)
    disc.save('main_lens.png')


def draw_projector_lens():
    """The source of light in the middle, and around it a ring of twelve cells."""
    light = (0.30, 0.72, 0.92)
    disc = Disc(256, 0.49, (0.01, 0.012, 0.016))
    disc.ring(0.0, 1.0, (0.02, 0.024, 0.03))
    falloffs = np.clip(1 - disc.radii / 0.62, 0, 1) ** 1.5
    disc.paint(falloffs, light)
    disc.paint(np.clip(1 - disc.radii / 0.20, 0, 1) ** 0.5, (0.80, 0.97, 1.0))
    for cell in range(12): disc.ring(0.72, 0.88, light, cell * 30 + 4, 22, 0.75)
    disc.ring(0.94, 1.0, (0.05, 0.055, 0.065))
    disc.save('projector_lens.png')


def draw_lathe_lines():
    """The fine lines that the tool of a lathe leaves on turned metal, as a normal map with green upwards. They run from left to right and repeat without a seam, so the picture needs only a few columns."""
    size, columns = 1024, 16
    random = np.random.default_rng(7)
    # Each turn of the metal leaves one flat groove; no two are alike.
    widths = random.uniform(5, 11, 128)
    ends = np.round(np.cumsum(widths) / widths.sum() * size).astype(int)
    slopes = np.zeros(size)
    for start, end in zip([0, *ends[:-1]], ends, strict=True):
        slopes[start:end] = np.linspace(-1, 1, end - start) * random.uniform(0.10, 0.42)
    normals = np.stack([np.zeros(size), -slopes, np.ones(size)], axis=-1)
    normals /= np.linalg.norm(normals, axis=-1, keepdims=True)
    pixels = np.ones((size, columns, 4), np.float32)
    pixels[..., :3] = normals[:, None] / 2 + 0.5
    image = bpy.data.images.new('lathe_lines', columns, size)
    image.colorspace_settings.name = 'Non-Color'
    image.pixels.foreach_set(pixels.ravel())
    image.filepath_raw = str(TEXTURES / 'lathe_lines_normal.png')
    image.file_format = 'PNG'
    image.save()


draw_main_lens()
draw_projector_lens()
draw_lathe_lines()
