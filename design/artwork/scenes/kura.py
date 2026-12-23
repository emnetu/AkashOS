"""Kura Hall, a timber hall in Tokyo, on an autumn afternoon. The sun is low and comes from one side.

The hall is built once, the way such a hall is built: posts on stones, beams across
them, rails between, plaster above and paper screens below. Each picture only opens
different screens and stands somewhere else.

Axes: the long side runs along Y, the garden is towards -X, Z is up. Metres.
"""

import math

import numpy as np

from kit import matter, stage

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


def screen(at, wide, tall, wood, paper, along="Y", rows=8, columns=4, board=0.0):
    """A sliding screen standing at `at` (its near bottom corner), running along Y or X."""
    frame, bar = 0.030, 0.0085
    thing = []

    def put(name, a, z, size_a, size_z, thick, material, off=0.0):
        size = (thick, size_a, size_z) if along == "Y" else (size_a, thick, size_z)
        spot = (at[0] + off, at[1] + a, at[2] + z) if along == "Y" else (at[0] + a, at[1] + off, at[2] + z)
        thing.append(stage.box(name, size, spot, material, edge=0.0009))

    put("Stile", frame / 2, tall / 2, frame, tall, 0.030, wood)
    put("Stile", wide - frame / 2, tall / 2, frame, tall, 0.030, wood)
    put("Top", wide / 2, tall - frame / 2, wide - 2 * frame, frame, 0.028, wood)
    put("Foot", wide / 2, frame * 0.8, wide - 2 * frame, frame * 1.6, 0.028, wood)
    low = frame * 1.6
    if board:
        put("Board", wide / 2, low + board / 2, wide - 2 * frame, board, 0.010, wood)
        put("Rail", wide / 2, low + board + frame / 2, wide - 2 * frame, frame, 0.028, wood)
        low += board + frame
    high = tall - frame
    for i in range(1, columns):
        put("Bar", frame + (wide - 2 * frame) * i / columns, (low + high) / 2, bar, high - low, 0.016, wood)
    for i in range(1, rows):
        put("Bar", wide / 2, low + (high - low) * i / rows, wide - 2 * frame, bar, 0.013, wood)
    a, b = frame * 0.7, wide - frame * 0.7
    corners = [(a, low - 0.004), (b, low - 0.004), (b, high + 0.004), (a, high + 0.004)]
    if along == "Y":
        points = [(at[0] - 0.0090, at[1] + p, at[2] + q) for p, q in corners]
    else:
        points = [(at[0] + p, at[1] - 0.0090, at[2] + q) for p, q in corners]
    sheet = stage.mesh("Paper", points, [(0, 1, 2, 3)], paper, smooth=False, uv=[(p + at[1] * 3.1 + at[0], q) for p, q in corners])
    return [*thing, sheet]


def floorboards(x0, x1, y0, y1, material, wide=0.24, along="Y", seed=3, z=0.0):
    """Wide boards, none quite the same, each with a slightly different lie."""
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
                size = (width - 0.0022, b - a - 0.0016, 0.03)
                spot = (at + width / 2, (a + b) / 2, z - 0.015 + rng.normal(0, 0.0005))
                if along == "X":
                    size, spot = (size[1], size[0], size[2]), (spot[1], spot[0], spot[2])
                tilt = (rng.normal(0, 0.0011), rng.normal(0, 0.0016), 0) if along == "Y" else (rng.normal(0, 0.0016), rng.normal(0, 0.0011), 0)
                stage.box("Floorboard", size, spot, material, edge=0.0016, turn=tilt)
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


def garden(clear=(), trees=26, seed=31, shrubs=()):
    """A pale gravel court with trees beyond it, only ever seen soft. `clear` keeps (y0, y1) free of trees."""
    rng = np.random.default_rng(seed)
    leaf, g = stage.material("Leaves")
    colour = g.ramp(g.object().outputs["Random"], [(0.0, (0.055, 0.075, 0.035)), (0.5, (0.130, 0.140, 0.055)), (0.8, (0.33, 0.190, 0.055)), (1.0, (0.36, 0.115, 0.050))])
    both = g.both()
    g.feed(both.inputs[0], g.diffuse(Color=colour))
    g.feed(both.inputs[1], g.translucent(Color=colour))
    g.surface(both)
    gravel, g = stage.material("Gravel")
    spot = g.coords().outputs["Object"]
    stones = g.voronoi(Vector=spot, Scale=70).outputs["Distance"]
    g.surface(g.diffuse(Color=g.mix((0.27, 0.272, 0.30), (0.42, 0.422, 0.455), g.noise(Vector=spot, Scale=140).outputs["Factor"]), Normal=g.bump(Strength=0.8, Distance=0.01, Height=stones)))
    stage.plane("Court", 60, 80, (-30.05, 6, -0.55), gravel)
    hedge = matter.plaster("Garden wall", colour=(0.42, 0.39, 0.37))
    stage.box("Garden wall", (0.3, 60, 1.7), (-15, 6, 0.2), hedge, edge=0)
    shapes = []
    for k in range(6):
        points, faces = [], []
        for _ in range(300):
            spread = rng.normal(0, 1, 3) * (0.55, 0.55, 0.26)
            size, a, b = rng.uniform(0.04, 0.085), rng.uniform(0, 6.3), rng.normal(0, 0.6)
            one = np.array([math.cos(a), math.sin(a), math.sin(b)]) * size
            two = np.array([-math.sin(a), math.cos(a), math.cos(b) * 0.4]) * size * 0.6
            n = len(points)
            points += [spread - one, spread + two, spread + one, spread - two]
            faces.append((n, n + 1, n + 2, n + 3))
        shapes.append(stage.mesh(f"Clump.{k}", points, faces, leaf, smooth=False))
        shapes[-1].location = (0, 0, -40)
    for x, y, size in shrubs:
        for _ in range(int(150 * size)):
            a, b = rng.uniform(0, 6.3), math.asin(rng.uniform(0.0, 1.0))
            at = np.array([x, y, -0.55]) + np.array([math.cos(a) * math.cos(b), math.sin(a) * math.cos(b) * 1.25, math.sin(b) * 0.72]) * size * rng.uniform(0.86, 1.0)
            stage.copies("Shrub", shapes[rng.integers(2)], [stage.place(at, tuple(rng.uniform(0, 6.3, 3)), rng.uniform(0.20, 0.32))])
    trunk = cedar("Trunk", dark=0.6)
    for _ in range(trees):
        tx, ty = -rng.uniform(5.5, 19), rng.uniform(-16, 28)
        tall, lean = rng.uniform(3.4, 7.0), rng.normal(0, 0.5, 2)
        many = rng.integers(8, 18)
        if any(low < ty < high for low, high in clear):
            continue
        path = stage.smooth_path([(tx, ty, -0.7), (tx + lean[0] * 0.4, ty + lean[1] * 0.3, tall * 0.4), (tx + lean[0], ty + lean[1], tall)], 40)
        stage.tube("Trunk", path, np.linspace(0.10, 0.025, 40) * rng.uniform(0.6, 1.2), trunk, sides=12)
        for _ in range(many):
            at = path[min(39, int(rng.uniform(0.45, 1.05) * 39))] + rng.normal(0, 1, 3) * (1.0, 1.0, 0.42)
            stage.copies("Leaves", shapes[rng.integers(6)], [stage.place(at, tuple(rng.uniform(0, 6.3, 3)), rng.uniform(0.8, 1.6))])


def hall(open_screens=(), cleared=(), garden_side=True, ceiling=3.05):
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

    # The far side is a wall, with a low board panel at its foot.
    stage.box("Far side", (0.07, LONG, RAIL + 0.1), (WIDE, LONG / 2, RAIL / 2), wall, edge=0)
    for y, material in ((0.0, wall), (LONG, wall)):
        stage.box("End wall", (WIDE, 0.07, 4.2), (WIDE / 2, y, 2.1), material, edge=0)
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
    if garden_side:
        # A veranda, its outer posts and the eaves above it.
        deck_wood = cedar("Veranda", "Y", dark=1.5, rough=0.45)
        floorboards(-1.15, -0.09, -1, LONG + 1, deck_wood, wide=0.13, seed=8, z=-0.03)
        for i in range(-1, 8):
            stage.box("Outer post", (0.115, 0.115, 3.2), (-1.12, i * BAY * 1.0, 1.3), post, edge=0.005)
        stage.box("Outer plate", (0.13, LONG + 4, 0.16), (-1.12, LONG / 2, 2.62), rail, edge=0.005)
        eaves = stage.box("Eaves", (2.6, LONG + 5, 0.09), (-1.35, LONG / 2, 2.86), cedar("Eaves", "X", dark=0.7), edge=0, turn=(0, -0.28, 0))
        eaves.location.z = 2.93


def afternoon(ray, strength=11.0, sky=1.1, softness=0.7):
    stage.world(SKYLIGHT, sky)
    stage.sun("Sun", ray, strength, SUNLIGHT, softness=softness)


def person(at, tall, facing=0.0, coat=0.62, hair="short", bag=False, lean=0.0, nod=0.0):
    """Someone who is only ever seen as a shadow."""
    made, g = stage.material("Someone")
    g.surface(g.diffuse(Color=(0.05, 0.05, 0.05)))
    k = tall / 1.70
    turn = np.array([[math.cos(facing), -math.sin(facing), 0], [math.sin(facing), math.cos(facing), 0], [0, 0, 1]])

    def here(points):
        points = np.array(points, float)
        # Weight on one hip: the body sways above the knees, and the head a little more.
        points[:, 1] += lean * np.clip(points[:, 2] - 0.5, 0, 2) ** 1.5 + nod * np.clip(points[:, 2] - 1.45, 0, 1)
        return np.asarray(at, float) + (points * k) @ turn.T

    parts = []

    def limb(name, points, radius):
        thick = np.interp(np.linspace(0, 1, 60), np.linspace(0, 1, len(radius)), radius) * k
        parts.append(stage.tube(name, here(stage.smooth_path(points, 60)), thick, made, sides=24))

    def body(name, heights, across, deep, forward=0.0):
        around, fine = np.linspace(0, 2 * math.pi, 48, endpoint=False), np.linspace(0, 1, 60)
        z, a, d = (stage.smooth_path(np.c_[np.linspace(0, 1, len(v)), v], 60)[:, 1] for v in (heights, across, deep))
        grid = np.stack([forward + d[:, None] * np.cos(around), a[:, None] * np.sin(around), np.repeat(z[:, None], 48, 1)], -1)
        parts.append(stage.sheet(name, here(grid.reshape(-1, 3)).reshape(grid.shape), made, closed=True))

    for side in (-1, 1):
        limb("Leg", [(0.0, 0.085 * side, 0.02), (0.01, 0.090 * side, 0.45), (0.0, 0.085 * side, 0.92)], (0.045, 0.052, 0.058, 0.075, 0.085))
        limb("Foot", [(-0.07, 0.090 * side, 0.04), (0.03, 0.095 * side, 0.045), (0.15, 0.105 * side, 0.03)], (0.035, 0.045, 0.030))
        limb("Arm", [(0.0, 0.180 * side, 1.39), (-0.02, 0.235 * side, 1.12), (0.05, 0.225 * side, 0.84)], (0.058, 0.055, 0.050, 0.046))
    body("Coat", (coat, 0.82, 0.98, 1.12, 1.26, 1.36, 1.42, 1.455, 1.49, 1.53), (0.225, 0.205, 0.182, 0.180, 0.200, 0.208, 0.185, 0.135, 0.082, 0.062), (0.16, 0.145, 0.125, 0.12, 0.125, 0.115, 0.10, 0.085, 0.070, 0.062))
    body("Head", (1.475, 1.50, 1.54, 1.59, 1.64, 1.68, 1.70), (0.030, 0.056, 0.070, 0.080, 0.078, 0.056, 0.012), (0.040, 0.070, 0.088, 0.100, 0.098, 0.070, 0.015), 0.02)
    if hair == "long":
        body("Hair", (1.44, 1.47, 1.53, 1.60, 1.66, 1.705, 1.72), (0.092, 0.108, 0.106, 0.098, 0.088, 0.055, 0.012), (0.06, 0.075, 0.095, 0.105, 0.10, 0.065, 0.015), -0.01)
    else:
        body("Hair", (1.57, 1.61, 1.66, 1.70, 1.722), (0.078, 0.088, 0.086, 0.060, 0.014), (0.095, 0.108, 0.104, 0.070, 0.015), 0.0)
    if bag:
        limb("Strap", [(0.0, 0.15, 1.43), (0.05, 0.0, 1.15), (0.0, -0.21, 0.88)], (0.012, 0.012))
        parts.append(stage.box("Bag", (0.10 * k, 0.30 * k, 0.24 * k), tuple(here([(0.0, -0.27, 0.80)])[0]), made, edge=0.03, turn=(0, 0, facing)))
    for part in parts:
        part.visible_camera = part.visible_glossy = False
    return parts


def shoe(at, turn, left, upper, sole, long=0.268, slim=1.0, rise=1.0):
    """A plain slip-on, made as a shoemaker does: a last, hollowed out, on a sole."""
    t = np.linspace(0, 1, 90)
    curve = lambda points: stage.smooth_path(points, 400)
    read = lambda points: np.interp(t, *curve(points).T)
    half = read([(0, 0.014), (0.03, 0.026), (0.12, 0.033), (0.35, 0.030), (0.52, 0.036), (0.70, 0.047), (0.85, 0.043), (0.95, 0.029), (0.99, 0.013), (1, 0.004)]) * slim
    middle = read([(0, 0.0), (0.3, 0.001), (0.55, -0.001), (0.8, 0.005), (1, 0.012)]) * (1 if left else -1)
    top = read([(0, 0.052), (0.05, 0.062), (0.2, 0.058), (0.40, 0.066), (0.52, 0.070), (0.66, 0.055), (0.82, 0.041), (0.94, 0.032), (1, 0.012)]) * rise

    def form(inset, open_top):
        around = np.linspace(0, 2 * math.pi, 64, endpoint=False)
        c, d = np.cos(around), np.sin(around)
        rows = []
        for i, part in enumerate(t):
            w, h = max(half[i] - inset, 0.002), max(top[i] - inset, 0.004)
            y = np.sign(c) * np.abs(c) ** 0.72 * w
            z = np.where(d > 0, np.abs(d) ** (0.80 if part > 0.5 else 0.60) * h, -np.abs(d) ** 0.4 * 0.004) + inset * 0.6
            if open_top and part < 0.50:
                z = np.where(d > 0.25, 0.16, z)
                y = np.where(d > 0.25, y * 0.93, y)
            x = inset * 1.1 + part * (long - inset * 2.6)
            rows.append(np.stack([np.full(64, x), y + middle[i], z + 0.014], -1))
        grid = np.array(rows)
        points = np.concatenate([grid.reshape(-1, 3), [grid[0].mean(0)], [grid[-1].mean(0)]])
        n, m = grid.shape[:2]
        faces = [(i * m + j, i * m + (j + 1) % m, (i + 1) * m + (j + 1) % m, (i + 1) * m + j) for i in range(n - 1) for j in range(m)]
        faces += [(n * m, (j + 1) % m, j) for j in range(m)] + [(n * m + 1, (n - 1) * m + j, (n - 1) * m + (j + 1) % m) for j in range(m)]
        return points, faces

    body = stage.mesh("Shoe", *form(0.0, False), upper)
    hollow = stage.mesh("Hollow", *form(0.0030, True))
    hollow.hide_render = True
    cut = body.modifiers.new("Hollow", "BOOLEAN")
    cut.object, cut.operation = hollow, "DIFFERENCE"
    rim = np.concatenate([np.c_[t * (long + 0.006) - 0.003, middle + half + 0.0028], np.c_[t * (long + 0.006) - 0.003, middle - half - 0.0028][::-1]])
    n = len(rim)
    points = np.concatenate([np.c_[rim, np.zeros(n)], np.c_[rim, np.full(n, 0.0155)]])
    faces = [tuple(range(n)), tuple(range(2 * n - 1, n - 1, -1))] + [(i, n + i, n + (i + 1) % n, (i + 1) % n) for i in range(n)]
    under = stage.mesh("Sole", points, faces, sole)
    stage.bevel(under, 0.0025, 3, angle=50)
    for part in (body, hollow, under):
        part.matrix_world = stage.place(at, (0, 0, turn))


def leather(name, colour, rough=0.38):
    made, g = stage.material(name)
    spot = g.coords().outputs["Object"]
    pores = g.voronoi(Vector=spot, Scale=900).outputs["Distance"]
    wear = g.noise(Vector=spot, Scale=34, Detail=4, Roughness=0.6).outputs["Factor"]
    tone = g.mix(tuple(c * 0.7 for c in colour), tuple(c * 1.25 for c in colour), g.fit(wear, 0.3, 0.7))
    bump = g.bump(Strength=0.5, Distance=0.0010, Height=g.plus(g.times(pores, 0.12), g.times(wear, 1.0)))
    g.surface(g.principled(**{"Base Color": tone, "Roughness": g.fit(wear, 0.3, 0.7, rough + 0.08, rough - 0.05), "Normal": bump}))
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
        body = stage.box("Mat", (max(size[0], size[1]), min(size[0], size[1]), size[2]), at, mat, edge=0.003, turn=(0, 0, 0 if di else math.pi / 2))
        for side in (-1, 1):
            strip = stage.plane("Border", max(size[0], size[1]) - 0.004, 0.028, material=border)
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
    floorboards(deep, 7.0, -3.2, 3.2, cedar("Floor", "X", dark=1.35, rough=0.24, gloss=0.6), wide=0.22, along="X", seed=6)
    stage.box("Step", (0.17, 6.4, 0.20), (deep + 0.02, 0, -0.095), cedar("Step", "Y", dark=1.25, rough=0.22, gloss=0.6), edge=0.012)
    stage.box("Riser", (0.03, 6.4, 0.22), (deep + 0.03, 0, -0.24), rail, edge=0)
    stone, g = stage.material("Stone floor")
    spot = g.coords().outputs["Object"]
    cloud = g.noise(Vector=spot, Scale=5, Detail=7, Roughness=0.62).outputs["Factor"]
    grit = g.noise(Vector=spot, Scale=230, Detail=3).outputs["Factor"]
    tone = g.mix((0.115, 0.110, 0.118), (0.235, 0.222, 0.225), g.plus(g.fit(cloud, 0.3, 0.7, 0, 0.7), g.fit(grit, 0.3, 0.7, 0, 0.3)))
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
    curtain((0.09, -wide / 2 + 0.03, head - 0.045), wide - 0.06, 0.62, 3, linen("Curtain", (0.115, 0.120, 0.185)))
    canvas, rubber = linen("Canvas", (0.52, 0.485, 0.43), weave=2600, thin=0.0), leather("Rubber", (0.42, 0.39, 0.35), 0.55)
    hide, stacked = leather("Leather", (0.085, 0.040, 0.026), 0.34), leather("Stacked sole", (0.050, 0.030, 0.022), 0.5)
    for left, y in ((True, 0.200), (False, 0.312)):
        shoe((1.02, y, ground), math.pi + (0.05 if left else -0.03), left, hide, stacked, long=0.285, rise=1.08)
    for left, y in ((True, -0.150), (False, -0.052)):
        shoe((0.98, y, ground), math.pi + (0.16 if left else 0.09), left, canvas, rubber, long=0.245, slim=0.93)
    oiled = matter.washi("Oiled paper", through=(0.30, 0.10, 0.05), back=(0.20, 0.050, 0.032), body=1.6)
    ochre = matter.washi("Oiled paper, ochre", through=(0.36, 0.22, 0.08), back=(0.27, 0.17, 0.075), body=1.6)
    bamboo = cedar("Bamboo", "Z", dark=1.7)
    umbrella((0.27, -wide / 2 - 0.02, ground), (0.09, -0.15, 0.3), 0.86, oiled, bamboo)
    umbrella((0.36, -wide / 2 - 0.13, ground), (0.05, -0.22, 0.9), 0.80, ochre, bamboo)
    for x, y, r in ((-1.15, 0.22, 0.34), (-1.95, -0.10, 0.37), (-2.85, 0.24, 0.33), (-3.75, -0.06, 0.36), (-4.8, 0.2, 0.35)):
        rng = np.random.default_rng(int(abs(x) * 100))
        around = np.linspace(0, 2 * math.pi, 40, endpoint=False)
        edge = r * (1 + 0.10 * np.sin(around * 2 + rng.uniform(0, 6)) + 0.05 * np.sin(around * 3 + rng.uniform(0, 6)))
        rim = np.stack([x + edge * np.cos(around), y + edge * 1.15 * np.sin(around)], -1)
        slab = stage.mesh("Stepping stone", np.concatenate([np.c_[rim, np.full(40, -0.55)], np.c_[rim, np.full(40, -0.50)]]), [tuple(range(40, 80)), *[(i, (i + 1) % 40, 40 + (i + 1) % 40, 40 + i) for i in range(40)]], stone)
        stage.bevel(slab, 0.012, 3)


def kura_01():
    """The main hall with nothing in it."""
    hall(open_screens=(1, 2, 4, 5))
    garden(clear=((-9, -2), (0.5, 4.5)))
    afternoon((0.80, 0.30, -0.31), sky=2.0)
    stage.camera((5.55, 0.40, 1.16), (2.45, 8.2, 1.22), 25, stop=5.6, focus=(1.0, 6.0, 0.6))


def kura_02():
    """Half past four. The shadows reached the far wall before we did."""
    hall(open_screens=(2, 3, 4), cleared=(1,))
    garden(clear=((-16, 12),))
    afternoon((0.90, 0.22, -0.108), strength=8.0, sky=0.9, softness=0.53)
    person((-0.55, 2.34, 0), 1.74, facing=0.26, lean=-0.02)
    person((-0.50, 2.90, 0), 1.61, facing=0.12, coat=0.92, hair="long", lean=-0.09, nod=-0.35)
    stage.camera((1.55, 1.05, 1.46), (6.35, 4.85, 0.44), 33, stop=5.6, focus=(6.6, 4.6, 0.4), size=(16, 9))


def kura_03():
    """Where the shoes come off."""
    doorway()
    garden(clear=((-3.5, 2.5),), seed=12, shrubs=((-6.4, -1.5, 0.75), (-7.6, -0.4, 0.95), (-9.2, 1.7, 1.2), (-5.6, 1.75, 0.55), (-10.5, -2.6, 1.3)))
    afternoon((0.80, 0.27, -0.36), strength=11.0, sky=1.2)
    stage.camera((3.62, -0.34, 1.44), (0.35, 0.03, 0.40), 38, stop=2.4, focus=(0.90, 0.08, -0.2), size=(2, 3))


def kura_04():
    """The second room. Colder, with the better window."""
    second_room()
    garden(clear=((-2.0, 1.0), (4.5, 9.0)), trees=34, seed=9)
    afternoon((0.80, 0.24, -0.255), strength=10.0, sky=2.4)
    stage.camera((3.28, 0.34, 1.16), (1.32, 4.2, 0.70), 23, stop=5.6, focus=(1.9, 3.4, 0.1))
