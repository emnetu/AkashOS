"""Kura Hall, a timber hall in Tokyo, on an autumn afternoon. The sun is low and comes from one side.

The hall is built once, the way such a hall is built: posts on stones, beams across
them, rails between, plaster above and paper screens below. Each picture only opens
different screens and stands somewhere else.

Axes: the long side runs along Y, the garden is towards -X, Z is up. Metres.
"""

import math

import numpy as np

from kit import matter, nature, stage

from .props import leather, linen, shoe

BAY = 1.92  # between posts
POST = 0.165
WIDE, LONG = 7.2, 6 * BAY  # the main hall
RAIL = 1.84  # underside of the rail the screens run in
SUNLIGHT = (1.0, 0.80, 0.56)
SKYLIGHT = (0.70, 0.74, 1.0)


def cedar(name="Old cedar", along="Z", dark=1.0, **options):
    """Cedar that has been smoked and wiped for a century."""
    light, deep = (0.225, 0.165, 0.128), (0.085, 0.058, 0.046)
    return matter.timber(name, light=tuple(c * dark for c in light), dark=tuple(c * dark for c in deep), along=along, **{"rings": 170, "rough": 0.42, "gloss": 0.4, "contrast": 0.8, **options})


def screen_paper(name="Screen paper"):
    """Paper on a screen: thinner than the lamp's, and lit from the garden side."""
    return matter.washi(name, through=(0.60, 0.565, 0.49), back=(0.60, 0.585, 0.54), cloudiness=0.5, relief=0.5)


def screen(at, wide, tall, wood, paper, rows=8, columns=4, board=0.0):
    """A sliding screen standing at `at` (its near bottom corner), running along Y."""
    frame, bar = 0.030, 0.0085

    def put(name, y, z, long, high, thick):
        stage.box(name, (thick, long, high), (at[0], at[1] + y, at[2] + z), wood, edge=0.0009)

    put("Stile", frame / 2, tall / 2, frame, tall, 0.030)
    put("Stile", wide - frame / 2, tall / 2, frame, tall, 0.030)
    put("Top", wide / 2, tall - frame / 2, wide - 2 * frame, frame, 0.028)
    put("Foot", wide / 2, frame * 0.8, wide - 2 * frame, frame * 1.6, 0.028)
    low = frame * 1.6
    if board:
        put("Board", wide / 2, low + board / 2, wide - 2 * frame, board, 0.010)
        put("Rail", wide / 2, low + board + frame / 2, wide - 2 * frame, frame, 0.028)
        low += board + frame
    high = tall - frame
    for i in range(1, columns):
        put("Bar", frame + (wide - 2 * frame) * i / columns, (low + high) / 2, bar, high - low, 0.016)
    for i in range(1, rows):
        put("Bar", wide / 2, low + (high - low) * i / rows, wide - 2 * frame, bar, 0.013)
    a, b = frame * 0.7, wide - frame * 0.7
    corners = [(a, low - 0.004), (b, low - 0.004), (b, high + 0.004), (a, high + 0.004)]
    points = [(at[0] - 0.0090, at[1] + p, at[2] + q) for p, q in corners]
    stage.mesh("Paper", points, [(0, 1, 2, 3)], paper, smooth=False, uv=[(p + at[1] * 3.1 + at[0], q) for p, q in corners])


def floorboards(x0, x1, y0, y1, material, wide=0.24, along="Y", seed=3, z=0.0, edge=0.0004):
    """Wide boards of uneven widths, planed flush."""
    rng = np.random.default_rng(seed)
    under, g = stage.material("Subfloor")
    g.surface(g.diffuse(Color=(0.02, 0.017, 0.015)))
    stage.plane("Subfloor", x1 - x0, y1 - y0, ((x0 + x1) / 2, (y0 + y1) / 2, z - 0.028), under)
    span = (x0, x1) if along == "Y" else (y0, y1)
    run = (y0, y1) if along == "Y" else (x0, x1)
    at = span[0]
    while at < span[1] - 0.02:
        width = min(wide * rng.uniform(0.86, 1.16), span[1] - at)
        start = run[0] - rng.uniform(0, 3.4)
        while start < run[1]:
            length = rng.uniform(3.2, 4.4)
            a, b = max(start, run[0]), min(start + length, run[1])
            if b - a > 0.05:
                size = (width - 0.0010, b - a - 0.0004, 0.03)
                spot = (at + width / 2, (a + b) / 2, z - 0.015)
                if along == "X":
                    size, spot = (size[1], size[0], size[2]), (spot[1], spot[0], spot[2])
                stage.box("Floorboard", size, spot, material, edge=edge)
            start += length
        at += width


def boarded_ceiling(x0, x1, y0, y1, z, wide=0.36, batten=0.455, seed=5):
    """Thin boards laid over battens."""
    rng = np.random.default_rng(seed)
    board, strip = cedar("Ceiling", "Y", dark=1.0, rough=0.55), cedar("Batten", "X", dark=0.8, rough=0.5)
    under, g = stage.material("Loft")
    g.surface(g.diffuse(Color=(0.02, 0.017, 0.015)))
    stage.plane("Loft", x1 - x0 + 0.4, y1 - y0 + 0.4, ((x0 + x1) / 2, (y0 + y1) / 2, z + 0.03), under)
    at = x0
    while at < x1:
        stage.box("Ceiling board", (wide - 0.002, y1 - y0, 0.010), (at + wide / 2, (y0 + y1) / 2, z + rng.normal(0.006, 0.0006)), board, edge=0.001)
        at += wide
    for x, y, size in ((x0, (y0 + y1) / 2, (0.13, y1 - y0, 0.075)), (x1, (y0 + y1) / 2, (0.13, y1 - y0, 0.075)), ((x0 + x1) / 2, y0, (x1 - x0, 0.13, 0.075)), ((x0 + x1) / 2, y1, (x1 - x0, 0.13, 0.075))):
        stage.box("Cornice", size, (x, y, z - 0.030), strip, edge=0.003)
    for y in np.arange(y0 + batten / 2, y1, batten):
        stage.box("Batten", (x1 - x0, 0.030, 0.026), ((x0 + x1) / 2, y, z - 0.012), strip, edge=0.0015)


def log_beam(start, end, radius, material, seed=1, sag=0.05):
    """A beam that is still a tree: a little bent, a little uneven."""
    rng = np.random.default_rng(seed)
    start, end = np.asarray(start, float), np.asarray(end, float)
    t = np.linspace(0, 1, 60)[:, None]
    path = start + (end - start) * t
    path[:, 2] += (np.sin(t[:, 0] * math.pi) * sag) + rng.normal(0, 0.012) * np.sin(t[:, 0] * 5 + rng.uniform(0, 6))
    path[:, 1] += rng.normal(0, 0.03) * np.sin(t[:, 0] * 4 + rng.uniform(0, 6))
    thick = radius * (1.08 - 0.16 * t[:, 0] + 0.03 * np.sin(t[:, 0] * 9 + rng.uniform(0, 6)))
    return stage.tube("Beam", path, thick, material, sides=40)


AUTUMN = [(0.15, 0.17, 0.045), (0.36, 0.27, 0.055), (0.52, 0.21, 0.045), (0.42, 0.085, 0.035)]
EVERGREEN = [(0.022, 0.036, 0.012), (0.045, 0.064, 0.020), (0.085, 0.100, 0.032)]


def garden(maples=(), azaleas=(), near=None, beyond=True, seed=31):
    """Moss, clipped azaleas and a few maples inside a plastered wall.

    A maple is (x, y, height, seed) and an azalea (x, y, radius). `near` is the part
    of the ground (x0, x1, y0, y1) the lens is close enough to that moss needs stems.
    `beyond` puts taller trees behind the wall, so the sky begins above them.
    """
    rng = np.random.default_rng(seed)
    moss, g = stage.material("Moss")
    spot = g.coords().outputs["Object"]
    patch = g.noise(Vector=spot, Scale=1.3, Detail=5, Roughness=0.6).outputs["Factor"]
    tuft = g.noise(Vector=spot, Scale=60, Detail=4, Roughness=0.7).outputs["Factor"]
    tone = g.mix((0.030, 0.034, 0.012), (0.070, 0.072, 0.027), g.plus(g.fit(patch, 0.3, 0.7, 0, 0.6), g.fit(tuft, 0.3, 0.7, 0, 0.4)))
    tone = g.mix(tone, (0.085, 0.066, 0.048), g.fit(g.noise(Vector=spot, Scale=0.55, Detail=4).outputs["Factor"], 0.54, 0.68))
    g.surface(g.diffuse(Color=tone, Normal=g.bump(Strength=0.9, Distance=0.03, Height=g.plus(tuft, g.times(patch, 2.0)))))
    stage.plane("Court", 60, 180, (-30.05, 50, -0.55), moss)
    if near:
        x0, x1, y0, y1 = near
        many = int((x1 - x0) * (y1 - y0) / 0.032**2)
        stems = nature.foliage("Moss stems", [(0.022, 0.028, 0.008), (0.048, 0.056, 0.014), (0.092, 0.094, 0.026)], shine=0.05)
        at = np.c_[rng.uniform(x0, x1, many), rng.uniform(y0, y1, many), np.full(many, -0.552)]
        turn = rng.normal(0, 0.1, many), rng.normal(0, 0.1, many), rng.uniform(0, 6.3, many)
        stage.scatter("Moss cushions", [nature.moss_tuft(f"Tuft.{k}", 70 + k, stems) for k in range(5)], nature.rows(at, turn, rng.uniform(0.7, 1.35, many)))

    plaster_wall = matter.plaster("Garden wall", colour=(0.36, 0.335, 0.33))
    stage.box("Garden wall", (0.3, 140, 1.7), (-15, 46, 0.2), plaster_wall, edge=0)
    tile, g = stage.material("Roof tile")
    ribs = g.wave(Vector=g.coords().outputs["Object"], bands_direction="Y", Scale=1.1, Distortion=0.1).outputs["Factor"]
    g.surface(g.principled(**{"Base Color": (0.060, 0.062, 0.074), "Roughness": 0.45, "Normal": g.bump(Strength=1.0, Distance=0.05, Height=ribs)}))
    for side in (-1, 1):
        stage.box("Coping", (0.42, 140, 0.05), (-15 + 0.17 * side, 46, 1.13), tile, edge=0.01, turn=(0, 0.42 * side, 0))
    stage.box("Ridge", (0.16, 140, 0.12), (-15, 46, 1.25), tile, edge=0.03)

    green = nature.foliage("Azalea", EVERGREEN)
    if beyond:
        crowns = [nature.crown((-20.5 - rng.uniform(0, 7), y + rng.uniform(-1.2, 1.2), rng.uniform(-0.2, 0.8)), rng.uniform(1.7, 2.7), rng.uniform(2.6, 4.4), 60 + k, patch=0.27) for k, y in enumerate(np.arange(-14, 90, 3.0))]
        stage.scatter("Trees beyond", [nature.leaf_patch(f"Far patch.{k}", 50 + k, green, many=120) for k in range(5)], np.concatenate(crowns))
    if azaleas:
        stage.scatter("Azaleas", [nature.leaf_patch(f"Patch.{k}", 40 + k, green) for k in range(5)], np.concatenate([nature.dome((x, y, -0.56), size, 11 + k) for k, (x, y, size) in enumerate(azaleas)]))
    turned = nature.foliage("Maple", AUTUMN)
    if maples:
        bark = cedar("Maple bark", dark=0.26, rough=0.8, gloss=0.2)
        stage.scatter("Maple leaves", [nature.maple_spray(f"Spray.{k}", 10 + k, turned) for k in range(6)], np.concatenate([nature.maple((x, y, -0.55), tall, one, bark) for x, y, tall, one in maples]))
    dry = [nature.fallen(f"Fallen.{k}", 90 + k, turned) for k in range(7)]
    many = 900
    at = np.c_[-1.35 - rng.gamma(1.7, 2.0, many), rng.uniform(-6, 14, many), np.full(many, -0.541)]
    stage.scatter("Fallen leaves", dry, nature.rows(at, (rng.normal(0, 0.3, many), rng.normal(0, 0.3, many), rng.uniform(0, 6.3, many)), rng.uniform(0.028, 0.046, many)))


def hall(open_screens=(), cleared=(), ceiling=3.05):
    """The main hall. `open_screens` are the bays (0 to 5) half opened, `cleared` those with no screens at all."""
    post, rail, deck = cedar("Post", "Z"), cedar("Rail", "Y"), cedar("Cross rail", "X")
    floor = cedar("Floor", "Y", dark=1.35, rough=0.27, gloss=0.55)
    grille = cedar("Screen wood", "Z", dark=1.5, rough=0.5)
    wall = matter.plaster("Clay plaster", colour=(0.50, 0.468, 0.45), clouds=0.06, relief=0.8)
    paper = screen_paper()

    floorboards(0, WIDE, 0, LONG, floor)
    for i in range(7):
        y = i * BAY
        for x in (0, WIDE):
            stage.box("Post", (POST, POST, 4.4), (x, y, 2.2), post, edge=0.006)
        if i % 2 == 0:
            log_beam((-0.3, y, ceiling + 0.16), (WIDE + 0.3, y, ceiling + 0.16), 0.17, deck, seed=i + 2)
    for x in (0, WIDE):
        stage.box("Lintel", (0.125, LONG, 0.10), (x, LONG / 2, RAIL + 0.05), rail, edge=0.004)
        stage.box("Rail", (0.05, LONG, 0.115), (x + (0.095 if x == 0 else -0.095), LONG / 2, RAIL + 0.165), rail, edge=0.004)
        stage.box("Plate", (0.20, LONG + 0.6, 0.24), (x, LONG / 2, ceiling), rail, edge=0.008)
        stage.box("Wall above", (0.07, LONG, ceiling + 0.75 - RAIL), (x, LONG / 2, (ceiling + 0.75 + RAIL) / 2), wall, edge=0)
    stage.box("Sill", (0.14, LONG, 0.045), (0, LONG / 2, 0.012), rail, edge=0.003)

    stage.box("Far side", (0.07, LONG, RAIL + 0.2), (WIDE, LONG / 2, RAIL / 2 - 0.05), wall, edge=0)
    for y in (0.0, LONG):
        stage.box("End wall", (WIDE, 0.07, 4.4), (WIDE / 2, y, 2.05), wall, edge=0)
    for x in (BAY * 1.25, WIDE - BAY * 1.25):
        stage.box("End post", (POST, POST, 4.2), (x, LONG, 2.1), post, edge=0.006)
    stage.box("End rail", (WIDE, 0.05, 0.115), (WIDE / 2, LONG - 0.075, RAIL + 0.165), deck, edge=0.004)
    boarded_ceiling(0, WIDE, 0, LONG, ceiling + 0.60)

    inside = (BAY - POST) / 2
    for i in range(6):
        y = i * BAY + POST / 2
        if i in cleared:
            continue
        if i in open_screens:
            # Pushed behind its neighbour, so half of the bay is open.
            for off in (0.018, -0.018):
                screen((off, y + inside, 0.035), inside, RAIL - 0.035, grille, paper, board=0.30)
        else:
            screen((0.018, y, 0.035), inside + 0.012, RAIL - 0.035, grille, paper, board=0.30)
            screen((-0.018, y + inside - 0.012, 0.035), inside + 0.012, RAIL - 0.035, grille, paper, board=0.30)
    # A veranda, its outer posts and the eaves above it.
    floorboards(-1.15, -0.09, -1, LONG + 1, cedar("Veranda", "Y", dark=1.5, rough=0.45), wide=0.13, seed=8, z=-0.03)
    for i in range(-1, 8):
        stage.box("Outer post", (0.115, 0.115, 3.2), (-1.12, i * BAY, 1.3), post, edge=0.005)
    stage.box("Outer plate", (0.13, LONG + 4, 0.16), (-1.12, LONG / 2, 2.62), rail, edge=0.005)
    stage.box("Eaves", (2.6, LONG + 5, 0.09), (-1.35, LONG / 2, 2.93), cedar("Eaves", "X", dark=0.7), edge=0, turn=(0, -0.28, 0))


def afternoon(ray, strength=11.0, sky=1.1, softness=0.7, seen=0.5):
    """A low sun and an open sky. `seen` is how bright the sky looks to the lens itself.

    A room is so much darker than the sky that a photographer holds the window back
    when printing. Here the sky keeps lighting the room but the lens sees less of it.
    """
    g, out = stage.world(SKYLIGHT, sky)
    up = g.split(Vector=g.coords().outputs["Generated"]).outputs["Z"]
    held = g.ramp(g.fit(up, 0.0, 0.42), [(0.0, (1.0, 0.94, 0.88)), (0.35, (0.94, 0.92, 0.96)), (1.0, (0.70, 0.76, 0.93))])
    both = g.blend(Factor=g.light_path().outputs["Is Camera Ray"])
    g.feed(both.inputs[1], g.background(Color=SKYLIGHT, Strength=sky))
    g.feed(both.inputs[2], g.background(Color=held, Strength=seen))
    g.feed(out.inputs["Surface"], both)
    stage.sun("Sun", ray, strength, SUNLIGHT, softness=softness)


def shadow_of(name, at, ray, tall, pieces, facing=1):
    """Someone who is only ever seen as a shadow, so an outline is all there is.

    `pieces` are closed outlines in metres for a person 1.70 tall: right, then up,
    as seen with the sun at your back. `facing` is 1 for right and -1 for left.
    """
    made, g = stage.material("Someone")
    g.surface(g.diffuse(Color=(0.03, 0.03, 0.03)))
    ray = np.asarray(ray, float)
    right = np.array([ray[1], -ray[0], 0]) / math.hypot(ray[0], ray[1])
    for piece in pieces:
        rim = stage.smooth_path(np.asarray(piece, float), 180, closed=True)[:-1] * tall / 1.70
        points = np.asarray(at, float) + rim[:, :1] * right * facing + rim[:, 1:] * np.array([0, 0, 1.0])
        thing = stage.mesh(name, points, [tuple(range(len(points)))], made, smooth=False)
        thing.visible_camera = thing.visible_glossy = False


def oval(x, z, rx, rz, turn=0.0):
    a = np.linspace(0, 2 * math.pi, 14, endpoint=False)
    c, s = math.cos(turn), math.sin(turn)
    return [(x + rx * math.cos(q) * c - rz * math.sin(q) * s, z + rx * math.cos(q) * s + rz * math.sin(q) * c) for q in a]


# In profile, a hand in his coat pocket, listening. Faces right; the hall turns him towards her.
LISTENING = (
    [(0.038, 1.462), (0.050, 1.503), (0.086, 1.498), (0.103, 1.514), (0.099, 1.535), (0.109, 1.548), (0.105, 1.565), (0.133, 1.580), (0.111, 1.617), (0.112, 1.650), (0.094, 1.690), (0.048, 1.720), (-0.018, 1.722), (-0.072, 1.697), (-0.101, 1.650), (-0.100, 1.600), (-0.078, 1.556), (-0.064, 1.515), (-0.072, 1.462)],
    [(-0.058, 1.492), (-0.112, 1.440), (-0.148, 1.340), (-0.150, 1.210), (-0.130, 1.080), (-0.140, 0.940), (-0.156, 0.780), (-0.164, 0.600), (0.128, 0.595), (0.126, 0.820), (0.116, 0.980), (0.114, 1.120), (0.122, 1.250), (0.108, 1.370), (0.062, 1.446), (0.036, 1.486)],
    [(-0.030, 1.415), (-0.092, 1.330), (-0.140, 1.190), (-0.186, 1.085), (-0.172, 1.035), (-0.110, 1.010), (0.010, 0.955), (0.062, 0.925), (0.066, 0.975), (-0.020, 1.040), (-0.076, 1.100), (-0.020, 1.250), (0.030, 1.390)],
    [(-0.110, 0.66), (-0.092, 0.34), (-0.086, 0.07), (-0.108, 0.0), (0.096, 0.0), (0.080, 0.036), (-0.010, 0.080), (0.004, 0.34), (0.030, 0.66)],
    [(-0.010, 0.66), (0.024, 0.34), (0.046, 0.07), (0.026, 0.0), (0.232, 0.0), (0.212, 0.038), (0.124, 0.080), (0.118, 0.34), (0.112, 0.66)],
)  # fmt: skip

# In profile, hair pinned up, whispering "book it".
TALKING = (
    [(0.030, 1.440), (0.040, 1.482), (0.078, 1.484), (0.092, 1.502), (0.090, 1.522), (0.098, 1.536), (0.094, 1.554), (0.114, 1.572), (0.097, 1.606), (0.096, 1.640), (0.076, 1.684), (0.026, 1.706), (-0.036, 1.700), (-0.080, 1.662), (-0.096, 1.610), (-0.088, 1.556), (-0.060, 1.516), (-0.048, 1.480), (-0.050, 1.440)],
    oval(-0.104, 1.664, 0.042, 0.040),
    [(-0.055, 1.462), (-0.104, 1.396), (-0.132, 1.270), (-0.122, 1.100), (-0.140, 0.850), (-0.176, 0.545), (0.150, 0.540), (0.142, 0.800), (0.118, 1.030), (0.126, 1.170), (0.122, 1.290), (0.086, 1.400), (0.044, 1.458)],
    [(-0.030, 1.360), (-0.052, 1.180), (-0.040, 1.060), (0.020, 1.020), (0.110, 1.048), (0.176, 1.080), (0.206, 1.108), (0.222, 1.094), (0.214, 1.064), (0.176, 1.024), (0.100, 0.982), (0.010, 0.950), (0.020, 1.120), (0.050, 1.330)],
    [(-0.085, 0.60), (-0.070, 0.32), (-0.060, 0.06), (-0.085, 0.0), (0.095, 0.0), (0.075, 0.034), (0.000, 0.075), (0.016, 0.32), (0.030, 0.60)],
    [(0.000, 0.60), (0.030, 0.32), (0.050, 0.06), (0.030, 0.0), (0.215, 0.0), (0.190, 0.036), (0.112, 0.075), (0.112, 0.32), (0.110, 0.60)],
)  # fmt: skip


def curtain(at, wide, drop, panels, material, seed=4):
    """A split doorway curtain on a pole, running along Y and stirring a little."""
    rng = np.random.default_rng(seed)
    each = wide / panels
    for k in range(panels):
        u, v = np.meshgrid(np.linspace(0, 1, 60), np.linspace(0, 1, 50))
        sway = rng.normal(0.02, 0.018)
        swell = sum(rng.normal(0, 0.011) * np.sin(u * math.pi * f + rng.uniform(0, 6)) for f in (1, 2, 3.2))
        x = (swell + sway * v) * v**0.8
        y = (k + 0.015 + 0.97 * u) * each + rng.normal(0, 0.012) * v**2
        grid = np.stack([at[0] + x, at[1] + y, at[2] - v * drop * (1 + 0.006 * np.sin(u * 5 + k))], -1)
        stage.sheet("Curtain", grid, material, uv=np.stack([u * each + k, v * drop], -1))


def umbrella(at, lean, long, paper, wood, ribs=40):
    """A closed oiled-paper umbrella, all ribs and shadow."""
    part = np.linspace(0, 1, 60)
    around = np.linspace(0, 2 * math.pi, ribs * 6, endpoint=False)
    thick = np.interp(part, (0, 0.04, 0.12, 0.6, 0.9, 1.0), (0.010, 0.017, 0.022, 0.031, 0.029, 0.014))
    ridge = 1 - 0.16 * np.abs(np.sin(around * ribs / 2)) ** 0.7
    grid = np.stack([thick[:, None] * ridge * np.cos(around), thick[:, None] * ridge * np.sin(around), np.repeat((part * long * 0.72 + long * 0.28)[:, None], len(around), 1)], -1)
    canopy = stage.sheet("Umbrella", grid, paper, closed=True)
    handle = stage.tube("Handle", [(0, 0, 0), (0, 0, long * 0.15), (0, 0, long * 0.34)], 0.0085, wood, sides=20)
    tip = stage.tube("Tip", [(0, 0, long * 0.99), (0, 0, long * 1.05)], (0.011, 0.007), wood, sides=20)
    for thing in (canopy, handle, tip):
        thing.matrix_world = stage.place(at, lean)


def mats(across, along, seed=2):
    """Lays straw mats two units long so that no four corners ever meet."""
    rng = np.random.default_rng(seed)
    grid, laid = -np.ones((across, along), int), []

    def crossing(i, j):
        if not (0 < i < across and 0 < j < along):
            return False
        four = {grid[i - 1, j - 1], grid[i, j - 1], grid[i - 1, j], grid[i, j]}
        return -1 not in four and len(four) == 4

    def lay():
        free = np.argwhere(grid < 0)
        if not len(free):
            return True
        i, j = free[0]
        for di, dj in rng.permutation([(1, 0), (0, 1)]):
            if i + di < across and j + dj < along and grid[i + di, j + dj] < 0:
                grid[i, j] = grid[i + di, j + dj] = len(laid)
                laid.append((i, j, di, dj))
                if not any(crossing(a, b) for a in range(i, i + 3) for b in range(j, j + 3)) and lay():
                    return True
                laid.pop()
                grid[i, j] = grid[i + di, j + dj] = -1
        return False

    lay()
    return laid


def straw(name="Straw mat"):
    made, g = stage.material(name)
    spot = g.coords().outputs["Object"]
    ribs = g.wave(Vector=spot, bands_direction="Y", Scale=46, Distortion=0.4, Detail=1).outputs["Factor"]
    reed = g.noise(Vector=g.mapping(Vector=spot, Scale=(5, 420, 1)), Scale=1, Detail=4, Roughness=0.7).outputs["Factor"]
    age = g.noise(Vector=spot, Scale=2.2, Detail=3).outputs["Factor"]
    tone = g.mix((0.40, 0.355, 0.235), (0.56, 0.50, 0.36), g.plus(g.fit(reed, 0.3, 0.7, 0, 0.65), g.fit(age, 0.3, 0.7, 0, 0.35)))
    each = g.hsv(Color=tone, Value=g.fit(g.object().outputs["Random"], 0, 1, 0.92, 1.06))
    bump = g.bump(Strength=0.5, Distance=0.0009, Height=g.plus(g.times(ribs, 0.8), g.times(reed, 0.4)))
    g.surface(g.principled(**{"Base Color": each, "Roughness": 0.52, "Sheen Weight": 0.15, "Normal": bump}))
    return made


def second_room():
    """Smaller, colder, floored with mats, with one long low window on the garden."""
    unit, across, along = 0.91, 4, 6
    wide, long, tall = across * unit, along * unit, 2.42
    post, rail, beam = cedar("Post", "Z"), cedar("Rail", "Y"), cedar("Cross rail", "X")
    wall = matter.plaster("Clay plaster", colour=(0.50, 0.468, 0.46), clouds=0.07, relief=0.9)
    mat, border = straw(), linen("Mat border", (0.050, 0.052, 0.070), thin=0.0)
    under, g = stage.material("Subfloor")
    g.surface(g.diffuse(Color=(0.02, 0.017, 0.015)))
    stage.plane("Subfloor", wide + 1, long + 1, (wide / 2, long / 2, -0.055), under)
    for i, j, di, dj in mats(across, along):
        size = ((1 + di) * unit - 0.003, (1 + dj) * unit - 0.003, 0.05)
        at = ((i + (1 + di) / 2) * unit, (j + (1 + dj) / 2) * unit, -0.025)
        # Reeds run across the mat, so a mat laid the other way catches the light differently.
        stage.box("Mat", (max(size[0], size[1]), min(size[0], size[1]), size[2]), at, mat, edge=0.003, turn=(0, 0, 0 if di else math.pi / 2))
        for side in (-1, 1):
            strip = stage.plane("Border", max(size[0], size[1]) + 0.002, 0.028, material=border)
            shift = side * (min(size[0], size[1]) / 2 - 0.015)
            strip.location = (at[0] + (0 if di else -shift), at[1] + (shift if di else 0), 0.0008)
            strip.rotation_euler = (0, 0, 0 if di else math.pi / 2)

    low, high, left, right = 0.30, 1.80, 0.62, 4.62
    stage.box("Under window", (0.09, long, low), (0, long / 2, low / 2), wall, edge=0)
    stage.box("Over window", (0.09, long, tall - high), (0, long / 2, (tall + high) / 2), wall, edge=0)
    stage.box("Beside window", (0.09, left, tall), (0, left / 2, tall / 2), wall, edge=0)
    stage.box("Beside window", (0.09, long - right, tall), (0, (long + right) / 2, tall / 2), wall, edge=0)
    stage.box("Shelf", (0.30, right - left + 0.10, 0.038), (0.06, (left + right) / 2, low + 0.012), cedar("Shelf", "Y", dark=1.3, rough=0.3), edge=0.004)
    stage.box("Head", (0.13, right - left + 0.10, 0.055), (0, (left + right) / 2, high), rail, edge=0.004)
    for k in range(4):
        y = left + (right - left) * k / 3
        stage.box("Mullion", (0.075 if k in (0, 3) else 0.050, 0.055 if k in (0, 3) else 0.036, high - low), (0, y, (low + high) / 2), post, edge=0.003)
    stage.box("Glazing bar", (0.022, right - left, 0.018), (-0.005, (left + right) / 2, low + 0.44), rail, edge=0.002)
    third = (right - left) / 3
    screen((0.045, right - third * 0.86, low + 0.032), third * 0.86, high - low - 0.06, cedar("Screen wood", "Z", dark=1.5, rough=0.5), screen_paper(), rows=6, columns=4)

    stage.box("Back wall", (0.09, long, tall), (wide + 0.045, long / 2, tall / 2), wall, edge=0)
    for y in (-0.045, long + 0.045):
        stage.box("End wall", (wide, 0.09, tall), (wide / 2, y, tall / 2), wall, edge=0)
    for x in (0.0, wide):
        for y in (0.0, long):
            stage.box("Post", (0.12, 0.12, tall), (x, y, tall / 2), post, edge=0.005)
    stage.box("Post", (0.105, 0.105, tall), (wide + 0.01, long * 0.58, tall / 2), post, edge=0.005)
    stage.box("End post", (0.105, 0.105, tall), (wide * 0.44, long + 0.01, tall / 2), post, edge=0.005)
    for y in (0.012, long - 0.012):
        stage.box("End rail", (wide, 0.035, 0.095), (wide / 2, y, high + 0.05), beam, edge=0.003)
    stage.box("Back rail", (0.035, long, 0.095), (wide - 0.012, long / 2, high + 0.05), rail, edge=0.003)
    for x, size in ((wide - 0.010, (0.018, long, 0.045)), (0.055, (0.018, long, 0.045))):
        stage.box("Skirting", size, (x, long / 2, 0.022), rail, edge=0.002)
    stage.box("Skirting", (wide, 0.018, 0.045), (wide / 2, long - 0.010, 0.022), beam, edge=0.002)
    boarded_ceiling(0, wide, 0, long, tall - 0.03)


def doorway():
    """The way in: a stone floor, a high step, a curtain, and whatever people leave behind."""
    wide, head, deep = 1.86, 2.02, 1.45  # opening, and how far the step is from the door
    post, rail = cedar("Post", "Z", dark=0.9), cedar("Rail", "Y", dark=0.9)
    wall = matter.plaster("Clay plaster", colour=(0.46, 0.43, 0.42), clouds=0.07, relief=0.9)
    floorboards(deep, 7.0, -3.2, 3.2, cedar("Floor", "X", dark=1.35, rough=0.24, gloss=0.6), wide=0.22, along="X", seed=6, edge=0)
    stage.box("Step", (0.17, 6.4, 0.20), (deep + 0.02, 0, -0.095), cedar("Step", "Y", dark=1.25, rough=0.22, gloss=0.6), edge=0.012)
    stage.box("Riser", (0.03, 6.4, 0.22), (deep + 0.03, 0, -0.24), rail, edge=0)
    stone, g = stage.material("Stone floor")
    spot = g.coords().outputs["Object"]
    cloud = g.noise(Vector=spot, Scale=5, Detail=7, Roughness=0.62).outputs["Factor"]
    grit = g.noise(Vector=spot, Scale=230, Detail=3).outputs["Factor"]
    tone = g.mix((0.070, 0.067, 0.074), (0.165, 0.156, 0.160), g.plus(g.fit(cloud, 0.3, 0.7, 0, 0.7), g.fit(grit, 0.3, 0.7, 0, 0.3)))
    g.surface(g.principled(**{"Base Color": tone, "Roughness": g.fit(cloud, 0.3, 0.7, 0.62, 0.42), "Normal": g.bump(Strength=0.6, Distance=0.004, Height=g.plus(g.times(cloud, 1.0), g.times(grit, 0.22)))}))
    ground = -0.26
    stage.box("Stone floor", (deep + 0.9, 6.4, 0.10), (deep / 2 - 0.42, 0, ground - 0.05), stone, edge=0.01)
    for y in (-wide / 2 - 0.06, wide / 2 + 0.06):
        stage.box("Door post", (0.15, 0.13, 3.4), (0, y, ground + 1.7), post, edge=0.006)
    stage.box("Door head", (0.14, 6.4, 0.16), (0, 0, head + 0.08), rail, edge=0.005)
    for a, b in ((-3.2, -wide / 2 - 0.1), (wide / 2 + 0.1, 3.2)):
        stage.box("Wall", (0.09, b - a, 3.4), (0.0, (a + b) / 2, ground + 1.7), wall, edge=0)
    stage.box("Over door", (0.09, 6.4, 1.2), (0, 0, head + 0.72), wall, edge=0)
    for y in (-3.2, 3.2):
        stage.box("Side wall", (7.4, 0.09, 3.6), (3.5, y, ground + 1.8), wall, edge=0)
    stage.box("Behind", (0.09, 6.4, 3.6), (7.05, 0, ground + 1.8), wall, edge=0)
    boarded_ceiling(0, 7.0, -3.2, 3.2, 2.85)
    # The door itself, pushed most of the way behind the wall.
    door = cedar("Door", "Z", dark=1.1)
    for k in range(9):
        stage.box("Lattice", (0.024, 0.017, head - ground - 0.10), (-0.075, wide / 2 - 0.30 + k * 0.046, (head + ground) / 2), door, edge=0.0015)
    for z in (ground + 0.09, (head + ground) / 2 + 0.2, head - 0.06):
        stage.box("Lattice rail", (0.030, 0.42, 0.055), (-0.075, wide / 2 - 0.10, z), door, edge=0.002)
    stage.tube("Pole", [(0.09, -wide / 2 - 0.02, head - 0.06), (0.09, 0, head - 0.063), (0.09, wide / 2 + 0.02, head - 0.06)], 0.013, cedar("Pole", "Y", dark=1.6), sides=20)
    curtain((0.09, -wide / 2 + 0.03, head - 0.045), wide - 0.06, 0.62, 3, linen("Curtain", (0.040, 0.042, 0.070)))
    canvas, rubber = linen("Canvas", (0.52, 0.485, 0.43), weave=2600, thin=0.0), leather("Rubber", (0.42, 0.39, 0.35), 0.55)
    hide, stacked = leather("Leather", (0.062, 0.027, 0.016), 0.6, shine=0.12), leather("Stacked sole", (0.050, 0.030, 0.022), 0.5)
    for left, y in ((True, 0.200), (False, 0.312)):
        shoe((1.02, y, ground), math.pi + (0.05 if left else -0.03), left, hide, stacked, long=0.285, rise=1.08)
    for left, y in ((True, -0.150), (False, -0.052)):
        shoe((0.98, y, ground), math.pi + (0.16 if left else 0.09), left, canvas, rubber, long=0.245, slim=0.93)
    oiled = matter.washi("Oiled paper", through=(0.30, 0.10, 0.05), back=(0.20, 0.050, 0.032), body=1.6)
    ochre = matter.washi("Oiled paper, ochre", through=(0.36, 0.22, 0.08), back=(0.27, 0.17, 0.075), body=1.6)
    bamboo = cedar("Bamboo", "Z", dark=1.7)
    umbrella((0.30, -wide / 2 + 0.16, ground), (0.05, -0.20, 0.3), 0.86, oiled, bamboo)
    umbrella((0.34, -wide / 2 + 0.05, ground), (0.04, -0.17, 0.9), 0.80, ochre, bamboo)
    split = nature.weathered("Stepping stone", (0.020, 0.020, 0.023), (0.066, 0.063, 0.066), moss=0.6)
    for n, (x, y, r) in enumerate(((-1.20, 0.22, 0.33), (-2.02, -0.14, 0.38), (-2.95, 0.26, 0.31), (-3.85, -0.05, 0.37), (-4.95, 0.22, 0.34))):
        around, out = np.linspace(0, 2 * math.pi, 120, endpoint=False), np.concatenate([np.linspace(0, 0.86, 26), np.linspace(0.88, 1.0, 14)])
        # Split stone: a few flat sides, no two alike.
        flat = sum(np.abs(np.cos((around - a) / 2)) ** 14 * b for a, b in zip(np.random.default_rng(40 + n).uniform(0, 6.28, 5), (0.16, 0.13, 0.10, 0.12, 0.08)))
        rim = r * (1.04 - flat + 0.025 * np.sin(around * 5 + n))
        px, py = out[:, None] * rim * np.cos(around), out[:, None] * rim * 1.18 * np.sin(around)
        top = 0.075 * (1 - np.clip((out - 0.80) / 0.20, 0, 1) ** 2.6)[:, None] + 0.006 * stage.ripples(px, py, 0.34, 70 + n) + 0.0022 * stage.ripples(px, py, 0.09, 80 + n)
        stage.sheet("Stepping stone", np.stack([x + px, y + py, -0.592 + top], -1), split, closed=True)


def kura_01():
    """The main hall with nothing in it."""
    hall(open_screens=(1, 2, 4, 5))
    garden(maples=((-6.6, 5.6, 3.9, 5), (-10.5, 12.5, 4.4, 8)), azaleas=((-9.5, 3.4, 0.9), (-11, 8.5, 1.2), (-8.4, 9.6, 0.7)))
    afternoon((0.80, 0.30, -0.31), sky=2.4, seen=0.26)
    stage.camera((5.55, 0.40, 1.16), (2.45, 8.2, 1.22), 25, stop=5.6, focus=(1.0, 6.0, 0.6))


def kura_02():
    """Half past four. The shadows reached the far wall before we did."""
    hall(open_screens=(2, 3, 4), cleared=(1,))
    garden(beyond=False)  # out of sight here, and tall enough to stop so low a sun
    ray = np.array([0.90, 0.22, -0.108])
    afternoon(ray, strength=8.0, sky=0.9, softness=0.45)
    shadow_of("Listening", (-0.45, 2.36, 0), ray, 1.76, LISTENING, facing=-1)
    shadow_of("Talking", (-0.40, 2.90, 0), ray, 1.66, TALKING)
    stage.camera((1.55, 1.05, 1.46), (6.35, 4.85, 0.44), 33, stop=5.6, focus=(6.6, 4.6, 0.4), size=(16, 9))


def kura_03():
    """Where the shoes come off."""
    doorway()
    garden(maples=((-7.4, 3.6, 4.2, 5), (-5.6, -4.3, 4.4, 8)), azaleas=((-6.6, -1.75, 0.80), (-7.9, -0.55, 1.05), (-9.6, 1.5, 1.25), (-6.0, 1.95, 0.60), (-10.8, -2.4, 1.3)), near=(-6.4, -1.36, -2.0, 2.3), seed=12)
    afternoon((0.80, 0.27, -0.36), strength=11.0, sky=1.3, seen=0.62)
    stage.camera((3.62, -0.34, 1.44), (0.35, 0.03, 0.40), 38, stop=2.4, focus=(0.90, 0.08, -0.2), size=(2, 3))


def kura_04():
    """The second room. Colder, with the better window."""
    second_room()
    garden(maples=((-6.8, 6.0, 4.1, 5), (-11.0, 12.0, 4.6, 8)), azaleas=((-8.6, 4.4, 0.75), (-10.2, 8.6, 1.15), (-12.4, 6.6, 1.0)), seed=9)
    afternoon((0.80, 0.24, -0.255), strength=10.0, sky=2.6, seen=0.72)
    stage.camera((3.28, 0.34, 1.10), (1.32, 4.2, 0.72), 23, stop=2.2, focus=(1.9, 3.4, 0.1))
