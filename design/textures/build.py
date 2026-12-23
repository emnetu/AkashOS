"""Makes the material textures of the surface. Run once; the result is committed.

    python design/textures/build.py

grain    blue noise. The stuff everything is made of. Fine, even, no clumps.
plaster  the wall, lit from the side.
paper    a pinned sheet: short fibres and a little tooth.
scatter  raw blue noise for `canvas/cards/ground.rs`, which draws loose sheets with it.
relief   light and shade for the turned corner, brass pin and edge of a pinned sheet.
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
# The two sides of soft light as translucent black and white fibres. After dark
# hold the tooth back, so the paper behind the writing stays quiet.
tooth = np.tanh(sheet / 3.4) * 0.6
for name, darken, lighten in [("paper", 0.06, 0.49), ("paper-dark", 0.11, 0.04)]:
    paper = np.empty((*sheet.shape, 4), dtype=np.uint8)
    paper[:, :, :3] = np.where(tooth > 0, 255, 0)[:, :, None]
    alpha = np.where(tooth > 0, tooth * lighten, -tooth * darken)
    paper[:, :, 3] = np.round(alpha * 255)
    Image.fromarray(paper).save(OUT / f"{name}.webp", lossless=True, method=6)

order = np.round(blue_noise(128) * 255).astype(np.uint8)
(OUT.parents[1] / "src/canvas/cards/scatter.bin").write_bytes(order.tobytes())

# Bake just the relief. The colours of the paper, pin and fold still come from the room.
# A new gradient or blur on each of those small shapes can stall the first frame on a GPU.
def relief_image(name, shade, light=0):
    tone = np.where((light > shade)[:, :, None], [255, 245, 217], [22, 13, 28])
    pixels = np.empty((*shade.shape, 4), dtype=np.uint8)
    pixels[:, :, :3] = tone
    pixels[:, :, 3] = np.clip(np.round(np.maximum(light, shade) * 255), 0, 255)
    Image.fromarray(pixels).save(OUT / name, optimize=True)


def cast(shape, drop, spread, offset=0):
    moved = ndimage.shift(shape.astype(float), (drop, offset), order=1)
    return ndimage.gaussian_filter(moved, spread, mode="constant")


# Nine slices. Each edge reaches 16 CSS pixels past the paper at twice the density.
y, x = np.mgrid[-64:64, -64:64] + 0.5
page = np.maximum(abs(x), abs(y)) < 32
relief_image("rest.png", 0.45 * cast(page, 1, 1.2) + 0.42 * cast(page, 8, 9))

# The button itself supplies the brass. Leave room around it for the cast shadow.
x, y = x / 16, y / 16
disc = np.hypot(x, y) < 1
rim = np.clip((np.hypot(x, y + 0.18) - 0.45) * 1.2, 0, 0.62)
shine = np.exp(-((x + 0.29) ** 2 + (y + 0.45) ** 2) * 10)
shadow = 0.46 * cast(disc, 5, 4, 2) + 0.42 * cast(disc, 18, 11, 8)
relief_image("brass.png", np.where(disc, rim, shadow), shine * disc)

# A bright crease along the diagonal, with a softer edge near the foot.
y, x = np.mgrid[-16:80, -16:80] + 0.5
corner = (x >= 0) & (x < y) & (y < 64)
shadow = np.where(corner, 0, 0.38 * cast(corner, 4, 4, -2))
relief_image("crease.png", shadow, 0.34 * corner * np.exp((x - y) / 8))
