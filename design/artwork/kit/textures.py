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


def fibre(length, step, curl):
    """A strand from the origin. Its curvature (radians per mm) drifts, so it sweeps and curls."""
    count = max(8, int(length / step))
    reach = 2.4 / step
    drift = ndimage.gaussian_filter1d(rng.standard_normal(count), reach, mode="reflect") * np.sqrt(2 * np.sqrt(np.pi) * reach)
    # Rocking the mould lays rather more of them one way than the other.
    lay = rng.normal(0, 0.75) if rng.random() < 0.5 else rng.uniform(0, np.pi)
    angle = lay + np.cumsum((drift + rng.normal(0, 0.8)) * curl * step)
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


def strands(per_mm, groups, soft, layers=18):
    """Adds up drawn strands. A group is (how many, length mm, width mm, strength, curl)."""
    over = 2
    side = SIZE * over
    scale = per_mm * over
    total = np.zeros((SIZE, SIZE), np.float32)
    work = []
    for many, length, width, strength, curl in groups:
        for _ in range(many):
            work.append((length * rng.lognormal(0, 0.45), width * rng.lognormal(0, 0.3), strength * rng.uniform(0.5, 1.3), curl))
    rng.shuffle(work)
    for layer in range(layers):
        image = Image.new("L", (side, side))
        draw = ImageDraw.Draw(image)
        for length, width, strength, curl in work[layer::layers]:
            path = fibre(length, 0.3, curl) * scale + rng.random(2) * side
            tone = int(min(strength * 200, 255))
            low, high = path.min(0), path.max(0)
            across = width * scale
            for dx in (-side, 0, side):
                for dy in (-side, 0, side):
                    if low[0] + dx < side and high[0] + dx > 0 and low[1] + dy < side and high[1] + dy > 0:
                        if across < 4:
                            draw.line([(x + dx, y + dy) for x, y in path], fill=tone, width=max(1, round(across)), joint="curve")
                        else:
                            draw.polygon([(x + dx, y + dy) for x, y in ribbon(path, across)], fill=tone)
        # Some lie on the surface and some deep in the sheet, where their edges are lost.
        drawn = ndimage.gaussian_filter(np.asarray(image.reduce(over), np.float32) / 200, soft * (0.5, 1.1, 2.2)[layer % 3], mode="wrap")
        # No strand is equally thick all the way along. Each layer thins in its own places.
        total += drawn * (0.75 + 0.35 * np.clip(cloud(1.3 * per_mm), -1.7, 1.7)).astype(np.float32)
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
    long = strands(per_mm, [(34000, 11, 0.045, 0.30, 0.060), (5600, 18, 0.09, 0.36, 0.050), (420, 26, 0.15, 0.44, 0.040)], soft=0.7)
    save(folder, "washi-wide", pulp * 0.13 + long)

    per_mm = SIZE / 48
    pulp = cloud(3.2 * per_mm) * 0.5 + cloud(1.0 * per_mm) * 0.6 + cloud(0.3 * per_mm) * 0.5 + cloud(0.1 * per_mm) * 0.35
    long = strands(per_mm, [(11000, 10, 0.024, 0.20, 0.080), (3000, 15, 0.050, 0.27, 0.075), (900, 19, 0.085, 0.33, 0.065), (130, 24, 0.14, 0.40, 0.050)], soft=1.1)
    save(folder, "washi-close", pulp * 0.07 + long)


if __name__ == "__main__":
    main(Path(sys.argv[1]))
