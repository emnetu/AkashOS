"""Moth, the lamp.

One brass rod rises from a turned foot, bends once and becomes the pin of a hinge.
Two paper wings turn on that pin and fold like a moth at rest. By day they hang
nearly closed. As the light outside goes, they lift, and an opal tube under the
spine lights them from within. Seen from the side it is a lamp. Seen from above
it is a moth, and the brass is its body.

Each wing is a full sheet with a smaller torn sheet laminated behind it, which
evens out the light. In daylight it hardly shows. Lit, it draws the band that a
moth carries across its wing.

Axes: the spine runs along +Y from tail to head, wings go out along X, Z is up.
"""

import math
from dataclasses import dataclass, replace

import numpy as np
from mathutils import Matrix, Vector

from . import matter
from .stage import bevel, box, lathe, mesh, moved, sheet, smooth_path, strands, tube

# The wing laid flat, in metres: along the spine from its middle (head is +), then out from it.
WING = (
    (0.074, 0.010), (0.085, 0.040), (0.098, 0.082), (0.106, 0.126), (0.100, 0.164), (0.074, 0.190),
    (0.034, 0.200), (-0.010, 0.190), (-0.048, 0.163), (-0.074, 0.124), (-0.087, 0.082), (-0.086, 0.042), (-0.074, 0.010),
)  # fmt: skip


@dataclass(frozen=True)
class Shape:
    height: float = 0.345  # the pin above the table, at its tail
    rise: float = 9.0  # degrees the spine climbs towards the head
    hinge: float = 0.148
    rod: float = 0.0035
    leaf: float = 0.0135
    bend: float = 0.034
    foot: float = 0.054
    foot_tall: float = 0.0115
    foot_back: float = 0.026
    root: float = 24.0  # degrees below level where a wing leaves the hinge
    droop: float = 34.0  # further degrees it bends by its rim
    pleats: int = 9
    pleat_depth: float = 0.0036
    wing: tuple = WING
    bands: tuple = (0.70,)  # where the inner sheets end, as a share of the wing


FOLDED = Shape(root=60.0, droop=20.0, pleat_depth=0.0064)  # pleats deepen as the wings close


def spine(shape):
    """The hinge line: its tail, its direction, and which way is up from it."""
    climb = math.radians(shape.rise)
    along = np.array([0, math.cos(climb), math.sin(climb)])
    up = np.array([0, -math.sin(climb), math.cos(climb)])
    tail = np.array([0, -shape.hinge / 2, shape.height])
    return tail, along, up


def along_curve(part, points):
    """Reads a smooth curve through a few (part, value) points."""
    curve = smooth_path(points, 600)
    return np.interp(part, curve[:, 0], curve[:, 1])


def girth(part):
    """Radius of the hinge barrel, tail to head. It swells like a body."""
    return along_curve(part, [(0, 0.0045), (0.25, 0.0052), (0.5, 0.0059), (0.75, 0.0062), (1, 0.0056)])


def shoulder(part, width):
    """How far a leaf reaches past the barrel, tail to head."""
    points = [(0, 0.05), (0.06, 0.22), (0.2, 0.50), (0.4, 0.80), (0.6, 0.99), (0.75, 1.02), (0.88, 0.86), (0.96, 0.55), (1, 0.28)]
    return width * along_curve(part, points)


def on_wing(shape, side, run, out, lift=0.0):
    """A point `run` along the spine and `out` along the bent paper, `lift` off its face."""
    tail, along, up = spine(shape)
    run, out, lift = (np.asarray(v, float) for v in (run, out, lift))
    start, turn = math.radians(shape.root), math.radians(shape.droop)
    # Paper bends in one direction only, a little more near the hinge than at the rim.
    steps = np.linspace(0, 0.30, 900)
    share = np.clip(steps / 0.200, 0, 1.4)
    angle = start + turn * (1.35 * share - 0.35 * share**2)
    across = np.concatenate([[0], np.cumsum(np.cos(angle[:-1]) * np.diff(steps))])
    down = np.concatenate([[0], np.cumsum(np.sin(angle[:-1]) * np.diff(steps))])
    x, z, a = (np.interp(out, steps, f) for f in (across, down, angle))
    x, z = x + lift * np.sin(a), z - lift * np.cos(a)
    return tail + run[..., None] * along + (x * side)[..., None] * np.array([1.0, 0, 0]) - z[..., None] * up


def wing_radius(shape, angles):
    """Distance from the middle of the hinge to the rim, at each angle from the head."""
    curve = smooth_path(shape.wing, 1200)
    return np.interp(angles, np.arctan2(curve[:, 1], curve[:, 0]), np.hypot(curve[:, 0], curve[:, 1]))


def relief(shape, part, t, out, seed):
    """How far the sheet stands off its smooth curve: folds and a little wandering."""
    wave = part * shape.pleats
    zigzag = 1 - 2 * np.abs((wave % 2) - 1)
    # Both die away at the hinge, where the brass holds the sheet flat.
    hold = np.clip((out - shape.leaf * 1.3) / 0.06, 0, 1) ** 1.2
    fold = shape.pleat_depth * zigzag * np.sin(np.pi * np.clip(part, 0.02, 0.98)) ** 0.5
    rng = np.random.default_rng(seed)
    wander = sum(
        rng.normal(0, 0.0006) * np.sin(part * k * math.pi + rng.uniform(0, 6)) * np.sin(t * m * 1.5 + rng.uniform(0, 6))
        for k in (1, 2, 3)
        for m in (1, 2, 3)
    )
    return (fold + wander) * hold


def paper(name, shape, side, material, fine=1, seed=1):
    """One wing. Creases fan out from the hinge like veins."""
    columns, rows = shape.pleats * 12 * fine + 1, 90 * fine
    first, last = (math.atan2(p[1], p[0]) for p in (shape.wing[0], shape.wing[-1]))
    part = np.linspace(0, 1, columns)
    angles = first + (last - first) * part
    radius = wing_radius(shape, angles)
    rim_run, rim_out = radius * np.cos(angles), radius * np.sin(angles)
    half = shape.hinge / 2
    root_run, root_out = half * (1 - 2 * part) * 0.97, np.full(columns, 0.0036)
    t = np.linspace(0, 1, rows)[:, None]
    run, out = root_run + (rim_run - root_run) * t, root_out + (rim_out - root_out) * t

    wave = part * shape.pleats
    grid = on_wing(shape, side, run + half, out, relief(shape, part, t, out, seed))

    spacing = np.hypot(np.gradient(run, axis=1), np.gradient(out, axis=1)) * (columns - 1) / shape.pleats
    gap = np.abs(wave - np.round(wave)) * spacing
    gap[:, (wave < 0.5) | (wave > shape.pleats - 0.5)] = 0.01
    at_fold = np.abs(wave - np.round(wave)) < 1e-6
    crease = np.broadcast_to(at_fold & (wave > 0.5) & (wave < shape.pleats - 0.5), run.shape)
    rho, turn = np.hypot(run, out), np.arctan2(out, run)
    full = wing_radius(shape, turn)
    values = {"fold": gap, "rim": (full - rho)}
    for i, band in enumerate(shape.bands):
        # The smaller sheet follows the wing, but leans a little towards the head.
        values[f"band{i}"] = full * (band + 0.05 * np.cos(turn - 0.9)) - rho
    flip = (lambda f: f) if side > 0 else (lambda f: f[:, ::-1])
    uv = np.stack([run + (0.31 if side > 0 else 0.93), out + 0.17 * seed], -1)
    return sheet(name, flip(grid), material, uv=flip(uv), values={k: flip(v) for k, v in values.items()}, sharp=flip(crease))


def rod(shape, material):
    tail, along, up = spine(shape)
    climb = math.radians(shape.rise)
    end = tail - along * 0.013
    turn = np.linspace(0, math.pi / 2 - climb, 40)
    middle = (turn[1:] + turn[:-1]) / 2
    steps = np.stack([0 * middle, np.sin(middle), np.cos(middle)], -1) * shape.bend * np.diff(turn)[:, None]
    curve = np.concatenate([np.zeros((1, 3)), np.cumsum(steps, axis=0)])
    curve += end - curve[-1]
    base = np.array([0, curve[0, 1], shape.foot_tall])
    stem = base + np.linspace(0, 1, 30)[:, None] * (curve[0] - base)
    front = end + np.linspace(0, 1, 40)[1:, None] * (along * (shape.hinge + 0.026))
    tube("Rod", np.concatenate([stem[:-1], curve, front]), shape.rod, material, sides=64)
    return base


def hinge(shape, material, turned):
    """Knuckles threaded on the rod, a leaf for each wing, screws, and the turned head."""
    tail, along, up = spine(shape)
    axis = tuple(along)
    count, gap, inner, c = 9, 0.0004, shape.rod + 0.0001, 0.0004
    step = shape.hinge / count
    for i in range(count):
        run = np.array([gap / 2, gap / 2 + c, step / 2, step - gap / 2 - c, step - gap / 2])
        r = girth((i * step + run) / shape.hinge) - np.array([c, 0, -0.00008, 0, c])
        profile = [(inner, run[0]), *zip(r, run), (inner, run[-1])]
        lathe(f"Knuckle.{i}", profile, turned, at=tail + along * (i * step), axis=axis, sides=128, sharp=30)
    r = girth(0) * 1.04
    collar = [(inner, 0), (r - c, 0), (r, c), (r, 0.0062 - c), (r - c, 0.0062), (inner, 0.0062)]
    lathe("Collar", collar, turned, at=tail - along * 0.0068, axis=axis, sides=96)
    for side in (-1, 1):
        leaf(shape, side, material)
    head(shape, material)


def leaf_frame(shape, side):
    tail, along, up = spine(shape)
    angle = math.radians(shape.root)
    out = np.array([side * math.cos(angle), 0, 0]) - math.sin(angle) * up
    face = np.array([side * math.sin(angle), 0, 0]) + math.cos(angle) * up
    return tail, along, out, face


def leaf(shape, side, material):
    """Two thin plates with the paper held between them, shaped like a shoulder."""
    tail, along, out, face = leaf_frame(shape, side)
    part = np.linspace(0, 1, 260)
    reach = girth(part) * 0.9 + shoulder(part, shape.leaf)
    length = shape.hinge - 0.0008
    rim = np.concatenate([np.c_[part * length, reach], [[length, 0.0030], [0, 0.0030]]])
    # Built flat in its own frame, so its brushing runs along the metal.
    frame = Matrix((along, out, face)).transposed().to_4x4()
    frame.translation = tail
    for lift, thick in ((0.00072, 0.0010), (-0.00072, 0.0010)):
        n = len(rim)
        points = np.concatenate([np.c_[rim, np.full(n, lift + thick / 2)], np.c_[rim, np.full(n, lift - thick / 2)]])
        faces = [tuple(range(n)), tuple(range(2 * n - 1, n - 1, -1))] + [(i, n + i, n + (i + 1) % n, (i + 1) % n) for i in range(n)]
        plate = mesh("Leaf", points, faces, material)
        plate.data.set_sharp_from_angle(angle=math.radians(30))
        plate.matrix_world = frame
        bevel(plate, 0.00018, 3, angle=50)
    rng = np.random.default_rng(5 if side > 0 else 9)
    for where in (0.36, 0.58, 0.80):
        spot = tail + along * shape.hinge * where + out * (girth(where) + shoulder(where, shape.leaf) * 0.50) + face * 0.00122
        screw(spot, face, rng.uniform(0, math.pi), material)


def screw(at, axis, turn, material):
    """A slotted, slightly domed screw head."""
    r, tall = 0.0019, 0.00055
    dome = [(0, tall), (r * 0.5, tall * 0.93), (r * 0.82, tall * 0.70), (r, tall * 0.28), (r, -0.0004)]
    top = lathe("Screw", dome[::-1], material, sides=64, at=at, axis=tuple(axis), sharp=40)
    slot = box("Slot", (r * 2.4, r * 0.34, tall * 1.1), material=None, edge=0)
    slot.matrix_world = top.matrix_world @ Matrix.Rotation(turn, 4, "Z") @ Matrix.Translation((0, 0, tall))
    cut = top.modifiers.new("Slot", "BOOLEAN")
    cut.object, cut.operation = slot, "DIFFERENCE"
    slot.hide_render = True


def head(shape, material):
    """A knurled knob that sets how stiffly the wings turn, with a dark lens that watches the light."""
    tail, along, up = spine(shape)
    at = tail + along * (shape.hinge + 0.0011)
    r, tall = 0.0066, 0.0105
    around = np.linspace(0, 2 * math.pi, 360, endpoint=False)
    rows = [
        (shape.rod, 0, 0), (r - 0.0007, 0, 0), (r, 0.0007, 1), (r, tall - 0.0034, 1), (r - 0.0004, tall - 0.0029, 0),
        (r - 0.0006, tall - 0.0007, 0), (r - 0.0014, tall, 0), (0.0032, tall, 0), (0.0030, tall - 0.0008, 0),
    ]  # fmt: skip
    grid = [[((rr - k * 0.00024 * (0.5 + 0.5 * math.cos(a * 60))) * math.cos(a), (rr - k * 0.00024 * (0.5 + 0.5 * math.cos(a * 60))) * math.sin(a), h) for a in around[::-1]] for rr, h, k in rows]
    knob = sheet("Head", grid, material, closed=True)
    knob.data.set_sharp_from_angle(angle=math.radians(30))
    knob.matrix_world = Matrix.Translation(at) @ Vector((0, 0, 1)).rotation_difference(Vector(along)).to_matrix().to_4x4()
    lens = [(0.0031, tall - 0.0010), (0.0029, tall - 0.0002), (0.0022, tall + 0.0004), (0.0012, tall + 0.0007), (0.0, tall + 0.0008)]
    lathe("Lens", lens, matter.dark_glass(), at=at, axis=tuple(along), sides=64)


def foot(shape, material, at):
    """A turned disc, heavier than it looks, set back so the wings stand over it."""
    r, tall = shape.foot, shape.foot_tall
    profile = [(0, tall), (r - 0.0016, tall), (r - 0.0005, tall - 0.0005), (r, tall - 0.0016), (r, 0.0018), (r - 0.0012, 0.0006), (r - 0.0030, 0.0)]
    lathe("Foot", profile[::-1], material, sides=256, at=(0, at[1] + shape.foot_back, 0))
    ring = [(shape.rod, 0.0050), (0.0052, 0.0050), (0.0060, 0.0042), (0.0060, 0.0)]
    lathe("Ferrule", ring[::-1], material, sides=96, at=(0, at[1], tall))


def light(shape, material, caps):
    """An opal tube with brass ends, so the brightest thing you see is the paper."""
    tail, along, up = spine(shape)
    r, start, end = 0.0052, 0.016, shape.hinge - 0.016
    centre = tail - up * (0.0062 + r + 0.0050)
    cap, c = 0.0075, 0.0007
    glass = [(r, 0), (r, end - start - 2 * cap)]
    lathe("Tube", glass, material, sides=64, at=centre + along * (start + cap), axis=tuple(along))
    R = r + 0.0006
    ring = [(0, 0), (R - c * 2, 0), (R - c * 0.6, c * 0.6), (R, c * 2), (R, cap - c), (R - c * 0.4, cap), (r - 0.0004, cap)]
    lathe("Cap", ring, caps, sides=96, at=centre + along * start, axis=tuple(along))
    lathe("Cap", ring, caps, sides=96, at=centre + along * end, axis=tuple(-along))
    for run in (start + cap / 2, end - cap / 2):
        tube("Post", [centre + along * run, centre + along * run + up * 0.0120], 0.0011, caps, sides=24)


def fuzz(shape, side, material, count=900, seed=8):
    """Fibres that escape the rim of the paper. Only a close-up can see them."""
    rng = np.random.default_rng(seed)
    first, last = (math.atan2(p[1], p[0]) for p in (shape.wing[0], shape.wing[-1]))
    paths = []
    for _ in range(count):
        a = rng.uniform(first, last)
        r = float(wing_radius(shape, a))
        here = np.array([r * math.cos(a), r * math.sin(a)])
        ahead = float(wing_radius(shape, a + 0.01))
        rim = np.array([ahead * math.cos(a + 0.01), ahead * math.sin(a + 0.01)]) - here
        heading = math.atan2(rim[1], rim[0]) - math.pi / 2 + rng.normal(0, 0.9)
        length = min(rng.lognormal(-0.35, 0.55), 3.2) * 0.001
        turns = heading + np.cumsum(rng.normal(0, 0.10, 8) + rng.normal(0, 0.10))
        steps = np.stack([np.cos(turns), np.sin(turns)], -1) * length / 8
        flat = here - [math.cos(heading) * 0.0006, math.sin(heading) * 0.0006] + np.concatenate([[[0, 0]], np.cumsum(steps, axis=0)])
        rise = np.linspace(0, rng.normal(0, 0.35), 9) * length
        rise += relief(shape, (a - first) / (last - first), 1.0, here[1], 2 if side > 0 else 3)
        paths.append(on_wing(shape, side, flat[:, 0] + shape.hinge / 2, flat[:, 1], rise))
    strands("Fuzz", paths, 0.0000085, material)


def cord(start, away, path, material):
    """The cord leaves the foot at the back and then lies where the scene puts it."""
    start, away = np.array([*start, 0.0040]), np.array([*away, 0.0])
    route = [start, start + away * 0.022 - [0, 0, 0.0013], *[(x, y, 0.0025) for x, y in path]]
    tube("Cord", smooth_path(route, 900), 0.0023, material, sides=24)


def build(shape=Shape(), at=(0, 0), turn=0.0, lit=30.0, cord_path=None, warm=(1.0, 0.60, 0.29), fine=1, metal=None, turned=None, sheets=None, tube_material=None, cord_material=None):
    """Puts the whole lamp together, standing on z = 0 and turned about its middle."""
    metal = metal or matter.brass(along="X", age=0.2)
    turned = turned or matter.brass("Turned brass", along="turned", age=0.2)
    sheets = sheets or matter.washi(crease=0.8, bands=len(shape.bands), band_body=0.7)
    with moved(at=(*at, 0), turn=turn):
        base = rod(shape, metal)
        foot(shape, turned, base)
        hinge(shape, metal, turned)
        light(shape, tube_material or matter.opal(strength=lit, colour=warm), metal)
        for side in (1, -1):
            paper("Wing", shape, side, sheets, fine=fine, seed=2 if side > 0 else 3)
    if cord_path is not None:
        spin = np.array([[math.cos(math.radians(turn)), -math.sin(math.radians(turn))], [math.sin(math.radians(turn)), math.cos(math.radians(turn))]])
        start = np.array(at) + spin @ np.array([0, base[1] + shape.foot_back - shape.foot + 0.004])
        cord(start, spin @ np.array([0, -1.0]), cord_path, cord_material or matter.cloth())


__all__ = ["FOLDED", "Shape", "build", "fuzz", "leaf_frame", "on_wing", "replace", "spine"]
