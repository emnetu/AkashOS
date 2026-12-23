"""Makes the material textures of the surface. Run once; the result is committed.

    python design/textures/build.py

grain    blue noise. The stuff everything is made of. Fine, even, no clumps.
plaster  the wall, lit from the side.
paper    a pinned sheet: short fibres and a little tooth.
scatter  raw blue noise for `canvas/cards/ground.rs`, which draws loose sheets with it.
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

# Plaster: slow swells, faint trowel passes, and a sandy tooth of many sizes so no two
# patches repeat like hide. Light rakes across from the upper left.
size = 1024
yy, xx = np.mgrid[0:size, 0:size].astype(float)
height = 2.0 * cloud(size, 96) + 0.16 * cloud(size, 34, (0.9, 1.3))
for _ in range(34):
    cx, cy, turn = rng.random() * size, rng.random() * size, rng.normal(0.32, 0.5)
    reach, width, bow = rng.uniform(130, 330), rng.uniform(26, 78), rng.normal(0, 0.0011)
    dx = (xx - cx + size / 2) % size - size / 2
    dy = (yy - cy + size / 2) % size - size / 2
    along, across = dx * np.cos(turn) + dy * np.sin(turn), -dx * np.sin(turn) + dy * np.cos(turn)
    across = across + bow * along**2
    body = np.where(across > 0, np.exp(-((across / width) ** 2)), np.exp(-((across / 6.5) ** 2)))
    height += rng.uniform(0.02, 0.07) * body * np.exp(-((along / reach) ** 4))
worn = 0.5 + 0.5 * even(cloud(size, 60))
sand = rng.standard_normal((size, size)) * (rng.random((size, size)) > 0.72)
pits = -np.clip(cloud(size, 1.1) - 2.35, 0, None)
height += worn * (0.030 * blur(sand, 0.62) / blur(sand, 0.62).std() + 0.008 * cloud(size, 2.2)) + 0.10 * pits
gy, gx = np.gradient(np.pad(height, 1, mode="wrap"))
gx, gy = gx[1:-1, 1:-1], gy[1:-1, 1:-1]
relief = -(gx * 0.8 + gy * 0.6)
relief = np.tanh(relief / (3.0 * relief.std())) * 0.5
save("plaster.webp", 0.5 + relief * 0.7, quality=46, method=6)

# Paper: thousands of short bent fibres, pressed, and a few long ones left in.
size = 512
fibres = np.zeros((size, size))


def lay(count, lengths, bend, weight):
    for _ in range(count):
        x, y, angle = rng.random() * size, rng.random() * size, rng.random() * np.pi
        turn, tone = rng.normal(0, bend), rng.normal(0, weight)
        for _ in range(int(rng.integers(*lengths))):
            fibres[int(y) % size, int(x) % size] += tone
            x, y, angle = x + np.cos(angle), y + np.sin(angle), angle + turn


lay(9000, (5, 20), 0.05, 1.0)
lay(90, (60, 170), 0.012, 1.7)
fibres = blur(fibres, 0.6)
sheet = 0.8 * fibres / fibres.std() + 0.16 * cloud(size, 26) + 0.55 * cloud(size, 0.6)
save("paper.webp", 0.5 + np.tanh(sheet / 3.4) * 0.3, quality=60, method=6)

order = np.round(blue_noise(128) * 255).astype(np.uint8)
(OUT.parents[1] / "src/canvas/cards/scatter.bin").write_bytes(order.tobytes())
