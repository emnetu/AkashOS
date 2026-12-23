"""Moth, final shots. One small warm light in a cool room."""

import math

import numpy as np

from kit import matter, moth, stage
from kit.moth import FOLDED, Shape

from .props import clear_glass, cup, linoleum, painted, room, stoneware, window

COOL = (0.80, 0.84, 1.0)


def moth_01():
    """Glowing on a table, late. The last daylight is still on the wall."""
    stage.box("Desk", (3.4, 1.16, 0.034), (0, 0.04, -0.017), linoleum((0.135, 0.118, 0.142)), edge=0.004)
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
    spot = tail + along * 0.108 + up * 0.004
    stage.world((0.41, 0.42, 0.52), 0.12)
    stage.area("Room", (-1.2, -0.2, 1.6), (0, -1.4, 0.3), (0.7, 0.7), 9.0, COOL)
    # Metal shows what it faces: two soft windows, and a dim wall so its shade stays golden.
    stage.card("Over", spot + (-0.05, -0.42, 0.62), spot, (0.9, 0.62), 3.4, 0.10, (1.0, 0.95, 0.90), roll=180)
    stage.card("Beside", spot + (0.80, 0.22, 0.30), spot, (0.6, 0.55), 3.0, 0.08, (1.0, 0.96, 0.92))
    stage.card("Behind", spot + (0.30, 1.30, 0.55), spot, (2.2, 1.6), 0.26, 0.12, (1.0, 0.90, 0.84))
    stage.camera(spot + (0.100, 0.165, 0.128), spot + (0.008, 0.014, -0.005), 116, stop=22, focus=spot + (0.004, 0.034, 0.0), size=(4, 5), roll=22)


def moth_03():
    """The paper, so close it stops being a lamp. A torn edge, two folds, and the light behind."""
    shape = Shape()
    sheets = matter.washi(fibres="close", crease=0.5, bands=1, cloudiness=1.0)
    moth.build(shape, lit=420.0, sheets=sheets, fine=2, warm=(1.0, 0.74, 0.48))
    moth.fuzz(shape, 1, matter.loose_fibre())
    stage.plane("Wall", 14, 9, (-3.5, 0, 1.2), matter.plaster(colour=(0.36, 0.34, 0.42)), turn=(math.pi / 2, 0, math.pi / 2))
    rim = moth.on_wing(shape, 1, 0.066, 0.176)
    stage.world((0.41, 0.42, 0.52), 0.10)
    # Low across the sheet, so the tooth of the paper shows.
    stage.area("Window", rim + (0.10, 0.50, 0.02), rim, (0.20, 0.35), 5.0, COOL)
    stage.area("Wall light", (-1.5, 2.0, 2.2), (-3.5, 0.2, 0.0), (1.2, 1.2), 34.0, COOL)
    stage.camera(rim + (0.270, 0.085, -0.010), rim + (-0.012, 0.012, 0.022), 118, stop=13, focus=rim + (-0.004, 0.006, 0.012), size=(1, 1), roll=-14)


def moth_04():
    """Off, in the morning. The wings hang nearly closed and the sun draws the lamp on the wall."""
    chalk = matter.plaster(colour=(0.60, 0.575, 0.565), clouds=0.05, relief=1.3)
    stage.plane("Wall", 6, 5, (0, -0.27, 1.5), chalk, turn=(math.pi / 2, 0, 0))
    stage.box("Ledge", (5, 1.3, 0.3), (0, 0.37, -0.15), matter.plaster("Ledge", colour=(0.58, 0.555, 0.55), clouds=0.04), edge=0.004)
    off = matter.opal(strength=0)
    moth.build(FOLDED, at=(0.165, 0), turn=63, tube_material=off, cord_path=[(0.32, -0.03), (0.37, 0.05), (0.53, 0.07), (0.9, 0.0)])
    stage.world((0.52, 0.505, 0.63), 0.95)
    ray = np.array([-0.70, -0.60, -0.215])
    stage.sun("Sun", ray, 6.4, (1.0, 0.86, 0.66), softness=1.0)
    window(ray, centre=(-0.03, -0.27, 0.36), wide=0.84, tall=0.86, bars=(0.52,), rails=(0.60,))
    stage.camera((-0.015, 1.85, 0.34), (-0.03, 0, 0.322), 64, stop=6.3, focus=(0.14, 0.03, 0.3), size=(4, 5))


def moth_05():
    """In a window at dusk, a little brighter than the sky. In the glass a second moth is out over the town."""
    dusk_outside()
    wood = painted("Frame", (0.34, 0.32, 0.36), "Z")
    sill = painted("Sill", (0.40, 0.375, 0.40), "X")
    stage.box("Sill", (5.0, 0.44, 0.045), (0, 0.05, -0.0225), sill, edge=0.003)
    for x in (-1.02, 1.30):
        stage.box("Stile", (0.055, 0.050, 1.9), (x, -0.185, 0.95), wood, edge=0.0025)
    stage.box("Rail", (5.0, 0.050, 0.055), (0, -0.185, 0.0275), wood, edge=0.0025)
    pane = stage.plane("Pane", 5.0, 1.9, (0, -0.188, 0.95), clear_glass(), turn=(-math.pi / 2, 0, 0))
    pane.visible_shadow = False
    room(matter.plaster("Room", colour=(0.34, 0.32, 0.37)))
    stage.area("Next room", (-2.2, 3.2, 1.4), (0.0, 0.0, 0.1), (0.7, 1.8), 10.0, COOL, mirrored=False)
    moth.build(Shape(), at=(-0.21, 0.03), turn=7, lit=460.0, cord_path=[(-0.15, -0.10), (0.02, -0.12), (0.26, -0.02), (0.60, 0.06), (1.2, 0.02)])
    stage.camera((0.94, 1.38, 0.38), (-0.055, 0, 0.262), 60, stop=3.2, focus=(-0.20, 0.09, 0.34))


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
        at = ((-0.72 + rng.normal(0, 0.20)) * far, -far, low * far)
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
