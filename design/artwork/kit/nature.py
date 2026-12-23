"""Things found outside: maples, clipped azaleas, ferns, cedar boughs, moss, and split stone.

Runs inside Blender. Every plant is a few small meshes used many times over. A leaf
lies in the XY plane with its base at the origin and its tip one unit along +X.
"""

import math

import numpy as np

from . import stage


def foliage(name, colours, through=0.55, shine=0.30):
    """Leaves in a run of colours. A point value `tint` picks one, and each copy leans its own way."""
    made, g = stage.material(name)
    pick = g.plus(g.times(g.value("tint"), 0.62), g.times(g.object().outputs["Random"], 0.38))
    tone = g.ramp(pick, [(i / (len(colours) - 1), colour) for i, colour in enumerate(colours)])
    both = g.both()
    g.feed(both.inputs[0], g.diffuse(Color=g.mix((0, 0, 0), tone, 1 - through * 0.5)))
    # Light that has been through a leaf is yellower than light that bounced off it.
    g.feed(both.inputs[1], g.translucent(Color=g.mix((0, 0, 0), g.mix(tone, (1.0, 0.86, 0.42), 0.55, "MULTIPLY"), through * 1.5)))
    skin = g.blend(Factor=g.times(g.fresnel(IOR=1.42).outputs[0], shine))
    g.feed(skin.inputs[1], both)
    g.feed(skin.inputs[2], g.gloss(Color=(1, 1, 1), Roughness=0.42))
    g.surface(skin)
    return made


# Shapes of single leaves: points and triangles


def fan(rim, droop=0.0, fold=0.0):
    """Triangles from the base of a leaf to its outline."""
    rim = np.asarray(rim, float)
    points = np.concatenate([[[0, 0]], rim])
    far = np.hypot(points[:, 0], points[:, 1])
    points = np.c_[points, -droop * far**2 - fold * np.abs(points[:, 1])]
    return points, np.array([(0, i, i + 1) for i in range(1, len(rim))])


def maple_leaf():
    lobes, step, notch = (1.0, 0.92, 0.66, 0.36), math.radians(41), 0.34
    rim = [(-0.10, -0.07)]
    for i in range(-3, 4):
        a, r = i * step, lobes[abs(i)]
        rim.append((r * math.cos(a), r * math.sin(a)))
        if i < 3:
            b, deep = a + step / 2, notch * (lobes[abs(i)] + lobes[abs(i + 1)]) / 1.9
            rim.append((deep * math.cos(b), deep * math.sin(b)))
    return fan([*rim, (-0.10, 0.07)], droop=0.16, fold=0.05)


def small_leaf(wide=0.40):
    """A plain pointed oval, creased along its middle."""
    return fan([(0.25, -wide * 0.42), (0.62, -wide * 0.40), (1.0, 0.0), (0.62, wide * 0.40), (0.25, wide * 0.42)], droop=0.12, fold=-0.35)


def needle(wide=0.07):
    return np.array([[0, -wide, 0], [0, wide, 0], [1.0, 0, 0.10]]), np.array([(0, 1, 2)])


# Turning and gathering


def turns(roll, pitch, yaw):
    """Rotation matrices for arrays of angles, in the order Blender uses."""
    (a, b, c), (d, e, f) = (np.cos(v) for v in (roll, pitch, yaw)), (np.sin(v) for v in (roll, pitch, yaw))
    rows = [[c * b, c * e * d - f * a, c * e * a + f * d], [f * b, f * e * d + c * a, f * e * a - c * d], [-e, b * d, b * a]]
    return np.moveaxis(np.array([np.broadcast_arrays(*row) for row in rows]), 2, 0)


def standing(normals, spin):
    """Angles that point +Z along each normal, then spin about it."""
    n = normals / np.linalg.norm(normals, axis=1, keepdims=True)
    side = np.cross(np.where(np.abs(n[:, 2:]) < 0.95, [[0, 0, 1.0]], [[1.0, 0, 0]]), n)
    side /= np.linalg.norm(side, axis=1, keepdims=True)
    other = np.cross(n, side)
    x = side * np.cos(spin)[:, None] + other * np.sin(spin)[:, None]
    y = np.cross(n, x)
    return np.arctan2(y[:, 2], n[:, 2]), np.arcsin(np.clip(-x[:, 2], -1, 1)), np.arctan2(x[:, 1], x[:, 0])


def gather(name, shape, at, angles, size, material, tint):
    """One mesh of many leaves."""
    points, faces = shape
    at, size = np.asarray(at, float), np.broadcast_to(np.asarray(size, float), (len(at),))
    spread = np.einsum("nij,mj->nmi", turns(*angles), points) * size[:, None, None] + at[:, None]
    index = faces[None] + (np.arange(len(at)) * len(points))[:, None, None]
    return stage.mesh(name, spread.reshape(-1, 3), index.reshape(-1, faces.shape[1]), material, smooth=False, values={"tint": np.repeat(tint, len(points))})


def rows(at, angles, size):
    """Places for `stage.scatter`: x, y, z, three angles and a size."""
    at = np.asarray(at, float)
    return np.column_stack([at, *(np.broadcast_to(a, (len(at),)) for a in angles), np.broadcast_to(size, (len(at),))])


def limbs(name, paths, radii, material, sides=8):
    """Many tapering branches as one mesh."""
    around = np.linspace(0, 2 * math.pi, sides, endpoint=False)
    points, faces, base = [], [], 0
    for path, radius in zip(paths, radii):
        path = np.asarray(path, float)
        _, across, up = stage.frames(path)
        ring = np.cos(around)[None, :, None] * across[:, None] + np.sin(around)[None, :, None] * up[:, None]
        points.append((path[:, None] + ring * np.asarray(radius)[:, None, None]).reshape(-1, 3))
        index = base + np.arange(len(path) * sides).reshape(len(path), sides)
        after = np.roll(index, -1, axis=1)
        faces.append(np.stack([index[:-1], after[:-1], after[1:], index[1:]], -1).reshape(-1, 4))
        base += len(path) * sides
    return stage.mesh(name, np.concatenate(points), np.concatenate(faces), material)


# Plants


def maple_spray(name, seed, material):
    """The end of a twig: leaves in pairs, lying in one flat tier."""
    rng = np.random.default_rng(seed)
    at, yaw = [], []
    for branch, (turn, long) in enumerate(((0.0, 0.34), (0.62, 0.20), (-0.55, 0.22), (0.95, 0.13), (-0.98, 0.12))):
        start = np.array([0.045 * branch, 0.0])
        for s in np.arange(0.03, long, 0.030):
            for side in (-1, 1):
                at.append([*(start + s * np.array([math.cos(turn), math.sin(turn)])), -0.16 * s])
                yaw.append(turn + side * rng.uniform(0.6, 1.3))
        at.append([*(start + long * np.array([math.cos(turn), math.sin(turn)])), -0.16 * long])
        yaw.append(turn)
    n = len(at)
    at = np.array(at) + rng.normal(0, 1, (n, 3)) * (0.006, 0.006, 0.010)
    angles = rng.normal(0, 0.30, n), rng.normal(0.30, 0.28, n), np.array(yaw) + rng.normal(0, 0.2, n)
    return gather(name, maple_leaf(), at, angles, rng.uniform(0.026, 0.042, n), material, rng.uniform(0, 1, n))


def maple(at, tall, seed, bark, limb_count=4):
    """A garden maple: a short trunk, a few limbs that rise and level off, foliage in tiers.

    Makes the wood and returns places for its sprays.
    """
    rng = np.random.default_rng(seed)
    paths, radii, sprays = [], [], []

    def grow(start, yaw, climb, end_climb, long, thick, steps, wander):
        t = np.linspace(0, 1, steps)
        yaws = yaw + np.cumsum(rng.normal(0, wander, steps)) - rng.normal(0, wander)
        climbs = climb + (end_climb - climb) * t**0.7
        way = np.stack([np.cos(climbs) * np.cos(yaws), np.cos(climbs) * np.sin(yaws), np.sin(climbs)], -1)
        path = start + np.concatenate([[[0, 0, 0]], np.cumsum(way[:-1] * long / (steps - 1), axis=0)])
        paths.append(path)
        radii.append(thick * (1 - 0.72 * t))
        return path, yaws

    scale = tall / 3.6
    trunk, _ = grow(np.array([*at[:2], at[2] - 0.15]), rng.uniform(0, 6.3), 1.35, 1.15, 1.25 * scale, 0.085 * scale, 12, 0.05)
    first = rng.uniform(0, 6.3)
    for k in range(limb_count):
        root = trunk[-1 - (k % 3)]
        long = rng.uniform(1.7, 2.4) * scale
        limb, limb_yaw = grow(root, first + k * 2 * math.pi / limb_count + rng.normal(0, 0.25), rng.uniform(0.85, 1.15), rng.uniform(0.10, 0.35), long, 0.046 * scale, 16, 0.07)
        for i in range(4, 16):
            left = 1 - i / 17
            for side in (-1, 1) if i > 5 else (rng.choice((-1, 1)),):
                bough, bough_yaw = grow(limb[i], limb_yaw[i] + side * rng.uniform(0.7, 1.2), 0.20, rng.uniform(-0.12, 0.10), long * (0.22 + 0.36 * left) * rng.uniform(0.8, 1.2), 0.015 * scale, 9, 0.10)
                for j in range(1, 9):
                    for way in (-1, 1):
                        twig = bough_yaw[j] + way * rng.uniform(0.2, 1.0)
                        sprays.append([*(bough[j] + rng.normal(0, 0.035, 3)), rng.normal(0, 0.18), rng.normal(0.12, 0.16), twig, rng.uniform(0.95, 1.45)])
        sprays.append([*limb[-1], 0, 0.1, limb_yaw[-1], 1.1])
    limbs("Maple", paths, radii, bark)
    return np.array(sprays)


def leaf_patch(name, seed, material, many=170, radius=0.115, leaf=0.024):
    """A palm-sized piece of the outside of a clipped shrub."""
    rng = np.random.default_rng(seed)
    far, around = radius * np.sqrt(rng.uniform(0, 1, many)), rng.uniform(0, 6.3, many)
    at = np.stack([far * np.cos(around), far * np.sin(around), rng.normal(0, 0.012, many)], -1)
    angles = rng.normal(0, 0.5, many), rng.normal(-0.55, 0.45, many), rng.uniform(0, 6.3, many)
    return gather(name, small_leaf(0.46), at, angles, rng.uniform(0.7, 1.3, many) * leaf, material, rng.uniform(0, 1, many))


def dome(at, size, seed, squash=0.72, patch=0.115, cover=2.6, uneven=0.045):
    """Places for leaf patches over a clipped shrub, and a dark core so nothing shows through."""
    rng = np.random.default_rng(seed)
    n = int(cover * 2 * size**2 / patch**2)
    z = np.linspace(-0.12, 1, n)
    around = np.arange(n) * 2.39996
    flat = np.sqrt(np.clip(1 - z**2, 0, 1))
    way = np.stack([flat * np.cos(around), flat * np.sin(around), z], -1)
    lump = 1 + uneven * stage.ripples(way[:, 0] * 2 + way[:, 2], way[:, 1] * 2 - way[:, 2], 1.6, seed)
    normals = way / (1, 1, squash)
    core, g = stage.material("Shrub core")
    g.surface(g.diffuse(Color=(0.012, 0.016, 0.008)))
    turn = np.linspace(0, math.pi / 2, 16)
    stage.lathe("Core", [(size * 0.93 * math.cos(a), size * 0.93 * squash * math.sin(a)) for a in turn], core, sides=40, at=at)
    return rows(at + way * (size, size, size * squash) * lump[:, None], standing(normals + rng.normal(0, 0.12, (n, 3)), rng.uniform(0, 6.3, n)), rng.uniform(0.9, 1.15, n) * patch / 0.115)


def crown(at, wide, tall, seed, clumps=46, each=34, patch=0.115):
    """Places for leaf patches over the crown of a tree: many small uneven clumps, with sky between them."""
    rng = np.random.default_rng(seed)
    way = rng.normal(0, 1, (clumps, 3))
    way /= np.linalg.norm(way, axis=1, keepdims=True)
    # Most clumps sit towards the outside, where the light is, and the lowest ones are missing.
    centre = way * rng.uniform(0.35, 1.0, clumps)[:, None] ** 0.6 * (wide, wide, tall * 0.5)
    centre[:, 2] = np.maximum(centre[:, 2], -0.36 * tall) + tall * 0.5
    size = wide * rng.uniform(0.20, 0.36, clumps)
    out = rng.normal(0, 1, (clumps, each, 3)) + (0, 0, 0.35)
    out /= np.linalg.norm(out, axis=2, keepdims=True)
    spots = centre[:, None] + out * (size[:, None] * rng.uniform(0.75, 1.1, (clumps, each)))[..., None] * (1, 1, 0.72)
    normals = (out + rng.normal(0, 0.35, out.shape)).reshape(-1, 3)
    n = clumps * each
    return rows(np.asarray(at) + spots.reshape(-1, 3), standing(normals, rng.uniform(0, 6.3, n)), rng.uniform(0.8, 1.25, n) * patch / 0.115)


def moss_tuft(name, seed, material, many=210, radius=0.026, tall=0.0062):
    """A cushion of moss, all short stems."""
    rng = np.random.default_rng(seed)
    far, around = radius * np.sqrt(rng.uniform(0, 1, many)), rng.uniform(0, 6.3, many)
    height = 0.9 * tall * (1 - (far / radius) ** 2)
    at = np.stack([far * np.cos(around), far * np.sin(around), height - 0.002], -1)
    lean = np.clip(0.75 * far / radius + rng.normal(0, 0.22, many), -0.2, 1.3)
    return gather(name, needle(), at, (0 * around, lean - math.pi / 2, around + rng.normal(0, 0.5, many)), rng.uniform(0.6, 1.2, many) * tall, material, rng.uniform(0, 1, many))


def fern(name, seed, material):
    """Arching fronds from one crown. Each side leaf is itself cut into teeth."""
    rng = np.random.default_rng(seed)
    at, angles, size, tint = [], [[], [], []], [], []
    for k in range(rng.integers(8, 12)):
        turn, reach, rise = k * 2.4 + rng.normal(0, 0.3), rng.uniform(0.34, 0.62), rng.uniform(0.20, 0.42)
        t = np.linspace(0.08, 1, 58)
        out, up = reach * t, rise * np.sin(t * 2.2) - 0.17 * t**3
        slope = np.arctan2(np.gradient(up), np.gradient(out))
        age = rng.uniform(0, 0.8)
        for i in range(len(t)):
            wide = 0.108 * math.sin(math.pi * t[i] ** 0.66) ** 0.75 * (1 - 0.25 * t[i]) + 0.004
            for side in (-1, 1):
                yaw = side * (1.25 - 0.25 * t[i]) + rng.normal(0, 0.05)
                at.append((out[i] * math.cos(turn), out[i] * math.sin(turn), up[i]))
                for list_, value in zip(angles, (side * 0.10, 0.28 - slope[i] * math.cos(yaw) + rng.normal(0, 0.05), turn + yaw)):
                    list_.append(value)
                size.append(wide)
                tint.append(np.clip(age + rng.normal(0, 0.08), 0, 1))
    edge = [(x + (0.022 if i % 2 else 0), (0.115 if i % 2 else 0.050) * (1 - x**1.7) + 0.003) for i, x in enumerate(np.linspace(0.03, 1, 21))]
    shape = fan([(x, -y) for x, y in edge] + [(x, y) for x, y in edge[-2::-1]], droop=0.20, fold=-0.25)
    return gather(name, shape, at, [np.array(a) for a in angles], np.array(size), material, np.array(tint))


def cedar_bough(name, seed, material, long=1.0):
    """A drooping bough of Japanese cedar: ropes of short curved needles."""
    rng = np.random.default_rng(seed)
    at, angles, size, tint = [], [], [], []
    for s in np.linspace(0.06, 1, 26):
        spine = np.array([s * long, 0, -0.26 * long * s**1.8])
        for side in (-1, 1):
            for _ in range(4):
                turn = side * rng.uniform(0.10, 1.25) * (1.1 - 0.4 * s)
                reach = long * rng.uniform(0.16, 0.34) * (1.15 - 0.75 * s)
                n = int(reach / 0.0020)
                t = np.linspace(0, 1, n)
                bend = turn + t * rng.normal(0, 0.35)
                fall = -rng.uniform(0.1, 1.1) * reach * t**1.6 + 0.16 * reach * np.clip(t - 0.6, 0, 1)
                rope = spine + np.stack([reach * t * np.cos(bend), reach * t * np.sin(bend), fall], -1)
                around = np.arange(n) * 2.4 + rng.uniform(0, 6)
                at.append(rope)
                angles.append(np.stack([around, -0.45 * np.cos(around), bend + 0.45 * np.sin(around)], -1))
                size.append(rng.uniform(0.013, 0.020, n) * (1.1 - 0.45 * t))
                tint.append(np.clip(rng.uniform(0, 0.7) + 0.3 * t, 0, 1))
    angles = np.concatenate(angles).T
    return gather(name, needle(0.12), np.concatenate(at), angles, np.concatenate(size), material, np.concatenate(tint))


def fallen(name, seed, material, shape=None):
    """One dry leaf, curled up at its edges."""
    rng = np.random.default_rng(seed)
    points, faces = shape or maple_leaf()
    points = points.copy()
    far = np.hypot(points[:, 0], points[:, 1])
    points[:, 2] = 0.30 * far**2 * rng.uniform(0.4, 1.1) * np.cos(np.arctan2(points[:, 1], points[:, 0]) * 2 + rng.uniform(0, 6)) + 0.10 * far
    return stage.mesh(name, points, [tuple(f) for f in faces], material, smooth=False, values={"tint": np.full(len(points), rng.uniform(0, 1))})


# Stone


def lumps(points, size, seed, waves=36, rough=0.55):
    """Smooth random relief in space, about 1 high, its broadest swells `size` across."""
    rng = np.random.default_rng(seed)
    total, weight = np.zeros(points.shape[:-1]), 0.0
    for _ in range(waves):
        octave = rng.uniform(0, 3.4)
        way = rng.normal(0, 1, 3)
        strength = rough**octave
        total += strength * np.cos(points @ (way / np.linalg.norm(way) * 2 * math.pi / size * 2**octave) + rng.uniform(0, 6.3))
        weight += strength**2
    return total / math.sqrt(weight / 2) / 2


def split_stone(name, size, seed, material, fine=0.008, edge=0.016, rough=1.0):
    """A block split from the quarry: flat faces, edges chipped here and there, top worn by feet."""
    half = np.asarray(size, float) / 2
    points, faces, base = [], [], 0
    for axis in range(3):
        a, b = (axis + 1) % 3, (axis + 2) % 3
        n, m = (max(4, int(2 * half[k] / fine)) for k in (a, b))
        u, v = np.meshgrid(np.linspace(-1, 1, n), np.linspace(-1, 1, m), indexing="ij")
        for way in (-1, 1):
            grid = np.empty((n, m, 3))
            grid[..., axis], grid[..., a], grid[..., b] = way * half[axis], u * half[a], v * half[b]
            index = base + np.arange(n * m).reshape(n, m)
            quad = np.stack([index[:-1, :-1], index[1:, :-1], index[1:, 1:], index[:-1, 1:]], -1).reshape(-1, 4)
            points.append(grid.reshape(-1, 3))
            faces.append(quad if way > 0 else quad[:, ::-1])
            base += n * m
    p = np.concatenate(points)
    # Faces lean and swell a little, so no two stones share a line.
    p = p + 0.010 * rough * np.stack([lumps(p * (1, 1, 1.0), 0.55, seed * 7 + k) for k in range(3)], -1)
    # Where a chip came away the edge is rounder.
    chip = edge * (1 + 1.6 * np.clip(lumps(p, 0.16, seed * 7 + 3), -0.35, 1.2))
    inner = np.clip(p, -half + chip[:, None], half - chip[:, None])
    out = p - inner
    far = np.linalg.norm(out, axis=1, keepdims=True)
    way = out / np.maximum(far, 1e-9)
    p = inner + way * np.minimum(far, chip[:, None])
    p = p + way * (0.0030 * rough * lumps(p, 0.07, seed * 7 + 4) + 0.0013 * rough * lumps(p, 0.022, seed * 7 + 5))[:, None]
    # Years of feet: the middle of the tread is lower and smoother than its ends.
    worn = np.clip(1 - (p[:, 0] / half[0]) ** 2, 0, 1) * np.clip(1 - (p[:, 1] / half[1]) ** 2, 0, 1) * (p[:, 2] > 0)
    p[:, 2] -= 0.010 * worn * min(1.0, half[0] / 0.35)
    thing = stage.mesh(name, p, np.concatenate(faces), material)
    # The six faces were made apart. Joined, their edges shade as one stone.
    weld = thing.modifiers.new("Weld", "WELD")
    weld.merge_threshold = 0.0002
    return thing


def weathered(name, dark, light, moss=0.6, wet=0.0):
    """Old granite: grey on grey, freckled with lichen, moss wherever water stands and nobody treads."""
    made, g = stage.material(name)
    place = g.geometry().outputs["Position"]
    up = g.split(Vector=g.geometry().outputs["Normal"]).outputs["Z"]
    cloud = g.noise(Vector=place, Scale=5.5, Detail=8, Roughness=0.64).outputs["Factor"]
    grit = g.noise(Vector=place, Scale=260, Detail=3, Roughness=0.7).outputs["Factor"]
    pits = g.voronoi(Vector=place, Scale=150).outputs["Distance"]
    tone = g.mix(dark, light, g.plus(g.fit(cloud, 0.32, 0.68, 0, 0.62), g.fit(grit, 0.34, 0.66, 0, 0.38)))
    spots = g.fit(g.noise(Vector=place, Scale=17, Detail=7, Roughness=0.72).outputs["Factor"], 0.565, 0.60)
    tone = g.mix(tone, tuple(min(1, c * 1.9) for c in light), g.times(spots, 0.42))
    damp = g.noise(Vector=place, Scale=2.6, Detail=7, Roughness=0.62).outputs["Factor"]
    green = g.times(g.fit(damp, 0.62 - 0.26 * moss, 0.70 - 0.20 * moss, 0, 1, smooth=True), g.fit(up, -0.6, 0.97, 1.0, 0.45))
    fuzz = g.noise(Vector=place, Scale=420, Detail=3, Roughness=0.75).outputs["Factor"]
    tone = g.mix(tone, g.mix((0.030, 0.040, 0.010), (0.105, 0.125, 0.030), g.fit(fuzz, 0.35, 0.65)), g.times(green, 0.92))
    height = g.plus(g.times(cloud, 0.0055), g.plus(g.times(grit, 0.0011), g.plus(g.times(pits, 0.0016), g.times(g.times(green, fuzz), 0.0045))))
    dry = g.plus(g.fit(cloud, 0.3, 0.7, 0.72 - 0.38 * wet, 0.52 - 0.30 * wet), g.times(green, 0.3))
    g.surface(g.principled(**{"Base Color": tone, "Roughness": dry, "Normal": g.bump(Strength=0.9, Distance=1.0, Height=height)}))
    return made
