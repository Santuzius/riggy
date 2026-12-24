"""Draws the three lens textures of Riggy's face: `blender -b --python scripts/draw_lenses.py`."""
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
    disc = Disc(512, 0.476, (0.13, 0.14, 0.16))
    disc.ring(0.0, 1.0, (0.13, 0.14, 0.165))
    disc.grooves(0.80, 0.98, 7, 0.35)
    disc.ring(0.775, 0.79, (0.03, 0.03, 0.035))
    disc.ring(0.42, 0.775, (0.21, 0.225, 0.23))
    disc.grooves(0.66, 0.775, 5, 0.3)
    disc.ring(0.42, 0.45, (0.10, 0.105, 0.11))
    disc.ring(0.0, 0.42, (0.012, 0.012, 0.014))
    for radius in (0.36, 0.29, 0.23, 0.17): disc.ring(radius, radius + 0.008, (0.09, 0.09, 0.10))
    disc.glow(-0.02, 0.03, 0.05, 0.06, (0.55, 0.55, 0.57), 0.12)
    disc.save('main_lens.png')


def draw_small_lens():
    disc = Disc(256, 0.49, (1.0, 1.0, 1.0))
    disc.ring(0.0, 1.0, (0.02, 0.10, 0.16))
    disc.ring(0.68, 0.88, (0.36, 0.65, 0.78))
    disc.ring(0.81, 0.835, (0.78, 0.97, 1.0))
    disc.ring(0.0, 0.68, (0.005, 0.01, 0.02))
    for start in (30, 150, 270): disc.ring(0.91, 0.95, (0.85, 0.97, 1.0), start, 22)
    disc.glow(0.0, -0.42, 0.42, 0.16, (0.17, 0.22, 0.28), 0.66)
    for radius in (0.38, 0.31, 0.24): disc.ring(radius, radius + 0.012, (0.25, 0.42, 0.52))
    disc.ring(0.0, 0.17, (0.38, 0.66, 0.76))
    disc.ring(0.0, 0.03, (0.02, 0.10, 0.16))
    disc.save('small_lens.png')


def draw_target_lens():
    light = (0.92, 1.0, 1.0)
    disc = Disc(512, 0.40, (0.03, 0.03, 0.04))
    disc.ring(0.0, 1.0, (0.055, 0.06, 0.075))
    disc.grooves(0.78, 0.97, 5, 0.4)
    disc.ring(0.0, 0.72, (0.0, 0.012, 0.016))
    disc.glow(0.0, 0.66, 0.34, 0.15, (0.05, 0.60, 0.58), 0.70)
    disc.glow(0.0, -0.66, 0.38, 0.13, (0.05, 0.66, 0.78), 0.70)
    for x in (-0.55, 0.55): disc.glow(x, 0.0, 0.14, 0.34, (0.0, 0.32, 0.30), 0.70, 0.8)
    disc.ring(0.47, 0.485, light)
    for start in (20, 110, 200, 290):
        disc.ring(0.47, 0.52, light, start, 32)
        disc.ring(0.30, 0.45, light, start + 24, 1.6)
        disc.ring(0.35, 0.36, light, start + 45, 28)
    disc.ring(0.045, 0.055, (0.45, 0.55, 0.55))
    disc.save('target_lens.png')


draw_main_lens()
draw_small_lens()
draw_target_lens()
