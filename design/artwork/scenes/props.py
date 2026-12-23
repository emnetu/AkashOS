"""Furniture and rooms that more than one picture uses."""

import math

import numpy as np

from kit import stage


def boards(top, depth, width, count, material, length=2.6, thick=0.034, along="X"):
    """A table top glued up from boards, its front edge at `depth`."""
    for i in range(count):
        at = (0, depth - width * (i + 0.5), top - thick / 2)
        stage.box(f"Board.{i}", (length, width - 0.0002, thick), at, material, edge=0.0007)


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
