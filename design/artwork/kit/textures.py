"""Draws the paper: long mulberry fibres, bark flecks and the cloudiness of the pulp.

    python design/artwork/kit/textures.py <folder>

Two maps, each tiling, each 16-bit grey, holding how much fibre lies at every point
(0.5 is average):

washi-wide    240 mm across, for a whole lamp
washi-close    48 mm across, for close-ups
"""

import sys
from pathlib import Path

import numpy as np
from PIL import Image, ImageDraw
from scipy import ndimage

SIZE = 4096
rng = np.random.default_rng(7041)


def cloud(pixels):
    """Even noise whose clumps are about `pixels` wide."""
    small = max(1, int(pixels / 6))
    field = rng.standard_normal((SIZE // small, SIZE // small))
    field = ndimage.gaussian_filter(field, pixels / small, mode="wrap")
    if small > 1:
        field = ndimage.zoom(field, SIZE / field.shape[0], order=3, mode="grid-wrap", grid_mode=True)[:SIZE, :SIZE]
    return field / field.std()


def fibre(length, step, wander):
    """A strand from the origin, gently bent. Rocking the mould lays most of them one way."""
    count = max(3, int(length / step))
    turn = ndimage.gaussian_filter1d(rng.standard_normal(count) * wander, 3, mode="nearest") + rng.normal(0, wander * 0.12)
    lay = rng.normal(0, 0.42) if rng.random() < 0.62 else rng.uniform(0, np.pi)
    angle = lay + np.cumsum(turn)
    return np.cumsum(np.stack([np.cos(angle), np.sin(angle)], -1) * step, axis=0)


def ribbon(path, across):
    """The outline of a thick strand: uneven along its length and drawn out thin at both ends."""
    fine = np.linspace(0, len(path) - 1, max(24, len(path)))
    path = np.stack([np.interp(fine, np.arange(len(path)), path[:, i]) for i in (0, 1)], -1)
    along = np.gradient(path, axis=0)
    side = np.stack([-along[:, 1], along[:, 0]], -1) / np.maximum(np.linalg.norm(along, axis=1, keepdims=True), 1e-6)
    t = np.linspace(0, 1, len(path))
    swell = 1 + 0.35 * ndimage.gaussian_filter1d(rng.standard_normal(len(path)), 4) * 2
    half = 0.5 * across * np.clip(np.minimum(t / rng.uniform(0.1, 0.4), (1 - t) / rng.uniform(0.1, 0.4)), 0.12, 1) ** 0.7 * swell
    return np.concatenate([path + side * half[:, None], (path - side * half[:, None])[::-1]])


def strands(per_mm, groups, layers=16):
    """Adds up drawn strands. A group is (how many, length mm, width mm, strength, wander)."""
    over = 2
    side = SIZE * over
    scale = per_mm * over
    total = np.zeros((SIZE, SIZE), np.float32)
    work = []
    for many, length, width, strength, wander in groups:
        for _ in range(many):
            work.append((length * rng.lognormal(0, 0.45), width * rng.lognormal(0, 0.3), strength * rng.uniform(0.5, 1.3), wander))
    rng.shuffle(work)
    for layer in range(layers):
        image = Image.new("L", (side, side))
        draw = ImageDraw.Draw(image)
        for length, width, strength, wander in work[layer::layers]:
            path = fibre(length, 0.35 if length > 3 else 0.12, wander) * scale + rng.random(2) * side
            tone = int(min(strength * 100, 255))
            low, high = path.min(0), path.max(0)
            across = width * scale
            for dx in (-side, 0, side):
                for dy in (-side, 0, side):
                    if low[0] + dx < side and high[0] + dx > 0 and low[1] + dy < side and high[1] + dy > 0:
                        if across < 4:
                            draw.line([(x + dx, y + dy) for x, y in path], fill=tone, width=max(1, round(across)), joint="curve")
                        else:
                            draw.polygon([(x + dx, y + dy) for x, y in ribbon(path, across)], fill=tone)
        total += np.asarray(image.reduce(over), np.float32) / 100
    return total


def save(folder, name, field):
    low, high = np.percentile(field, (0.05, 99.95))
    field = np.clip(0.5 + (field - field.mean()) / (high - low), 0, 1)
    Image.fromarray(np.round(field * 65535).astype(np.uint16)).save(folder / f"{name}.png")
    print(f"{name}  spread {field.std():.3f}")


def main(folder):
    folder.mkdir(parents=True, exist_ok=True)
    per_mm = SIZE / 240
    pulp = cloud(3.2 * per_mm) * 0.5 + cloud(1.1 * per_mm) * 0.55 + cloud(0.35 * per_mm) * 0.35 + cloud(11 * per_mm) * 0.3
    long = strands(per_mm, [(34000, 10, 0.045, 0.30, 0.06), (5200, 17, 0.09, 0.36, 0.04), (420, 24, 0.17, 0.50, 0.03), (70, 10, 0.30, 0.62, 0.03)])
    save(folder, "washi-wide", pulp * 0.17 + ndimage.gaussian_filter(long, 0.5))

    per_mm = SIZE / 48
    pulp = cloud(3.2 * per_mm) * 0.5 + cloud(1.0 * per_mm) * 0.6 + cloud(0.3 * per_mm) * 0.5 + cloud(0.1 * per_mm) * 0.4
    long = strands(per_mm, [(15000, 9, 0.022, 0.34, 0.05), (3400, 13, 0.042, 0.46, 0.04), (300, 18, 0.09, 0.62, 0.03), (26, 20, 0.18, 0.75, 0.02)])
    save(folder, "washi-close", pulp * 0.17 + ndimage.gaussian_filter(long, 0.7))

if __name__ == "__main__":
    main(Path(sys.argv[1]))
