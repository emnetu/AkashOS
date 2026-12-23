"""Moth, final shots. One small warm light in a cool room."""

import math

import numpy as np

from kit import matter, moth, stage
from kit.moth import FOLDED, Shape

COOL = (0.80, 0.84, 1.0)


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


def moth_01():
    """Glowing on a table, late. The last daylight is still on the wall."""
    ash = matter.timber("Stained ash", light=(0.185, 0.160, 0.160), dark=(0.055, 0.045, 0.052), rings=85, rough=0.33, gloss=0.45, contrast=1.1, relief=1.8)
    boards(0, 0.62, 0.145, 8, ash)
    stage.plane("Wall", 7, 4, (0, -0.52, 1.2), matter.plaster(colour=(0.525, 0.488, 0.54)), turn=(math.pi / 2, 0, 0))
    moth.build(Shape(), at=(-0.13, 0), turn=38, lit=620.0, cord_path=[(0.05, -0.14), (0.22, -0.20), (0.42, -0.10), (0.72, -0.04), (1.2, -0.10)])
    cup((0.34, -0.10, 0), stoneware())
    stage.world((0.41, 0.42, 0.52), 0.04)
    stage.area("Window", (1.9, -0.16, 1.45), (-0.1, -0.52, 0.55), (0.6, 1.5), 27, COOL, spread=120)
    stage.camera((0.09, 1.66, 0.30), (0.065, 0, 0.222), 70, stop=2.8, focus=(-0.10, 0.08, 0.33))


def moth_02():
    """The hinge. Brass catches the window, paper lets the lamp through."""
    shape = Shape()
    metal = matter.brass("Leaf brass", rough=0.17, brushed=0.6, age=0.10, along="X")
    turned = matter.brass("Turned brass", rough=0.16, brushed=0.6, age=0.10, along="turned")
    sheets = matter.washi(fibres="close", crease=0.5, bands=1)
    moth.build(shape, lit=70.0, metal=metal, turned=turned, sheets=sheets, fine=2, warm=(1.0, 0.72, 0.43))
    stage.plane("Wall", 7, 4, (0, -1.4, 1.2), matter.plaster(colour=(0.42, 0.39, 0.45)), turn=(math.pi / 2, 0, 0))
    stage.plane("Table", 4, 4, (0, 0, 0), matter.plaster("Table", colour=(0.20, 0.18, 0.22)))
    tail, along, up = moth.spine(shape)
    spot = tail + along * 0.112 + up * 0.004
    stage.world((0.41, 0.42, 0.52), 0.12)
    stage.area("Room", (-1.2, -0.2, 1.6), (0, -1.4, 0.3), (0.7, 0.7), 9.0, COOL)
    # Metal shows what it faces: two soft windows, and a dim wall so its shade stays golden.
    stage.card("Over", spot + (-0.05, -0.42, 0.62), spot, (0.9, 0.62), 3.4, 0.10, (1.0, 0.95, 0.90), roll=180)
    stage.card("Beside", spot + (0.80, 0.22, 0.30), spot, (0.6, 0.55), 3.0, 0.08, (1.0, 0.96, 0.92))
    stage.card("Behind", spot + (0.30, 1.30, 0.55), spot, (2.2, 1.6), 0.26, 0.12, (1.0, 0.90, 0.84))
    stage.camera(spot + (0.100, 0.165, 0.128), spot + (0.004, 0.000, -0.005), 96, stop=22, focus=spot + (0.004, 0.030, 0.0))


def moth_03():
    """The paper itself, with the lamp behind it."""
    shape = Shape()
    sheets = matter.washi(fibres="close", crease=0.55, bands=1, cloudiness=1.25)
    moth.build(shape, lit=1000.0, sheets=sheets, fine=2, warm=(1.0, 0.76, 0.50))
    moth.fuzz(shape, 1, matter.loose_fibre())
    stage.plane("Wall", 14, 9, (-4.5, 0, 1.2), matter.plaster(colour=(0.36, 0.34, 0.42)), turn=(math.pi / 2, 0, math.pi / 2))
    at = moth.on_wing(shape, 1, 0.112, 0.137)
    near = [moth.on_wing(shape, 1, 0.112 + a, 0.137 + b) for a, b in ((0.004, 0), (0, 0.004))]
    face = np.cross(near[0] - at, near[1] - at)
    face = face / np.linalg.norm(face) * (1 if face[0] > 0 else -1)
    stage.world((0.41, 0.42, 0.52), 0.13)
    stage.area("Window", at + (0.4, 1.0, 0.6), at, (0.6, 0.6), 2.2, COOL)
    stage.area("Wall light", (-2.0, 2.5, 2.2), (-4.5, 0.2, -1.2), (1.2, 1.2), 90.0, COOL)
    stage.camera(at + face * 0.27 + np.array([0.0, 0.050, 0.03]), at, 74, stop=9, focus=moth.on_wing(shape, 1, 0.112, 0.145), size=(4, 5), roll=22)

def moth_04():
    """Off, in the morning. The wings hang nearly closed and the sun draws the lamp on the wall."""
    chalk = matter.plaster(colour=(0.60, 0.575, 0.565), clouds=0.05, relief=1.3)
    stage.plane("Wall", 6, 5, (0, -0.27, 1.5), chalk, turn=(math.pi / 2, 0, 0))
    stage.box("Ledge", (5, 1.3, 0.3), (0, 0.37, -0.15), matter.plaster("Ledge", colour=(0.58, 0.555, 0.55), clouds=0.04), edge=0.004)
    off = matter.opal(strength=0)
    moth.build(FOLDED, at=(0.155, 0), turn=63, tube_material=off, cord_path=[(0.31, -0.03), (0.36, 0.05), (0.52, 0.07), (0.9, 0.0)])
    stage.world((0.52, 0.50, 0.66), 0.52)
    ray = np.array([-0.70, -0.60, -0.215])
    stage.sun("Sun", ray, 6.4, (1.0, 0.83, 0.60), softness=1.0)
    window(ray, centre=(-0.02, -0.27, 0.40), wide=0.80, tall=0.98, bars=(0.52,), rails=(0.60,))
    stage.camera((-0.015, 1.85, 0.36), (-0.03, 0, 0.375), 60, stop=6.3, focus=(0.13, 0.03, 0.3), size=(2, 3))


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

def moth_05():
    """In a window at dusk, a little brighter than the sky. The glass remembers it once more."""
    dusk_outside()
    wood = painted("Frame", (0.34, 0.32, 0.36), "Z")
    sill = painted("Sill", (0.40, 0.375, 0.40), "X")
    stage.box("Sill", (3.2, 0.40, 0.045), (0, 0.03, -0.0225), sill, edge=0.003)
    for x in (-0.60, 0.44):
        stage.box("Stile", (0.055, 0.050, 1.9), (x, -0.185, 0.95), wood, edge=0.0025)
    stage.box("Rail", (3.2, 0.050, 0.055), (0, -0.185, 0.0275), wood, edge=0.0025)
    for y in (-0.184, -0.200):
        pane = stage.box("Pane", (3.2, 0.004, 1.9), (0, y, 0.95), clear_glass(), edge=0)
        pane.visible_shadow = False
    moth.build(Shape(), at=(0.0, 0.03), turn=20, lit=460.0, cord_path=[(0.05, -0.09), (0.14, -0.10), (0.34, 0.02), (0.9, 0.06)])
    stage.camera((0.66, 1.52, 0.36), (-0.055, 0, 0.30), 66, stop=3.2, focus=(0.0, 0.08, 0.34), size=(4, 5))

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
    skin = g.blend(Factor=g.fresnel(IOR=1.5).outputs[0])
    g.feed(skin.inputs[1], g.clear(Color=(0.95, 0.97, 0.96)))
    g.feed(skin.inputs[2], g.gloss(Color=(1, 1, 1), Roughness=0.0))
    g.surface(skin)
    return made


def dusk_outside():
    """The last of the sky over a hill town, far enough away to be soft."""
    g, out = stage.world()
    up = g.split(Vector=g.coords().outputs["Generated"]).outputs["Z"]
    sky = g.ramp(g.fit(up, -0.05, 0.62), [(0.0, (0.72, 0.42, 0.34)), (0.09, (0.62, 0.40, 0.41)), (0.20, (0.41, 0.33, 0.48)), (0.42, (0.19, 0.20, 0.38)), (1.0, (0.055, 0.072, 0.185))])
    g.feed(out.inputs["Surface"], g.background(Color=sky, Strength=0.62))
    rng = np.random.default_rng(12)
    for far, base, tall, tone in ((520, 8, 26, (0.110, 0.094, 0.145)), (300, -10, 12, (0.052, 0.045, 0.076)), (110, -13, 3.0, (0.020, 0.018, 0.032))):
        x = np.linspace(-far * 2.5, far * 1.5, 900)
        ridge = sum(rng.uniform(0.4, 1) / k * np.sin(x / far * k * 3.1 + rng.uniform(0, 6)) for k in range(1, 9))
        trees = np.interp(x, x[::2], rng.random(450)) * 0.25
        top = base + tall * (0.5 + 0.3 * ridge + trees)
        points = np.concatenate([np.c_[x, 0 * x, top], np.c_[x, 0 * x, 0 * x - 160]])
        n = len(x)
        hill = stage.mesh("Hill", points, [(i, n + i, n + i + 1, i + 1) for i in range(n - 1)], stage.glow("Haze", tone, 0.42))
        hill.location = (0, -far, 0)
    for _ in range(70):
        far = rng.uniform(150, 292)
        colour = [(1.0, 0.72, 0.46), (1.0, 0.88, 0.74), (0.72, 0.80, 1.0)][rng.choice(3, p=(0.35, 0.35, 0.3))]
        # The town gathers along the foot of the hill and thins out towards the water.
        low = -0.036 - abs(rng.normal(0, 0.022))
        at = ((-0.50 + rng.normal(0, 0.16)) * far, -far, low * far)
        size = rng.uniform(0.25, 0.45)
        stage.lathe("Town", [(0, -size), (size, 0), (0, size)], stage.glow("Town light", colour, rng.lognormal(0.5, 0.7)), sides=8, at=at)

def moth_06():
    """From above, where the lamp turns out to be a moth."""
    stage.plane("Desk", 4, 4, (0, 0, 0), linoleum((0.120, 0.104, 0.128)))
    moth.build(Shape(), at=(-0.045, -0.035), turn=-24, lit=430.0, cord_path=[(-0.10, -0.22), (0.00, -0.32), (0.03, -0.50), (-0.10, -0.9)])
    cup((0.265, 0.245, 0), stoneware(), tea=True)
    stage.world((0.41, 0.42, 0.52), 0.10)
    stage.area("Window", (-1.6, 0.9, 1.5), (0, 0, 0.2), (0.9, 1.4), 24, COOL)
    stage.area("Ceiling", (0.35, -0.10, 1.75), (0, 0, 0.35), (0.35, 0.8), 3.0, COOL)
    stage.camera((0, 0, 1.62), (0, 0.001, 0), 74, stop=4, focus=(0, 0, 0.33), size=(1, 1))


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
