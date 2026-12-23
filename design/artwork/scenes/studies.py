"""Paper and light. Five trials on the way to a lamp. The light is always behind the paper, never in view."""

import math

import numpy as np
from mathutils import Matrix

from kit import matter, moth, stage
from kit.moth import Shape

from .props import linoleum

WARM = (1.0, 0.80, 0.56)
COOL = (0.80, 0.84, 1.0)


def hung_sheet(name, wide, tall, material, edges, at=(0, 0, 0), bow=0.0, cockle=0.0, seed=1, fine=0.0010):
    """A sheet facing +Y. `edges(x, z)` is the distance to its torn outline, positive inside."""
    x, z = np.meshgrid(np.arange(-wide / 2, wide / 2 + fine, fine), np.arange(-tall / 2, tall / 2 + fine, fine))
    y = bow * (2 * x / wide) ** 2 + cockle * stage.ripples(x, z, 0.16, seed)
    grid = np.stack([x + at[0], y + at[1], z + at[2]], -1)
    uv = np.stack([x + 0.11 * seed, z + 0.23 * seed], -1)
    return stage.sheet(name, grid, material, uv=uv, values={"rim": edges(x, z)})


def loose_edge(places, seed, many, inward, y=0.0, long=1.0):
    """Fibres pulled out by the tear. `places(t)` gives points along the edge."""
    rng = np.random.default_rng(seed)
    paths = []
    for t in rng.uniform(0, 1, many):
        x, z = places(t)
        heading = inward + math.pi + rng.normal(0, 0.95)
        turns = heading + np.cumsum(rng.normal(0, 0.16, 9) + rng.normal(0, 0.10))
        length = min(rng.lognormal(0.35, 0.6), 7.0) * 0.001 * long
        steps = np.stack([np.cos(turns), rng.normal(0, 0.25) * np.ones(9), np.sin(turns)], -1) * length / 9
        start = np.array([x + math.cos(inward) * 0.0012, y, z + math.sin(inward) * 0.0012])
        paths.append(start + np.concatenate([[[0, 0, 0]], np.cumsum(steps, axis=0)]))
    stage.strands("Torn fibres", paths, 0.000018, matter.loose_fibre())


def dim_room(strength=0.10):
    stage.plane("Room", 6, 4, (0, -1.6, 0), matter.plaster(colour=(0.40, 0.37, 0.44)), turn=(math.pi / 2, 0, 0))
    stage.world((0.41, 0.42, 0.54), strength)


def first_sheet():
    """The sheet of the first two trials: one torn foot, clouds in the pulp."""
    foot = lambda x: -0.118 + 0.0045 * stage.ripples(x, 0 * x, 0.11, 5) + 0.012 * x / 0.15
    side = lambda z: 0.142 + 0.0030 * stage.ripples(z, 0 * z, 0.09, 8)
    paper = matter.washi("Trial paper", through=(0.60, 0.572, 0.520), body=0.85, cloudiness=0.95, torn=True, weather=0.85, relief=1.2)
    hung_sheet("Sheet", 0.42, 0.46, paper, lambda x, z: np.minimum(z - foot(x), side(z) - x), at=(0, 0, 0.09), bow=0.010, cockle=0.0022, seed=1)
    loose_edge(lambda t: (-0.21 + 0.348 * t, 0.09 + float(foot(np.array(-0.21 + 0.348 * t)))), 3, 700, math.pi / 2)
    loose_edge(lambda t: (float(side(np.array(-0.110 + 0.38 * t))), 0.09 - 0.110 + 0.38 * t), 4, 500, math.pi)


def study_01():
    """First try. Too much light, not enough paper."""
    first_sheet()
    dim_room(0.09)
    stage.area("Behind", (0.078, -0.040, 0.030), (0.078, 0, 0.030), 0.020, 0.150, WARM, shape="DISK")
    stage.area("Window", (0.9, 1.0, 0.5), (0, 0, 0), (0.5, 0.9), 3.4, COOL)
    stage.camera((0.110, 0.62, 0.012), (0.100, 0, 0.022), 150, stop=11, focus=(0.09, 0, 0.02), size=(4, 5), roll=-3.0)


def study_02():
    """The same paper, the light a hand further back. Now it looks like weather."""
    first_sheet()
    dim_room(0.09)
    stage.area("Behind", (-0.055, -0.20, -0.020), (-0.050, 0, 0.045), 0.07, 0.95, WARM, shape="DISK", spread=110)
    stage.area("Window", (0.9, 1.0, 0.5), (0, 0, 0), (0.5, 0.9), 5.5, COOL)
    stage.camera((0.040, 0.80, 0.110), (-0.012, 0, 0.098), 108, stop=8, focus=(0, 0, 0.1), size=(1, 1), roll=2.0)


def study_03():
    """Noor says this one is fog. Torn sheets, one behind the other."""
    rng = np.random.default_rng(21)
    count = 7
    for k in range(count):
        level = 0.112 - 0.040 * k + rng.normal(0, 0.004)
        big, small, lean = rng.uniform(0.012, 0.026), rng.uniform(0.003, 0.006), rng.normal(0, 0.12)
        phase = rng.uniform(0, 6, 3)

        def ridge(x, level=level, big=big, small=small, lean=lean, phase=phase, k=k):
            hills = big * (np.sin(x * 19 + phase[0]) * 0.6 + np.sin(x * 41 + phase[1]) * 0.4)
            return level + hills + lean * x + small * stage.ripples(x, 0 * x, 0.05, 60 + k)

        paper = matter.washi(f"Fog.{k}", through=(0.61, 0.590, 0.555), body=0.66, cloudiness=0.65, torn=True, weather=0.22, offset=(0.17 * k, 0.31 * k))
        y = -0.055 + 0.0135 * k
        hung_sheet(f"Sheet.{k}", 0.40, 0.46, paper, lambda x, z, ridge=ridge: ridge(x) - z, at=(0, y, 0), bow=rng.normal(0, 0.003), cockle=0.0012, seed=k + 2)
        loose_edge(lambda t, ridge=ridge: (-0.20 + 0.40 * t, float(ridge(np.array(-0.20 + 0.40 * t)))), 30 + k, 380, -math.pi / 2, y=y, long=0.8)
    back = matter.washi("Fog", through=(0.66, 0.62, 0.55), body=0.55, cloudiness=0.5, weather=0.30, offset=(0.5, 0.1))
    hung_sheet("Sky", 0.46, 0.52, back, lambda x, z: 0 * x + 1, at=(0, -0.075, 0), seed=11)
    stage.world((0.41, 0.42, 0.54), 0.13)
    stage.area("Behind", (0.045, -0.34, 0.110), (0.030, 0, 0.060), 0.16, 2.6, WARM, shape="DISK")
    stage.area("Window", (-0.9, 1.1, 0.2), (0, 0, -0.12), (0.7, 0.9), 6.0, COOL)
    stage.camera((0.0, 0.92, 0.0), (0.0, 0, -0.004), 108, stop=5.6, focus=(0, 0.012, 0), size=(4, 5))


def study_04():
    """Nearly. The paper of the lamp, folded into a fan."""
    folds, reach = 9, 0.44
    start, end = math.radians(-24), math.radians(38)
    columns, rows = folds * 26 + 1, 420
    part = np.linspace(0, 1, columns)
    t = np.linspace(0.10, 1, rows)[:, None]
    angle = start + (end - start) * part
    wave = part * folds
    zigzag = 1 - 2 * np.abs((wave % 2) - 1)
    r = reach * t
    x, z = r * np.cos(angle), r * np.sin(angle)
    y = 0.054 * r * zigzag + 0.0010 * stage.ripples(x, z, 0.12, 4)
    grid = np.stack([x - 0.215, y, z - 0.012], -1)
    gap = np.abs(wave - np.round(wave)) * r * (end - start) / folds
    crease = np.broadcast_to((np.abs(wave - np.round(wave)) < 1e-6) & (wave > 0.5) & (wave < folds - 0.5), r.shape[:1] + (columns,))
    sheets = matter.washi("Lamp paper", through=(0.52, 0.487, 0.425), crease=0.75, cloudiness=0.95, torn=True)
    rim = 0.400 + 0.004 * stage.ripples(angle * 0.3, 0 * angle, 0.09, 3) - r
    stage.sheet("Fan", grid, sheets, uv=np.stack([x, z], -1), values={"fold": gap, "rim": np.broadcast_to(rim, x.shape)}, sharp=crease)
    dim_room(0.10)
    stage.area("Behind", (-0.13, -0.17, -0.10), (-0.02, 0, 0.02), (0.10, 0.10), 2.2, WARM)
    stage.area("Window", (0.55, 0.65, 0.55), (0, 0, 0), (0.35, 0.60), 5.5, COOL)
    stage.camera((0.19, 0.64, -0.10), (0.022, 0, 0.010), 74, stop=5.0, focus=(0.02, 0, 0.0))


def paperclip(material, place):
    """The usual clip, bent from one piece of wire."""
    path = [(0.0038, 0.0095)]
    turn = lambda cx, cy, r, a, b, n=14: [(cx + r * math.cos(q), cy + r * math.sin(q)) for q in np.linspace(math.radians(a), math.radians(b), n)]
    path += [(0.0038, 0.0240)] + turn(0.0, 0.0240, 0.0038, 0, 180) + [(-0.0038, 0.0060)] + turn(-0.0005, 0.0045, 0.0033, 180, 360)
    path += [(0.0028, 0.0205)] + turn(0.0002, 0.0205, 0.0026, 0, 180) + [(-0.0024, 0.0095)]
    flat = stage.smooth_path(np.array(path), 500)
    clip = stage.tube("Clip", np.c_[flat, 0 * flat[:, :1]], 0.00046, material, sides=16)
    clip.matrix_world = place
    return clip


def study_05():
    """The last one before they stopped testing and made a lamp: a sheet over a wire, held by a paperclip."""
    shape = Shape(height=0.170, rise=5.0, hinge=0.150, root=40.0, droop=30.0)
    paper = matter.washi("Lamp paper", cloudiness=1.0, torn=True, crease=0.4)
    for side in (-1, 1):
        run, out = np.meshgrid(np.linspace(-0.006, 0.156, 260), np.linspace(0, 0.112, 190))
        wobble = 0.0022 * stage.ripples(run, out, 0.11, 12 + side) * np.clip(out / 0.03, 0, 1)
        grid = moth.on_wing(shape, side, run, out, wobble)
        tear = lambda v, s: 0.0020 * stage.ripples(v, 0 * v, 0.05, s)
        rim = np.minimum(np.minimum(run + tear(out, 1 + side), 0.150 - run + tear(out, 5 + side)), 0.106 + tear(run, 9 + side) - out)
        uv = np.stack([run + 0.3, side * out], -1)
        flip = (lambda f: f) if side > 0 else (lambda f: f[:, ::-1])
        stage.sheet("Half", flip(grid), paper, uv=flip(uv), values={"rim": flip(rim), "fold": flip(out + 0.0002)})
    steel, g = stage.material("Steel wire")
    g.surface(g.metal(**{"Base Color": (0.62, 0.61, 0.62), "Edge Tint": (0.8, 0.8, 0.8), "Roughness": 0.24}))
    tail, along, up = moth.spine(shape)
    base = np.array([0, tail[1] - 0.030, 0.0])
    wire = np.concatenate([[base + (0, 0, 0.012), base + (0.001, 0, 0.07), base + (0, 0.001, 0.140)], [tail - along * 0.012 - up * 0.0010], [tail + along * s - up * 0.0012 for s in np.linspace(0.01, 0.158, 7)]])
    stage.tube("Wire", stage.smooth_path(wire, 300), 0.0013, steel, sides=20)
    block = matter.timber("Offcut", light=(0.30, 0.235, 0.19), dark=(0.15, 0.105, 0.085), along="X", rings=260, per_board=False)
    stage.box("Offcut", (0.052, 0.044, 0.021), (0.001, base[1] - 0.002, 0.0105), block, edge=0.0012, turn=(0, 0, 0.14))
    bulb = matter.glow("Bulb", (1.0, 0.62, 0.32), 900.0)
    stage.lathe("Bulb", [(0, -0.0045), (0.0030, -0.003), (0.0042, 0), (0.0030, 0.003), (0, 0.0045)], bulb, at=tail + along * 0.082 - up * 0.026, sides=32)
    over = moth.on_wing(shape, 1, 0.118, 0.0)
    out = moth.on_wing(shape, 1, 0.118, 0.012) - over
    out /= np.linalg.norm(out)
    face = np.cross(along, out)
    face = face if face @ up > 0 else -face
    frame = Matrix((np.cross(out, face), out, face)).transposed().to_4x4()
    frame.translation = over - out * 0.0065 + face * 0.0011
    paperclip(steel, frame)
    stage.plane("Desk", 5, 4, (0, 0, 0), linoleum((0.105, 0.092, 0.115)))
    stage.plane("Wall", 6, 4, (0, -1.3, 1.2), matter.plaster(colour=(0.36, 0.335, 0.40)), turn=(math.pi / 2, 0, 0))
    scrap = matter.washi("Scrap", cloudiness=0.9, torn=True)
    for x, y, turn, wide in ((0.150, 0.075, 0.5, 0.060), (-0.165, -0.10, -0.9, 0.085)):
        u, v = np.meshgrid(np.linspace(-0.5, 0.5, 90), np.linspace(-0.5, 0.5, 90))
        a, b = u * wide, v * wide * 0.72
        edge = np.minimum(np.minimum(a + wide * 0.46, wide * 0.44 - a), np.minimum(b + wide * 0.31, wide * 0.32 - b)) + 0.0028 * stage.ripples(a, b, 0.045, int(abs(x) * 1000))
        lift = 0.0008 + 0.010 * np.clip(u + 0.1 * v, 0, 1) ** 2 * wide / 0.06
        c, s = math.cos(turn), math.sin(turn)
        stage.sheet("Scrap", np.stack([x + a * c - b * s, y + a * s + b * c, lift], -1), scrap, uv=np.stack([a + x, b + y], -1), values={"rim": edge})
    stage.world((0.41, 0.42, 0.56), 0.035)
    stage.area("Window", (-1.5, 0.2, 1.1), (0, -0.4, 0.15), (0.6, 1.2), 8.0, COOL)
    stage.camera((0.36, 0.72, 0.205), (0.0, -0.01, 0.128), 80, stop=4.0, focus=tail + along * 0.13, size=(2, 3))
