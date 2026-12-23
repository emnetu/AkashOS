"""A weekend by the sea. Milky daylight first, then a hill, then the last of the blue through a train window."""

import math

import numpy as np
from mathutils import Matrix

from kit import matter, nature, stage

from .props import clear_glass, leather, linen, shoe


def footprint(x, y, shod=False):
    """How deep a left foot presses, 0 to 1. Heel at the origin, toes towards +y, metres."""
    blob = lambda cx, cy, rx, ry, power=2.0: np.clip(1 - (np.abs((x - cx) / rx) ** power + np.abs((y - cy) / ry) ** power), 0, 1) ** 0.9
    if shod:
        return np.maximum(np.maximum(blob(0, 0.040, 0.034, 0.046, 3), blob(0.004, 0.185, 0.046, 0.085, 2.4)), 0.7 * blob(-0.002, 0.10, 0.030, 0.07, 3))
    sole = np.maximum(blob(0, 0.030, 0.029, 0.036), blob(0.004, 0.172, 0.043, 0.036))
    sole = np.maximum(sole, 0.75 * blob(-0.014, 0.100, 0.021, 0.075, 2.6))
    toes = [(0.028, 0.226, 0.0125, 0.0155), (0.006, 0.229, 0.0090, 0.0115), (-0.011, 0.223, 0.0080, 0.0100), (-0.025, 0.213, 0.0075, 0.0090), (-0.037, 0.200, 0.0070, 0.0080)]
    for toe in toes:
        sole = np.maximum(sole, 0.9 * blob(*toe))
    return sole


def waterline(x):
    """Where the last wave stopped."""
    return 5.1 + 0.55 * np.sin(x * 0.34 + 0.6) + 0.22 * np.sin(x * 0.93 + 2.0) + 0.05 * np.sin(x * 2.7) + 0.10 * x


def walk(path, stride=0.62, width=0.085, seed=1, size=1.0, shod=False):
    """Places feet along a path: (x, y, heading, left or right, depth, size, shod)."""
    rng = np.random.default_rng(seed)
    curve = stage.smooth_path(path, 800)
    length = np.concatenate([[0], np.cumsum(np.hypot(*np.diff(curve, axis=0).T))])
    steps = []
    for i, at in enumerate(np.arange(0.1, length[-1] - 0.1, stride)):
        x, y = (np.interp(at, length, curve[:, k]) for k in (0, 1))
        ax, ay = (np.interp(at + 0.05, length, curve[:, k]) for k in (0, 1))
        heading = math.atan2(ay - y, ax - x) - math.pi / 2
        side = 1 if i % 2 else -1
        x, y = x + side * width * math.cos(heading), y + side * width * math.sin(heading)
        steps.append((x + rng.normal(0, 0.012), y + rng.normal(0, 0.02), heading + rng.normal(0, 0.05) - side * 0.07, side, rng.uniform(0.7, 1.15), size, shod))
    return steps


def kamakura_01():
    """The sea at half past ten. Two pairs of shoes, and two people who are not in the picture."""
    slope = 0.030
    feet = walk([(-0.50, -0.6), (-0.72, 0.6), (-0.86, 1.75)], stride=0.66, seed=6, shod=True)
    feet += walk([(-0.05, -0.7), (-0.16, 0.5), (-0.36, 1.60)], stride=0.60, seed=7, size=0.9, shod=True)
    feet += walk([(-0.80, 1.95), (-0.52, 3.0), (-0.10, 4.3), (0.12, 5.6), (0.20, 7.0)], seed=2)
    feet += walk([(-0.30, 1.82), (0.10, 2.9), (0.62, 4.1), (0.86, 5.4), (0.96, 6.8)], stride=0.56, seed=5, size=0.92)

    def sand_height(x, y):
        height = (waterline(x) - y) * slope
        height = np.where(y > waterline(x), height * 1.4, height)
        loose = np.clip((height - 0.060) / 0.05, 0, 1)
        # The last wave left the wet sand flat. Only the dry sand is dented.
        height += 0.0045 * stage.ripples(x, y, 1.7, 3) + 0.0030 * loose * stage.ripples(x, y, 0.42, 9)
        for fx, fy, heading, side, depth, size, shod in feet:
            near = (np.abs(x - fx) < 0.26) & (np.abs(y - fy) < 0.34)
            if not near.any():
                continue
            dx, dy = (x[near] - fx) / size, (y[near] - fy) / size
            c, s = math.cos(-heading), math.sin(-heading)
            across, ahead = (dx * c - dy * s) * side * -1, dx * s + dy * c + 0.12
            press = footprint(across, ahead, shod)
            # Sand that is pushed out stands up around the foot.
            wide = footprint(across / 1.22, (ahead - 0.12) / 1.10 + 0.12, shod)
            fade = np.clip((waterline(np.array(fx)) + 0.45 - fy) / 0.9, 0.0, 1.0)
            soft = 0.45 + 0.55 * np.clip(((waterline(np.array(fx)) - fy) * slope - 0.060) / 0.05, 0, 1)
            height[near] += fade * depth * soft * (0.0060 * np.clip(wide - press, 0, 1) - 0.0165 * press)
        return height

    ground = lambda x, y: float(sand_height(np.array([[x]]), np.array([[y]]))[0, 0])
    hide, stacked = leather("Leather", (0.062, 0.027, 0.016), 0.6, shine=0.12), leather("Stacked sole", (0.050, 0.030, 0.022), 0.5)
    canvas, rubber = linen("Canvas", (0.52, 0.485, 0.43), weave=2600, thin=0.0), leather("Rubber", (0.42, 0.39, 0.35), 0.55)
    for left, x, y, turn in ((True, -0.985, 1.80, 1.50), (False, -0.865, 1.835, 1.38)):
        shoe((x, y, ground(x, y) - 0.004), turn, left, hide, stacked, long=0.285, rise=1.08)
    for left, x, y, turn in ((True, -0.500, 1.66, 1.72), (False, -0.385, 1.70, 1.45)):
        shoe((x, y, ground(x, y) - 0.004), turn, left, canvas, rubber, long=0.245, slim=0.93)

    wet_sand, g = stage.material("Wet sand")
    spot = g.coords().outputs["Object"]
    patch = g.noise(Vector=g.mapping(Vector=spot, Scale=(0.7, 1.6, 1)), Scale=1.0, Detail=5, Roughness=0.55, Distortion=0.5).outputs["Factor"]
    dry = g.fit(g.plus(g.value("above"), g.fit(patch, 0.3, 0.7, -0.011, 0.011)), 0.058, 0.100, 0, 1, smooth=True)
    grains = g.noise(Vector=spot, Scale=340, Detail=3, Roughness=0.8).outputs["Factor"]
    dents = g.noise(Vector=spot, Scale=7, Detail=12, Roughness=0.66).outputs["Factor"]
    wet = g.mix((0.115, 0.102, 0.100), (0.165, 0.147, 0.143), g.fit(patch, 0.3, 0.7))
    loose = g.mix((0.27, 0.238, 0.212), (0.43, 0.385, 0.345), g.plus(g.fit(grains, 0.32, 0.68, 0, 0.62), g.fit(dents, 0.3, 0.7, 0, 0.38)))
    tone = g.mix(wet, loose, dry)
    # Here and there a crumb of shell or of something darker.
    crumb = g.voronoi(Vector=spot, Scale=46).outputs
    luck = g.split(Vector=crumb["Color"]).outputs
    fleck = g.times(g.fit(luck["X"], 0.84, 0.85), g.fit(crumb["Distance"], 0.06, 0.11, 1, 0))
    tone = g.mix(tone, g.mix((0.055, 0.048, 0.050), (0.66, 0.62, 0.58), g.fit(luck["Y"], 0.60, 0.61)), g.times(fleck, 0.85))
    relief = g.plus(g.times(dents, 0.030), g.plus(g.times(grains, 0.0011), g.times(fleck, 0.0010)))
    bump = g.bump(Strength=g.fit(dry, 0, 1, 0.035, 0.9), Distance=1.0, Height=relief)
    g.surface(g.principled(**{"Base Color": tone, "Roughness": g.fit(dry, 0, 0.7, 0.13, 0.85), "Specular IOR Level": g.fit(dry, 0, 1, 0.75, 0.2), "Normal": bump}))

    # One sheet, finer where the lens is close, that carries on well under the water.
    y = np.concatenate([np.arange(0.7, 6.6, 0.0062), np.arange(6.6, 16, 0.035)])
    y, fan = np.meshgrid(y, np.linspace(-1, 1, 1500), indexing="ij")
    x = 0.2 + fan * (0.5 + 0.66 * (y + 2.05))
    z = sand_height(x, y)
    stage.sheet("Sand", np.stack([x, y, z], -1), wet_sand, values={"above": z})

    sea(sand_height)
    milky_sky()
    stage.camera((0.35, -2.05, 1.56), (0.12, 7.5, 0.42), 31, stop=5.6, focus=(-0.6, 1.9, 0), size=(16, 9), clip=(0.05, 9000))


def sea(sand_height):
    """Thin water running up the sand, foam where it stopped, and small waves behind it."""
    y = np.concatenate([np.arange(3.6, 12, 0.03), 12 * 1.012 ** np.arange(0, 555)])
    fan = np.linspace(-1, 1, 1500)
    y, fan = np.meshgrid(y, fan, indexing="ij")
    x = fan * (4.6 + 0.95 * y)
    far = np.clip((y - 6.0) / 14, 0, 1)
    z = 0.012 * far * stage.ripples(x, y * 2.2, 5.0, 7, waves=50) + 0.0018 * stage.ripples(x, y * 1.6, 0.55, 8)
    # Low waves coming in: long uneven ridges, broken here and there.
    broken, trail = np.zeros_like(y), np.zeros_like(y)
    step = lambda v, a, b: np.clip((v - a) / (b - a), 0, 1) ** 2 * (3 - 2 * np.clip((v - a) / (b - a), 0, 1))
    for at, tall, seed, white in ((9.6, 0.050, 3, 0.0), (16.0, 0.17, 4, 1.0), (25.0, 0.21, 5, 0.75), (39.0, 0.27, 6, 0.9), (62.0, 0.32, 9, 0.8), (98.0, 0.36, 12, 0.7)):
        stretch = 1 + at / 25
        bow = at + 1.0 * stretch * stage.ripples(x, 0 * x, 13 * stretch, seed) + 0.16 * stage.ripples(x, 0 * x, 1.7, seed + 1) + 0.07 * x
        swell = np.clip(0.50 + 0.70 * stage.ripples(x, 0 * x, 9.0 * stretch, seed + 2), 0.04, 1.2)
        d = (y - bow) / stretch**0.5
        z += tall * swell * np.where(d < 0, np.exp(-((d / 0.30) ** 2)), np.exp(-((d / 1.7) ** 2)))
        # Along the crest the break comes and goes, at every scale.
        torn = swell + 0.30 * stage.ripples(x, 0 * x, 2.1 * stretch, seed + 3) + 0.22 * stage.ripples(x, 0 * x, 0.55 * stretch, seed + 4)
        roll = white * step(torn, 0.62, 1.05)
        reach = 0.06 + 0.42 * roll * (0.5 + 0.5 * stage.ripples(x, 0 * x, 0.8 * stretch, seed + 5))
        broken = np.maximum(broken, roll * step(d, -0.36, -0.24) * (1 - step(d, reach - 0.12, reach + 0.16)))
        ragged = np.clip(0.5 + 0.6 * stage.ripples(x, 3.0 * y, 1.6 * stretch, seed + 6), 0, 1)
        trail = np.maximum(trail, 0.44 * roll * ragged * step(d, -0.2, 0.1) * np.exp(-((np.clip(d, 0, None) / 1.4) ** 2)))
    shore = y - waterline(x)
    thin = 1 - step(shore, 0.05, 0.9)
    z = z * (1 - thin) + (sand_height(x, y) + 0.0012) * thin

    water, g = stage.material("Water")
    spot = g.coords().outputs["Object"]
    small = g.noise(Vector=g.mapping(Vector=spot, Scale=(3.0, 7.0, 1)), Scale=1, Detail=5, Roughness=0.55).outputs["Factor"]
    depth = g.value("shore")
    ruffle = g.bump(Strength=0.5, Distance=g.fit(depth, 0.5, 9.0, 0.0015, 0.055), Height=small)
    glaze = g.blend(Factor=g.fresnel(IOR=1.33, Normal=ruffle).outputs[0])
    tint = g.fit(depth, 0.0, 7.0, 0, 1, smooth=True)
    body = g.blend(Factor=tint)
    g.feed(body.inputs[1], g.clear(Color=(0.90, 0.93, 0.93)))
    g.feed(body.inputs[2], g.diffuse(Color=g.mix((0.24, 0.27, 0.29), (0.13, 0.175, 0.215), g.fit(depth, 6, 60))))
    g.feed(glaze.inputs[1], body)
    g.feed(glaze.inputs[2], g.gloss(Color=(1, 1, 1), Roughness=g.fit(depth, 2, 60, 0.03, 0.20), Normal=ruffle))
    # Foam: bubbles gather into lace, thick at the edge and torn open behind it.
    warp = g.vector("ADD", spot, g.vector("SCALE", g.noise(Vector=spot, Scale=2.4, Detail=4).outputs["Color"]))
    g.feed(warp.node.inputs[1].links[0].from_node.inputs["Scale"], 0.32)
    lace = lambda scale: g.voronoi(Vector=g.mapping(Vector=warp, Scale=(1.0, 1.35, 1)), Scale=scale, feature="DISTANCE_TO_EDGE").outputs["Distance"]
    grain = g.noise(Vector=spot, Scale=55, Detail=5, Roughness=0.7).outputs["Factor"]
    amount = g.plus(g.value("foam"), g.fit(grain, 0.3, 0.7, -0.16, 0.16))
    big = g.fit(g.math("SUBTRACT", lace(3.4), g.times(amount, 0.30)), -0.02, 0.02, 1, 0)
    fine = g.fit(g.math("SUBTRACT", lace(11.0), g.times(amount, 0.42)), -0.03, 0.03, 1, 0)
    solid = g.fit(amount, 0.50, 0.86, 0, 1, smooth=True)
    tumble = g.noise(Vector=g.mapping(Vector=spot, Scale=(3.0, 7.0, 1)), Scale=1, Detail=7, Roughness=0.68).outputs["Factor"]
    solid = g.math("MAXIMUM", solid, g.fit(g.plus(g.value("broken"), g.fit(tumble, 0.3, 0.7, -0.55, 0.35)), 0.38, 0.66, 0, 1, smooth=True))
    foam = g.math("MAXIMUM", solid, g.times(g.math("MAXIMUM", big, g.times(fine, 0.75)), g.fit(amount, 0.04, 0.28, 0, 0.92, smooth=True)))
    froth = g.bump(Strength=0.8, Distance=0.02, Height=g.plus(foam, g.times(grain, 0.5)))
    top = g.blend(Factor=foam)
    g.feed(top.inputs[1], glaze)
    g.feed(top.inputs[2], g.diffuse(Color=(0.80, 0.80, 0.81), Normal=froth))
    whole = g.blend(Factor=g.fit(depth, -0.02, 0.02, 0, 1))
    g.feed(whole.inputs[1], g.clear())
    g.feed(whole.inputs[2], top)
    g.surface(whole)

    uneven = 0.5 + 0.5 * stage.ripples(x, y * 0.3, 1.3, 14)
    wash = np.exp(-(((shore - 0.03) / 0.085) ** 2)) * (0.55 + 0.6 * uneven)
    back = 0.42 * np.exp(-(((shore - 0.75) / 0.75) ** 2)) * np.clip(0.2 + 0.9 * uneven, 0, 1)
    second = 0.62 * np.exp(-(((shore - 2.1 - 0.3 * np.sin(x * 0.7)) / 0.22) ** 2)) * np.clip(0.25 + uneven, 0, 1)
    foam = np.maximum.reduce([wash, back, second, trail]) * np.where(shore > -0.02, 1, 0)
    surface = stage.sheet("Sea", np.stack([x, y, z + 0.0015], -1), water, values={"shore": shore, "foam": foam, "broken": broken})
    surface.visible_shadow = False


def milky_sky():
    """High thin cloud: brightest where the sun is behind it, a headland and an island half dissolved."""
    g, out = stage.world()
    way = g.split(Vector=g.coords().outputs["Generated"]).outputs
    up = way["Z"]
    base = g.ramp(g.fit(up, -0.02, 0.75), [(0.0, (0.80, 0.755, 0.765)), (0.10, (0.86, 0.80, 0.785)), (0.35, (0.74, 0.74, 0.82)), (1.0, (0.50, 0.545, 0.70))])
    veil = g.noise(Vector=g.mapping(Vector=g.coords().outputs["Generated"], Scale=(1.6, 1.6, 9.0), Rotation=(0.05, 0.10, 0)), Scale=1.6, Detail=6, Roughness=0.55, Distortion=0.6).outputs["Factor"]
    sky = g.mix(base, (0.93, 0.90, 0.90), g.fit(veil, 0.38, 0.75, 0, 0.55, smooth=True))
    toward = g.vector("DOT_PRODUCT", g.coords().outputs["Generated"], (0.42, 0.72, 0.55))
    shine = g.math("POWER", g.math("MAXIMUM", toward, 0.0), 9.0)
    g.feed(out.inputs["Surface"], g.background(Color=g.mix(sky, (1.70, 1.42, 1.06), g.times(shine, 0.85)), Strength=1.0))
    stage.sun("Sun", (-0.42, -0.72, -0.55), 0.9, (1.0, 0.90, 0.76), softness=9)
    for at, far, wide, tall, tone, seed in ((-620, 2300, 900, 92, (0.60, 0.585, 0.665), 3), (-1250, 3600, 1300, 150, (0.69, 0.665, 0.72), 5), (980, 4200, 260, 62, (0.70, 0.675, 0.725), 8)):
        x = np.linspace(-1, 1, 700)
        top = np.clip(1 - np.abs(x) ** 2.4, 0, 1) ** 0.75 * (0.72 + 0.28 * stage.ripples(x, 0 * x, 0.9, seed)) + 0.020 * stage.ripples(x, 0 * x, 0.03, seed + 1)
        top = np.maximum(top, 0) * tall
        n = len(x)
        points = np.concatenate([np.c_[at + x * wide, np.full(n, far), top], np.c_[at + x * wide, np.full(n, far), np.full(n, -20.0)]])
        stage.mesh("Headland", points, [(i, n + i, n + i + 1, i + 1) for i in range(n - 1)], stage.glow("Far land", tone, 1.0))


# The hill


def path_middle(y):
    return 0.75 * np.sin(0.23 * y + 0.35) - 0.26 + 0.012 * np.clip(y, 0, None) ** 1.5


def lantern(at, stone, turn=0.3):
    """A garden lantern: six-sided, squat, older than the path."""
    def six(profile, z, sides=6):
        thing = stage.lathe("Lantern", profile, stone, sides=sides, sharp=20)
        thing.matrix_world = stage.place((at[0], at[1], at[2] + z), (0, 0, turn))
        stage.bevel(thing, 0.008, 3, angle=25)

    six([(0, 0), (0.25, 0), (0.25, 0.09), (0.19, 0.15), (0, 0.15)], 0)
    six([(0, 0), (0.105, 0), (0.090, 0.30), (0.105, 0.62), (0, 0.62)], 0.14, 40)
    six([(0, 0), (0.12, 0), (0.24, 0.09), (0.24, 0.14), (0, 0.14)], 0.75)
    for k in range(6):
        a = turn + math.pi / 3 * k
        stage.box("Lantern post", (0.055, 0.055, 0.24), (at[0] + 0.155 * math.cos(a), at[1] + 0.155 * math.sin(a), at[2] + 1.0), stone, edge=0.008, turn=(0, 0, a))
    six([(0, 0), (0.17, 0), (0.17, 0.03), (0, 0.03)], 1.11)
    six([(0, 0), (0.30, 0.0), (0.345, 0.035), (0.33, 0.065), (0.20, 0.115), (0.10, 0.185), (0.05, 0.20), (0, 0.20)], 1.13)
    six([(0, 0), (0.045, 0.0), (0.075, 0.05), (0.055, 0.10), (0.0, 0.15)], 1.31, 40)


def kamakura_02():
    """The long way up. Noor had called it the short way."""
    rng = np.random.default_rng(44)
    tread, rise = 0.44, 0.168
    climb = lambda y: np.maximum(y, -4) * rise / tread
    stone = nature.weathered("Step stone", (0.070, 0.068, 0.066), (0.225, 0.216, 0.205), moss=0.66, wet=0.55)

    ground, g = stage.material("Forest floor")
    place = g.geometry().outputs["Position"]
    patch = g.noise(Vector=place, Scale=0.9, Detail=6, Roughness=0.62).outputs["Factor"]
    twigs = g.noise(Vector=g.mapping(Vector=place, Scale=(30, 55, 30)), Scale=1, Detail=5, Roughness=0.7, Distortion=1.5).outputs["Factor"]
    litter = g.mix((0.050, 0.034, 0.026), (0.150, 0.098, 0.068), g.fit(twigs, 0.3, 0.7))
    moss = g.mix((0.040, 0.050, 0.018), (0.098, 0.112, 0.040), g.fit(twigs, 0.3, 0.7))
    g.surface(g.diffuse(Color=g.mix(litter, moss, g.fit(patch, 0.44, 0.58)), Normal=g.bump(Strength=1.0, Distance=0.03, Height=twigs)))

    def land(x, y):
        off = x - path_middle(y)
        left, right = np.clip(-off - 0.80, 0, None), np.clip(off - 0.80, 0, None)
        bank = 1.25 * left**0.85 * np.clip(left / 0.35, 0, 1) - 0.42 * right
        return climb(y) - 0.10 + bank + 0.10 * stage.ripples(x, y, 2.6, 5) * np.clip(np.abs(off) - 0.7, 0, 1) + 0.02 * stage.ripples(x, y, 0.4, 6)

    x, y = np.meshgrid(np.linspace(-16, 18, 700), np.concatenate([np.linspace(-4, 9, 420), np.linspace(9.05, 48, 380)]))
    stage.sheet("Hill", np.stack([x, y, land(x, y)], -1), ground)

    widths = (0.40, 0.55, 0.70, 0.85, 1.0, 1.15)
    blocks = [nature.split_stone(f"Block.{k}", (widths[k % 6], 0.54, 0.24), 70 + k, stone, fine=0.0095) for k in range(18)]
    for block in blocks:
        block.location = (0, 0, -60)
    for i in range(-5, 74):
        y = i * tread
        middle, wide = float(path_middle(np.array(y))), rng.uniform(1.44, 1.62)
        ahead = float(path_middle(np.array(y + 0.2)) - path_middle(np.array(y - 0.2))) / 0.4
        cuts = [0, *np.sort(rng.choice((0.30, 0.36, 0.44, 0.56, 0.63, 0.70), 1, replace=False)), 1] if rng.random() < 0.72 else [0, 0.32, 0.67, 1]
        for a, b in zip(cuts, cuts[1:]):
            long = wide * (b - a) - 0.012
            fit = int(np.argmin(np.abs(np.array(widths) - long)))
            block = blocks[fit + 6 * rng.integers(3)]
            at = (middle - wide / 2 + wide * (a + b) / 2, y + rng.normal(0, 0.016) - ahead * wide * ((a + b) / 2 - 0.5), climb(np.array(y)) - 0.105 + rng.normal(0, 0.006))
            flip = math.pi * rng.integers(2)
            stage.copies("Step", block, [stage.place(at, (rng.normal(0, 0.012), rng.normal(0, 0.014), flip - math.atan(ahead) + rng.normal(0, 0.018)), (long / widths[fit], 1, 1))])

    bark, g = stage.material("Cedar bark")
    spot = g.coords().outputs["Object"]
    strips = g.noise(Vector=g.mapping(Vector=spot, Scale=(26, 26, 1.1)), Scale=1, Detail=6, Roughness=0.65, Distortion=0.4).outputs["Factor"]
    low = g.split(Vector=g.coords().outputs["Object"]).outputs["Z"]
    wood = g.mix((0.045, 0.034, 0.031), (0.185, 0.140, 0.122), g.fit(strips, 0.32, 0.68))
    g.surface(g.diffuse(Color=g.mix(wood, (0.075, 0.088, 0.034), g.times(g.fit(low, 0.0, 1.8, 0.65, 0), g.fit(strips, 0.35, 0.6))), Normal=g.bump(Strength=1.0, Distance=0.035, Height=strips)))
    needles = nature.foliage("Cedar needles", [(0.022, 0.036, 0.015), (0.046, 0.062, 0.024), (0.105, 0.082, 0.034)], shine=0.10)
    boughs = [nature.cedar_bough(f"Bough.{k}", 120 + k, needles) for k in range(6)]
    spots = []
    for _ in range(900):
        y = rng.uniform(1.6, 44)
        x = float(path_middle(np.array(y))) + rng.choice([-1, 1], p=(0.5, 0.5)) * rng.uniform(1.45, 4 + 0.32 * y)
        if all((x - a) ** 2 + (y - b) ** 2 > (1.25 + 0.022 * y) ** 2 for a, b in spots):
            spots.append((x, y))
    hung = []
    for x, y in spots[:92]:
        foot, thick, tall = float(land(np.array(x), np.array(y))) - 0.2, rng.uniform(0.13, 0.30), rng.uniform(19, 26)
        z = np.concatenate([np.linspace(0, 1.2, 14), np.linspace(1.5, tall, 30)])
        around = np.linspace(0, 2 * math.pi, 64, endpoint=False)
        flare = 1 + 0.55 * np.exp(-z / 0.30)
        ridge = 1 + 0.045 * np.sin(around * 9 + rng.uniform(0, 6))[None] * (1 + 1.2 * np.exp(-z / 0.5))[:, None]
        radius = thick * (flare * (1 - 0.72 * z / tall))[:, None] * ridge
        lean = rng.normal(0, 0.012, 2)
        grid = np.stack([radius * np.cos(around) + lean[0] * z[:, None], radius * np.sin(around) + lean[1] * z[:, None], np.repeat(z[:, None], 64, 1)], -1)
        stage.sheet("Cedar", grid, bark, closed=True).location = (x, y, foot)
        for _ in range(rng.integers(26, 44)):
            up = rng.uniform(5.0, tall)
            hung.append((x, y, foot + up, rng.normal(0, 0.2), rng.uniform(0.05, 0.50), rng.uniform(0, 6.3), rng.uniform(1.2, 2.3) * (1 - 0.5 * up / tall)))
    stage.scatter("Boughs", boughs, hung)
    fronds = nature.foliage("Fern", [(0.050, 0.082, 0.020), (0.110, 0.150, 0.038), (0.20, 0.205, 0.058)], shine=0.06)
    ferns = []
    for _ in range(620):
        y = -1.6 + 17 * rng.uniform(0, 1) ** 1.35
        off = rng.choice([-1, 1], p=(0.66, 0.34)) * (0.88 + rng.gamma(1.5, 0.45))
        x = float(path_middle(np.array(y))) + off
        ferns.append((x, y, float(land(np.array(x), np.array(y))) - 0.01, rng.normal(0, 0.12), rng.normal(0, 0.12) + (0.25 if off < 0 else -0.1), rng.uniform(0, 6.3), rng.uniform(0.60, 1.15)))
    stage.scatter("Ferns", [nature.fern(f"Fern.{k}", 90 + k, fronds) for k in range(6)], ferns)
    dead = nature.foliage("Fallen", [(0.075, 0.040, 0.024), (0.20, 0.105, 0.045), (0.42, 0.235, 0.075)], through=0.25)
    scattered = []
    for _ in range(1300):
        y = rng.uniform(-1.5, 12)
        side = rng.normal(0, 0.62)
        x = float(path_middle(np.array(y))) + side
        z = climb(np.array(math.floor(y / tread + 0.55) * tread)) + 0.030 if abs(side) < 0.72 else float(land(np.array(x), np.array(y))) + 0.012
        scattered.append((x, y, z, rng.normal(0, 0.3), rng.normal(0, 0.3), rng.uniform(0, 6.3), rng.uniform(0.022, 0.042)))
    stage.scatter("Fallen leaves", [nature.fallen(f"Fallen.{k}", 90 + k, dead) for k in range(7)], scattered)
    side = 7.6
    lantern((float(path_middle(np.array(side))) + 1.12, side, float(land(np.array(float(path_middle(np.array(side))) + 1.12), np.array(side))) - 0.03), stone)

    air, g = stage.material("Mist")
    g.surface(None, volume=g.scatter(Color=(0.93, 0.93, 0.98), Density=0.040, Anisotropy=0.35))
    stage.box("Mist", (70, 90, 60), (0, 34, 22), air, edge=0)
    stage.world((0.84, 0.84, 0.95), 1.5)
    stage.sun("Sun", (0.16, -0.72, -0.62), 5.0, (1.0, 0.84, 0.64), softness=6)
    stage.camera((0.12, -2.05, 0.78), (-0.02, 6.2, 3.55), 31, stop=4.0, focus=(0.0, 3.0, 1.3), size=(2, 3))
    return {"haze": True}


# The train


def car_panel(cell, opening, corner, material, depth=0.055):
    """One bay of the side of a carriage, with a round-cornered window."""
    (x0, x1, z0, z1), (a0, a1, b0, b1) = cell, opening
    turn = np.linspace(0, math.pi / 2, 14)
    c, s = corner * np.cos(turn), corner * np.sin(turn)
    ring = np.concatenate([
        np.c_[a1 - corner + c, b1 - corner + s], np.c_[a0 + corner - s, b1 - corner + c],
        np.c_[a0 + corner - c, b0 + corner - s], np.c_[a1 - corner + s, b0 + corner - c],
    ])  # fmt: skip
    middle = np.array([(a0 + a1) / 2, (b0 + b1) / 2])
    away = ring - middle
    far = np.minimum(np.where(away[:, 0] > 0, (x1 - middle[0]), (x0 - middle[0])) / np.where(np.abs(away[:, 0]) < 1e-9, 1e-9, away[:, 0]), np.where(away[:, 1] > 0, (z1 - middle[1]), (z0 - middle[1])) / np.where(np.abs(away[:, 1]) < 1e-9, 1e-9, away[:, 1]))
    outer = middle + away * far[:, None]
    # Bring one point to each corner of the bay, so bays meet without gaps.
    for corner_at in ((x1, z1), (x0, z1), (x0, z0), (x1, z0)):
        outer[np.argmin(np.hypot(*(outer - corner_at).T))] = corner_at
    n = len(ring)
    points = np.concatenate([np.c_[outer[:, 0], np.zeros(n), outer[:, 1]], np.c_[ring[:, 0], np.zeros(n), ring[:, 1]], np.c_[ring[:, 0], np.full(n, -depth), ring[:, 1]]])
    faces = []
    for k in range(2):
        faces += [(k * n + i, k * n + (i + 1) % n, (k + 1) * n + (i + 1) % n, (k + 1) * n + i) for i in range(n)]
    stage.mesh("Side", points, faces, material, smooth=False)
    return ring


def blind_cloth():
    """A roller blind. Some light goes straight through the weave and some is spread by the threads."""
    made, g = stage.material("Blind")
    uv = g.coords().outputs["UV"]
    warp = g.wave(Vector=uv, bands_direction="X", Scale=210, Distortion=0.8, Detail=2).outputs["Factor"]
    weft = g.wave(Vector=uv, bands_direction="Y", Scale=190, Distortion=0.8, Detail=2).outputs["Factor"]
    slub = g.noise(Vector=g.mapping(Vector=uv, Scale=(9, 520, 1)), Scale=1, Detail=3).outputs["Factor"]
    stain = g.noise(Vector=uv, Scale=5, Detail=5, Roughness=0.6).outputs["Factor"]
    thread = g.plus(g.times(g.math("MAXIMUM", warp, weft), 0.5), g.plus(g.times(slub, 0.35), g.times(stain, 0.15)))
    passed = g.mix((0.84, 0.775, 0.66), (0.56, 0.50, 0.405), g.fit(thread, 0.25, 0.8))
    spread = g.blend(Factor=0.07)
    g.feed(spread.inputs[1], g.translucent(Color=passed))
    g.feed(spread.inputs[2], g.refraction(Color=passed, Roughness=0.70, IOR=1.25))
    both = g.blend(Factor=0.62)
    g.feed(both.inputs[1], g.diffuse(Color=(0.55, 0.51, 0.45), Normal=g.bump(Strength=0.4, Distance=0.0005, Height=thread)))
    g.feed(both.inputs[2], spread)
    g.surface(both)
    return made


def ring_strap(x, y, top, tilt, belt, ring):
    """A strap to hold on to: a loop over the rail, a belt, and a ring."""
    long, radius, thick = 0.185, 0.056, 0.0085
    around = np.linspace(0, 2 * math.pi, 97)[:-1]
    path = np.stack([radius * np.sin(around), 0 * around, -long - radius + radius * np.cos(around)], -1)
    round_ = np.linspace(0, 2 * math.pi, 20, endpoint=False)
    out = path - [0, 0, -long - radius]
    out /= np.linalg.norm(out, axis=1, keepdims=True)
    grid = path[:, None] + thick * (np.cos(round_)[None, :, None] * out[:, None] + np.sin(round_)[None, :, None] * np.array([0, 0.85, 0])[None, None])
    grid = np.concatenate([grid, grid[:1]])
    parts = [stage.sheet("Ring", grid, ring, closed=True)]
    parts.append(stage.box("Belt", (0.021, 0.0045, long - 0.012), (0, 0, -(long - 0.012) / 2 - 0.004), belt, edge=0.0012))
    parts.append(stage.box("Buckle", (0.030, 0.012, 0.032), (0, 0, -long + 0.012), ring, edge=0.004))
    parts.append(stage.lathe("Loop", [(0.0170, -0.0125), (0.0195, -0.0125), (0.0195, 0.0125), (0.0170, 0.0125), (0.0170, -0.0125)], belt, axis=(1, 0, 0), sides=40))
    hang = Matrix.Translation((x, y, top)) @ Matrix.Rotation(tilt, 4, "Y")
    for part in parts:
        part.matrix_world = hang @ part.matrix_basis


def evening_outside():
    """The bay after the sun has gone into the haze. The train is moving, so everything near is drawn out sideways."""
    g, out = stage.world()
    way = g.split(Vector=g.coords().outputs["Generated"]).outputs
    sky = g.ramp(g.fit(way["Z"], -0.02, 0.60), [(0.0, (0.98, 0.60, 0.42)), (0.07, (0.86, 0.55, 0.49)), (0.19, (0.50, 0.40, 0.55)), (0.42, (0.215, 0.235, 0.46)), (1.0, (0.070, 0.090, 0.235))])
    bar = g.noise(Vector=g.mapping(Vector=g.coords().outputs["Generated"], Scale=(1.2, 1.2, 22)), Scale=1.5, Detail=4, Roughness=0.5).outputs["Factor"]
    g.feed(out.inputs["Surface"], g.background(Color=g.mix(sky, (0.40, 0.30, 0.44), g.times(g.fit(bar, 0.50, 0.70), 0.45)), Strength=0.62))
    water, g = stage.material("Evening water")
    spot = g.geometry().outputs["Position"]
    # Waves shrink towards the horizon, so they are drawn by angle and not by distance.
    parts = g.split(Vector=spot).outputs
    near = g.math("DIVIDE", 1.0, g.math("MULTIPLY", parts["Y"], -1.0))
    seen = g.join(X=g.times(g.times(parts["X"], near), 9.0), Y=g.times(near, 2600.0), Z=0.0)
    chop = g.noise(Vector=seen, Scale=1, Detail=5, Roughness=0.62).outputs["Factor"]
    swell = g.noise(Vector=g.mapping(Vector=seen, Scale=(0.35, 0.22, 1)), Scale=1, Detail=2).outputs["Factor"]
    facing = g.times(g.fit(chop, 0.40, 0.60, 0.10, 1.0, smooth=True), g.fit(swell, 0.3, 0.7, 0.55, 1.0))
    # Each wave leans its own way, so the sun's path is narrow far out and breaks up as it comes closer.
    lean = g.noise(Vector=g.mapping(Vector=seen, Location=(7.0, 3.0, 0), Scale=(0.55, 0.26, 1)), Scale=1, Detail=3, Roughness=0.6).outputs["Color"]
    sides = g.split(Vector=lean).outputs
    tilt = g.vector("NORMALIZE", g.join(X=g.fit(sides["X"], 0.25, 0.75, -0.17, 0.17), Y=g.fit(sides["Y"], 0.25, 0.75, -0.05, 0.05), Z=1.0))
    g.surface(g.gloss(Color=g.mix((0.13, 0.13, 0.19), (0.60, 0.61, 0.70), facing), Roughness=g.fit(chop, 0.35, 0.65, 0.27, 0.15), Normal=tilt))
    bay = stage.plane("Bay", 40000, 20000, (0, -10030, -7.0), water)
    rng = np.random.default_rng(9)
    for middle, far, wide, tall, tone, seed in ((2600, 5200, 2600, 330, (0.225, 0.170, 0.250), 4), (-2900, 4200, 1700, 190, (0.165, 0.125, 0.200), 6)):
        x = np.linspace(-1, 1, 600)
        top = np.clip(1 - np.abs(x) ** 2.2, 0, 1) ** 0.8 * (0.70 + 0.30 * stage.ripples(x, 0 * x, 0.8, seed)) * tall
        n = len(x)
        points = np.concatenate([np.c_[middle + x * wide, np.full(n, -far), top - 7], np.c_[middle + x * wide, np.full(n, -far), np.full(n, -12.0)]])
        stage.mesh("Shore", points, [(i, n + i, n + i + 1, i + 1) for i in range(n - 1)], stage.glow("Far shore", tone, 0.42))
        for _ in range(26):
            at = rng.normal(0, 0.45)
            size = rng.uniform(5, 9)
            stage.box("Far light", (size * rng.uniform(3, 6), 1, size), (middle + at * wide, -far + 8, rng.uniform(4, 34)), stage.glow("Far light", (1.0, 0.72, 0.42), rng.lognormal(0.9, 0.7)), edge=0)
    # Hedges close to the track, all in one long smear.
    made, g = stage.material("Rush")
    uv = g.split(Vector=g.coords().outputs["UV"]).outputs
    band = g.noise(Vector=g.join(X=g.times(uv["X"], 0.045), Y=g.times(uv["Y"], 2.6), Z=0.0), Scale=1, Detail=5, Roughness=0.62).outputs["Factor"]
    tone = g.mix((0.012, 0.011, 0.022), (0.066, 0.052, 0.080), g.fit(band, 0.35, 0.72))
    height = g.plus(uv["Y"], g.fit(g.noise(Vector=g.join(X=g.times(uv["X"], 0.10), Y=0.0, Z=0.0), Scale=1, Detail=2).outputs["Factor"], 0.3, 0.7, -0.35, 0.35))
    skin = g.blend(Factor=g.fit(height, 0.95, 1.75, 1, 0, smooth=True))
    g.feed(skin.inputs[1], g.clear())
    g.feed(skin.inputs[2], g.emission(Color=tone, Strength=1.0))
    g.surface(skin)
    blur = stage.plane("Rush", 90, 6.0, (0, -26, -2.35), made, turn=(math.pi / 2, 0, 0))
    blur.visible_shadow = False
    return bay


def kamakura_03():
    """The train back. A year spent trying to make this light, and here it was for free."""
    outside = evening_outside()
    enamel, g = stage.material("Enamel")
    spot = g.coords().outputs["Object"]
    dents = g.noise(Vector=spot, Scale=7, Detail=3).outputs["Factor"]
    g.surface(g.principled(**{"Base Color": (0.36, 0.345, 0.355), "Roughness": g.fit(dents, 0.3, 0.7, 0.26, 0.38), "Normal": g.bump(Strength=0.25, Distance=0.004, Height=dents)}))
    alloy, g = stage.material("Alloy")
    g.surface(g.metal(**{"Base Color": (0.66, 0.65, 0.65), "Edge Tint": (0.9, 0.9, 0.9), "Roughness": 0.30, "Anisotropy": 0.5}))
    low, high, bay = 0.98, 1.88, 1.62
    cloth = blind_cloth()
    for k in range(-2, 3):
        x0 = k * bay - 0.72
        opening = (x0 + 0.075, x0 + bay - 0.075, low, high)
        ring = car_panel((x0, x0 + bay, 0.0, 2.6), opening, 0.085, enamel)
        frame = np.c_[ring[:, 0], np.full(len(ring), 0.002), ring[:, 1]]
        inner = frame + (np.array([(opening[0] + opening[1]) / 2, 0.002, (low + high) / 2]) - frame) * 0.012
        stage.tube("Window frame", np.concatenate([inner, inner[:1]]), 0.011, alloy, sides=20)
        pane = stage.plane("Pane", bay - 0.14, high - low + 0.02, ((opening[0] + opening[1]) / 2, -0.040, (low + high) / 2), clear_glass(), turn=(math.pi / 2, 0, 0))
        pane.visible_shadow = False
        drop = {0: 0.060, 1: 0.505, -1: 0.030}.get(k, 0.045)
        u, v = np.meshgrid(np.linspace(0, 1, 160), np.linspace(0, 1, 60))
        wide = bay - 0.185
        sag = 0.0022 * np.sin(u * math.pi * 3 + k) * np.sin(v * 2.4) + 0.0012 * stage.ripples(u, v, 0.5, 5 + k)
        grid = np.stack([opening[0] + 0.0175 + u * wide, -0.018 + sag, high + 0.01 - v * drop], -1)
        stage.sheet("Blind", grid, cloth, uv=np.stack([u * wide, v * drop], -1))
        foot = high + 0.01 - drop
        stage.box("Blind bar", (wide + 0.004, 0.011, 0.020), (opening[0] + 0.0175 + wide / 2, -0.016, foot), alloy, edge=0.003)
        stage.box("Blind grip", (0.075, 0.018, 0.010), (opening[0] + 0.0175 + wide / 2, -0.004, foot - 0.006), alloy, edge=0.003)
    plush, g = stage.material("Plush")
    spot = g.coords().outputs["Object"]
    pile = g.noise(Vector=spot, Scale=620, Detail=3, Roughness=0.7).outputs["Factor"]
    worn = g.noise(Vector=spot, Scale=6, Detail=4).outputs["Factor"]
    g.surface(g.principled(**{"Base Color": g.mix((0.060, 0.042, 0.085), (0.150, 0.105, 0.170), g.plus(g.fit(pile, 0.3, 0.7, 0, 0.6), g.fit(worn, 0.3, 0.7, 0, 0.4))), "Roughness": 0.9, "Sheen Weight": 0.7, "Sheen Roughness": 0.35, "Sheen Tint": (0.9, 0.78, 0.85), "Normal": g.bump(Strength=0.5, Distance=0.0015, Height=pile)}))
    for k in range(-3, 4):
        back = stage.box("Seat back", (1.075, 0.12, 0.50), (k * 1.08 + 0.2, 0.115, 0.655), plush, edge=0, turn=(-0.13, 0, 0))
        stage.bevel(back, 0.045, 8)
    stage.box("Ledge", (9, 0.075, 0.022), (0, 0.032, 0.935), alloy, edge=0.004)
    rail_at = (0.62, 1.985)
    stage.tube("Rail", [(-4, *rail_at), (0, *rail_at), (4, *rail_at)], 0.0160, alloy, sides=32)
    belt, g = stage.material("Belt")
    g.surface(g.principled(**{"Base Color": (0.62, 0.59, 0.55), "Roughness": 0.6}))
    ring, g = stage.material("Ring")
    g.surface(g.principled(**{"Base Color": (0.70, 0.67, 0.61), "Roughness": 0.24, "Subsurface Weight": 0.25, "Subsurface Radius": (0.01, 0.008, 0.006), "Subsurface Scale": 1.0}))
    rng = np.random.default_rng(15)
    for k in range(-7, 9):
        ring_strap(k * 0.262 + 0.05, *rail_at, 0.105 + rng.normal(0, 0.018), belt, ring)
    # The rest of the carriage, dim.
    dark = matter.plaster("Carriage", colour=(0.20, 0.185, 0.215))
    stage.plane("Floor", 12, 4, (0, 1.6, 0.0), dark)
    stage.plane("Roof", 12, 4, (0, 1.6, 2.6), dark)
    stage.plane("Far side", 12, 2.6, (0, 3.4, 1.3), dark, turn=(math.pi / 2, 0, 0))
    eye, spot = np.array([0.36, 2.50, 1.30]), np.array([1.52, 0.0, 1.60])
    ray = eye - spot
    stage.reach(stage.sun("Sun", ray, 5.6, (1.0, 0.70, 0.42), softness=2.2), [outside], spare=True)
    # The haze over the bay takes most of the sun before it gets to the water.
    stage.reach(stage.sun("Sun on the bay", ray, 0.060, (1.0, 0.66, 0.40), softness=0.6), [outside])
    pole = stage.tube("Pole", [(2.16, -0.62, -2), (2.16, -0.62, 1), (2.16, -0.62, 4)], 0.040, dark, sides=16)
    pole.visible_camera = False
    stage.area("Car light", (0.0, 1.5, 2.5), (0.0, 0.4, 0.8), (3.0, 0.2), 2.2, (0.82, 0.88, 1.0))
    stage.camera(tuple(eye), (1.02, 0.0, 1.475), 43, stop=2.8, focus=(0.7, 0.62, 1.7))
