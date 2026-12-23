"""Makes the four material textures of the surface. Run once; the result is committed.

    python design/textures/build.py

grain    blue noise. The stuff everything is made of. Fine, even, no clumps.
plaster  the wall, lit from the side.
paper    a pinned sheet: short fibres and a little tooth.
edge     a mask for sketches. Solid in the middle, breaking into grain at the rim.
"""

from pathlib import Path

import numpy as np
from PIL import Image
from scipy import ndimage

OUT = Path(__file__).parents[2] / "crates/akash-surface/assets/textures"
OUT.mkdir(parents=True, exist_ok=True)
rng = np.random.default_rng(20261222)


def blur(field, sigma):
    return ndimage.gaussian_filter(field, sigma, mode="wrap")


def even(field):
    """Spread values evenly over 0..1, keeping their order."""
    order = np.argsort(field, axis=None)
    out = np.empty(field.size)
    out[order] = np.linspace(0, 1, field.size)
    return out.reshape(field.shape)


def blue_noise(size, rounds=28):
    field = rng.random((size, size))
    for _ in range(rounds):
        field = even(field - blur(field, 1.35))
    return field


def cloud(size, scale, stretch=(1, 1)):
    field = ndimage.gaussian_filter(rng.standard_normal((size, size)), (scale * stretch[0], scale * stretch[1]), mode="wrap")
    return field / field.std()


def save(name, field, **options):
    image = Image.fromarray(np.clip(np.round(field * 255), 0, 255).astype(np.uint8))
    path = OUT / name
    image.save(path, **options)
    print(f"{name:14} {image.size} {path.stat().st_size / 1024:6.1f} KB")


grain = blue_noise(192)
save("grain.png", 0.5 + (grain - 0.5) * 0.9, optimize=True)

# Plaster: slow swells, a few dozen trowel passes that each leave one crisp edge, a fine
# tooth, then light raking across from the left.
size = 1024
yy, xx = np.mgrid[0:size, 0:size].astype(float)
height = 1.9 * cloud(size, 90) + 0.30 * cloud(size, 30, (0.9, 1.3))
for _ in range(38):
    cx, cy, turn = rng.random() * size, rng.random() * size, rng.normal(0.32, 0.42)
    reach, width, bow = rng.uniform(130, 330), rng.uniform(26, 78), rng.normal(0, 0.0011)
    dx = (xx - cx + size / 2) % size - size / 2
    dy = (yy - cy + size / 2) % size - size / 2
    along, across = dx * np.cos(turn) + dy * np.sin(turn), -dx * np.sin(turn) + dy * np.cos(turn)
    across = across + bow * along**2
    body = np.where(across > 0, np.exp(-((across / width) ** 2)), np.exp(-((across / 5.5) ** 2)))
    height += rng.uniform(0.03, 0.12) * body * np.exp(-((along / reach) ** 4))
height += 0.021 * cloud(size, 1.3) + 0.022 * cloud(size, 3.4)
gy, gx = np.gradient(np.pad(height, 1, mode="wrap"))
gx, gy = gx[1:-1, 1:-1], gy[1:-1, 1:-1]
relief = -(gx * 0.8 + gy * 0.6)
relief = np.tanh(relief / (2.6 * relief.std())) * 0.5
save("plaster.webp", 0.5 + relief * 0.66, quality=58, method=6)

# Paper: thousands of short bent fibres, pressed.
size = 512
fibres = np.zeros((size, size))
for _ in range(5200):
    x, y, angle = rng.random() * size, rng.random() * size, rng.random() * np.pi
    bend, length, tone = rng.normal(0, 0.035), int(rng.integers(7, 34)), rng.normal(0, 1)
    for _ in range(length):
        fibres[int(y) % size, int(x) % size] += tone
        x, y, angle = x + np.cos(angle), y + np.sin(angle), angle + bend
fibres = blur(fibres, 0.75)
fibres /= fibres.std()
sheet = 0.55 * fibres + 0.5 * cloud(size, 22) + 0.45 * cloud(size, 0.7)
save("paper.webp", 0.5 + np.tanh(sheet / 3.2) * 0.42, quality=58, method=6)

# The rim of a sketch. Drawn at 2x and used as a nine-slice mask: 64 px corners, 32 on screen.
size, corner, reach = 512, 64, 30.0
radius = 40.0
axis = np.arange(size) + 0.5 - size / 2
px, py = np.meshgrid(np.abs(axis), np.abs(axis))
half = size / 2
qx, qy = px - (half - radius), py - (half - radius)
outside = np.hypot(np.maximum(qx, 0), np.maximum(qy, 0)) + np.minimum(np.maximum(qx, qy), 0) - radius
depth = np.clip(-outside / reach, 0, 1)
tone = depth**0.72
noise = np.tile(blue_noise(256), (2, 2))
dots = (noise < tone * 1.02).astype(float)
dots = ndimage.gaussian_filter(dots, 0.55)
alpha = np.where(depth >= 0.995, 1.0, np.clip(dots * 1.15, 0, 1) * np.clip(depth * 6, 0, 1))
rgba = np.zeros((size, size, 2), np.uint8)
rgba[..., 0] = 0
rgba[..., 1] = np.round(alpha * 255)
path = OUT / "edge.webp"
Image.fromarray(rgba, "LA").convert("RGBA").save(path, lossless=True, method=6, exact=False)
print(f"edge.webp      {(size, size)} {path.stat().st_size / 1024:6.1f} KB")
