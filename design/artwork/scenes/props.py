"""Furniture and rooms that more than one picture uses."""

import math

import numpy as np

from kit import stage


def cup(at, material, r=0.036, tall=0.062, tea=False):
    outer = [(0, 0), (r * 0.62, 0), (r * 0.70, 0.0015), (r * 0.86, tall * 0.25), (r * 0.97, tall * 0.6), (r, tall - 0.0012), (r - 0.0012, tall)]
    inner = [(r - 0.0030, tall - 0.0012), (r * 0.97 - 0.0034, tall * 0.6), (r * 0.84 - 0.0036, tall * 0.25), (r * 0.55, 0.0055), (0, 0.0050)]
    stage.lathe("Cup", outer + inner, material, at=at, sides=128, sharp=50)
    if tea:
        made, g = stage.material("Tea")
        g.surface(g.principled(**{"Base Color": (0.045, 0.018, 0.006), "Roughness": 0.03, "IOR": 1.33}))
        stage.lathe("Tea", [(0, 0), (r * 0.97 - 0.0033, 0)][::-1], made, at=(at[0], at[1], at[2] + tall * 0.62), sides=128)


def stoneware(colour=(0.30, 0.27, 0.31)):
    made, g = stage.material("Stoneware")
    spot = g.coords().outputs["Object"]
    speck = g.noise(Vector=spot, Scale=900, Detail=2).outputs["Factor"]
    pool = g.noise(Vector=spot, Scale=40, Detail=4).outputs["Factor"]
    tone = g.mix(colour, tuple(c * 0.35 for c in colour), g.fit(speck, 0.66, 0.74))
    bump = g.bump(Strength=0.35, Distance=0.0008, Height=pool)
    g.surface(g.principled(**{"Base Color": tone, "Roughness": g.fit(pool, 0.3, 0.7, 0.34, 0.52), "Normal": bump}))
    return made


def window(ray, centre, wide, tall, bars=(), rails=(), away=2.6, thick=0.045):
    """Holds back the sun except through a window whose light lands around `centre`."""
    made, g = stage.material("Shutter")
    g.surface(g.diffuse(Color=(0.02, 0.02, 0.02)))
    ray = np.asarray(ray, float)
    at = np.asarray(centre, float) - ray * (away / abs(ray[1]))
    far = 4.0
    pieces = [((-far, -wide / 2), (-far, far)), ((wide / 2, far), (-far, far)), ((-wide / 2, wide / 2), (tall / 2, far)), ((-wide / 2, wide / 2), (-far, -tall / 2))]
    pieces += [((-wide / 2 + wide * b - thick / 2, -wide / 2 + wide * b + thick / 2), (-tall / 2, tall / 2)) for b in bars]
    pieces += [((-wide / 2, wide / 2), (-tall / 2 + tall * r - thick / 2, -tall / 2 + tall * r + thick / 2)) for r in rails]
    for (left, right), (low, high) in pieces:
        shade = stage.mesh("Shutter", [(left, 0, low), (right, 0, low), (right, 0, high), (left, 0, high)], [(0, 1, 2, 3)], made)
        shade.location = at
        # It only stops the sun. The soft light of the room passes.
        shade.visible_camera = shade.visible_diffuse = shade.visible_glossy = shade.visible_transmission = False


def room(material, wide=5.0, deep=4.2, floor=-0.8, ceiling=2.0, window=-0.21):
    """The rest of the room, behind the camera. The glass needs something to reflect."""
    middle, up = window + deep / 2, (floor + ceiling) / 2
    stage.plane("Floor", wide, deep, (0, middle, floor), material)
    stage.plane("Ceiling", wide, deep, (0, middle, ceiling), material)
    stage.plane("Back", wide, ceiling - floor, (0, window + deep, up), material, turn=(math.pi / 2, 0, 0))
    for x in (-wide / 2, wide / 2):
        stage.plane("Side", deep, ceiling - floor, (x, middle, up), material, turn=(math.pi / 2, 0, math.pi / 2))


def painted(name, colour, along):
    """Old paint over timber: brush lines along the board, a satin skin, a few soft dents."""
    made, g = stage.material(name)
    spot = g.coords().outputs["Object"]
    stretch = {"X": (5, 420, 420), "Z": (420, 420, 5)}[along]
    brush = g.noise(Vector=g.mapping(Vector=spot, Scale=stretch), Scale=1, Detail=3).outputs["Factor"]
    dents = g.noise(Vector=spot, Scale=26, Detail=3, Roughness=0.6).outputs["Factor"]
    bump = g.bump(Strength=0.6, Distance=1.0, Height=g.plus(g.times(brush, 0.00016), g.times(dents, 0.0010)))
    tone = g.mix(tuple(c * 0.90 for c in colour), colour, g.fit(dents, 0.3, 0.6))
    g.surface(g.principled(**{"Base Color": tone, "Roughness": g.fit(brush, 0.3, 0.7, 0.30, 0.42), "Normal": bump}))
    return made


def clear_glass():
    """Window glass that shows what is behind it and faintly mirrors the room."""
    made, g = stage.material("Pane")
    # Schlick's curve, the same from both sides, and once more for the far face of the pane.
    away = g.math("POWER", g.facing(Blend=0.5).outputs["Facing"], 5.0)
    one = g.plus(0.04, g.times(away, 0.96))
    skin = g.blend(Factor=g.math("DIVIDE", g.times(one, 2.0), g.plus(one, 1.0)))
    g.feed(skin.inputs[1], g.clear(Color=(0.95, 0.97, 0.96)))
    g.feed(skin.inputs[2], g.gloss(Color=(1, 1, 1), Roughness=0.0))
    g.surface(skin)
    return made


def linoleum(colour):
    """A desk top: matt, soft and even, with the fine fleck of pressed cork."""
    made, g = stage.material("Linoleum")
    spot = g.coords().outputs["Object"]
    cloud = g.noise(Vector=spot, Scale=2.4, Detail=2, Roughness=0.4).outputs["Factor"]
    fleck = g.noise(Vector=g.mapping(Vector=spot, Scale=(520, 900, 700)), Scale=1, Detail=2, Roughness=0.5).outputs["Factor"]
    tone = g.mix(tuple(c * 0.93 for c in colour), tuple(c * 1.07 for c in colour), g.plus(g.fit(cloud, 0.3, 0.7, 0, 0.6), g.fit(fleck, 0.35, 0.68, 0, 0.4)))
    bump = g.bump(Strength=0.25, Distance=0.00008, Height=fleck)
    g.surface(g.principled(**{"Base Color": tone, "Roughness": g.fit(cloud, 0.3, 0.7, 0.44, 0.52), "Specular IOR Level": 0.4, "Normal": bump}))
    return made


def shoe(at, turn, left, upper, sole, long=0.268, slim=1.0, rise=1.0):
    """A plain slip-on: leather or canvas drawn from the opening down to the sole, as if over a last."""
    way = -1 if left else 1  # towards the other foot

    def loop(places, count=240):
        """A closed curve from heel to toe and back. The two sides differ, as feet do."""
        places = np.asarray(places, float)
        back = places[-2:0:-1] * ([1, -1, 1] if places.shape[1] == 3 else [1, -1])
        curve = stage.smooth_path(np.concatenate([places, back]), count + 1, closed=True)[:-1]
        inwards = np.interp(curve[:, 0], (0, 0.3, 0.55, 0.8, 1), (0, 0.001, -0.001, 0.005, 0.013))
        curve[:, 1] = curve[:, 1] * slim + inwards * way
        curve[:, 0] *= long
        return curve

    foot = loop([(0, 0), (0.020, 0.019), (0.07, 0.0275), (0.16, 0.0310), (0.34, 0.0295), (0.52, 0.0345), (0.70, 0.0455), (0.83, 0.0440), (0.925, 0.0335), (0.980, 0.0180), (1.0, 0)])
    mouth = loop([(0.030, 0, 0.060), (0.045, 0.012, 0.0575), (0.10, 0.0195, 0.050), (0.20, 0.0230, 0.0440), (0.32, 0.0235, 0.0430), (0.42, 0.0195, 0.0480), (0.485, 0.0105, 0.0555), (0.505, 0, 0.0585)])
    mouth[:, 2] = 0.014 + (mouth[:, 2] - 0.014) * rise
    # From the front of the opening the vamp fans out over the whole toe.
    n = len(foot)
    part = np.arange(n) / n
    half = np.minimum(part, 1 - part)
    reach = np.interp(half, (0, 0.12, 0.25, 0.36, 0.44, 0.5), (0, 0.075, 0.17, 0.29, 0.40, 0.5))
    reach = np.where(part <= 0.5, reach, 1 - reach) * n
    closed = np.concatenate([foot, foot[:1]])
    base = np.stack([np.interp(reach, np.arange(n + 1), closed[:, i]) for i in (0, 1)], -1)
    v = np.linspace(0, math.pi / 2, 30)[:, None]
    slope = np.interp(half, (0, 0.2, 0.34, 0.5), (0.95, 0.95, 1.35, 1.9))
    flat = mouth[None, :, :2] + (base - mouth[:, :2])[None] * np.sin(v)[..., None]
    z = 0.013 + (mouth[:, 2] - 0.013) * np.cos(v) ** slope
    girth = np.concatenate([[0], np.cumsum(np.hypot(*np.diff(foot, axis=0).T))])
    uv = np.stack(np.broadcast_arrays(girth[None], v * 0.045), -1)
    body = stage.sheet("Shoe", np.concatenate([flat, z[..., None]], -1), upper, uv=uv, closed=True)
    skin = body.modifiers.new("Thickness", "SOLIDIFY")
    skin.thickness, skin.offset = 0.0022, 0.0
    binding = stage.tube("Binding", np.concatenate([mouth, mouth[:1]]), 0.0017, upper, sides=14)

    along = np.roll(foot, -1, axis=0) - np.roll(foot, 1, axis=0)
    outward = np.stack([along[:, 1], -along[:, 0]], -1) / np.linalg.norm(along, axis=1, keepdims=True)
    outward *= np.sign(np.sum(outward * (foot - foot.mean(0)), axis=1).mean())
    rim = foot + outward * 0.0030
    points = np.concatenate([np.c_[rim, np.zeros(n)], np.c_[rim, np.full(n, 0.0145)]])
    faces = [tuple(range(n)), tuple(range(2 * n - 1, n - 1, -1))] + [(i, n + i, n + (i + 1) % n, (i + 1) % n) for i in range(n)]
    under = stage.bevel(stage.mesh("Sole", points, faces, sole), 0.0028, 3, angle=50)
    for thing in (body, binding, under):
        thing.matrix_world = stage.place(at, (0, 0, turn))


def leather(name, colour, rough=0.38, shine=0.5):
    made, g = stage.material(name)
    spot = g.coords().outputs["Object"]
    pores = g.voronoi(Vector=spot, Scale=900).outputs["Distance"]
    wear = g.noise(Vector=spot, Scale=34, Detail=4, Roughness=0.6).outputs["Factor"]
    tone = g.mix(tuple(c * 0.7 for c in colour), tuple(c * 1.25 for c in colour), g.fit(wear, 0.3, 0.7))
    bump = g.bump(Strength=0.5, Distance=0.0010, Height=g.plus(g.times(pores, 0.12), g.times(wear, 1.0)))
    g.surface(g.principled(**{"Base Color": tone, "Roughness": g.fit(wear, 0.3, 0.7, rough + 0.08, rough - 0.05), "Specular IOR Level": shine, "Normal": bump}))
    return made


def linen(name, colour, weave=1500.0, thin=0.35):
    """Loosely woven cloth that lets some light through."""
    made, g = stage.material(name)
    uv = g.coords().outputs["UV"]
    warp = g.wave(Vector=uv, bands_direction="X", Scale=weave / 6.28, Distortion=1.2, Detail=2).outputs["Factor"]
    weft = g.wave(Vector=uv, bands_direction="Y", Scale=weave / 6.28, Distortion=1.2, Detail=2).outputs["Factor"]
    slub = g.noise(Vector=g.mapping(Vector=uv, Scale=(8, 260, 1)), Scale=1, Detail=3).outputs["Factor"]
    thread = g.plus(g.times(g.math("MAXIMUM", warp, weft), 0.6), g.times(slub, 0.4))
    tone = g.mix(tuple(c * 0.72 for c in colour), tuple(c * 1.18 for c in colour), thread)
    bump = g.bump(Strength=0.4, Distance=0.0004, Height=thread)
    both = g.both()
    g.feed(both.inputs[0], g.diffuse(Color=g.mix((0, 0, 0), tone, 1 - thin), Normal=bump))
    g.feed(both.inputs[1], g.translucent(Color=g.mix((0, 0, 0), tone, thin * 1.6), Normal=bump))
    g.surface(both)
    return made
