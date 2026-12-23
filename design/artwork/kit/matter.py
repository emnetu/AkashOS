"""What things are made of: paper, brass, opal glass, plaster, timber, cloth.

Runs inside Blender. Every colour is linear Rec. 709.
"""

import math

from .stage import CACHE, glow, material

TEXTURES = CACHE / "textures"
MAP_SIZE = {"wide": 0.240, "close": 0.048}


def washi(
    name="Washi",
    fibres="wide",
    through=(0.52, 0.475, 0.39),
    back=(0.565, 0.545, 0.505),
    body=1.0,
    cloudiness=1.0,
    crease=0.0,
    bands=0,
    band_body=0.55,
    relief=1.0,
    offset=(0.0, 0.0),
    torn=False,
    weather=0.0,
):
    """Mulberry paper as one thin sheet: some light bounces off, some comes through warmer.

    `body` is how thick it is. UVs are the flat sheet in metres. Two kinds of point value
    add to it: `fold`, the distance to the nearest crease, where fibres are packed, and
    `band0`, `band1`..., the distance inside the torn edge of a second sheet behind.
    A `torn` sheet reads its own edge from `rim`, the distance to it, and thins out there.
    `weather` is how unevenly the pulp settled, in clouds a hand wide.
    """
    made, g = material(name)
    uv = g.coords().outputs["UV"]
    size = MAP_SIZE[fibres]
    spot = g.mapping(Vector=uv, Location=(*offset, 0), Scale=(1 / size, 1 / size, 1))
    here = g.picture(TEXTURES / f"washi-{fibres}.png", spot, interpolation="Cubic")
    swirl = g.noise(Vector=uv, Scale=38, Detail=3, Roughness=0.55).outputs["Factor"]
    density = g.plus(g.fit(here, 0, 1, 1 - 0.95 * cloudiness, 1 + 0.95 * cloudiness), g.fit(swirl, 0.25, 0.75, -0.14, 0.14))
    if crease:
        near, far = (0.00025, 0.0013) if fibres == "wide" else (0.00010, 0.00042)
        line = g.fit(g.value("fold"), near, far, 1, 0, smooth=True)
        density = g.plus(density, g.times(line, crease))
    height = here
    for i in range(bands):
        # A torn edge follows the fibres it was pulled along.
        pulled = g.noise(Vector=uv, Scale=210, Detail=4, Roughness=0.7).outputs["Factor"]
        reach = g.plus(g.value(f"band{i}"), g.plus(g.fit(here, 0.2, 0.9, -0.0016, 0.0022), g.fit(pulled, 0.3, 0.7, -0.0011, 0.0011)))
        second = g.picture(TEXTURES / f"washi-{fibres}.png", g.mapping(Vector=uv, Location=(0.37 + i, 0.61, 0), Rotation=(0, 0, 1.1), Scale=(1 / size, 1 / size, 1)), interpolation="Cubic")
        inside = g.fit(reach, -0.0009, 0.0012, 0, 1, smooth=True)
        density = g.plus(density, g.times(inside, g.fit(second, 0, 1, band_body * 0.4, band_body * 1.6)))
        height = g.plus(height, g.times(inside, 0.9))
    if weather:
        drift = g.mapping(Vector=uv, Location=(*offset, 0), Rotation=(0, 0, 0.12), Scale=(9, 21, 1))
        cloud = g.noise(Vector=drift, Scale=1.0, Detail=7, Roughness=0.56, Distortion=0.9).outputs["Factor"]
        density = g.plus(density, g.times(g.fit(cloud, 0.30, 0.72, -0.62, 1.15, smooth=True), weather))
    edge = None
    if torn:
        tuft = g.noise(Vector=uv, Scale=520, Detail=3, Roughness=0.65).outputs["Factor"]
        pull = g.noise(Vector=uv, Scale=75, Detail=3, Roughness=0.6).outputs["Factor"]
        fray = g.plus(g.value("rim"), g.plus(g.plus(g.fit(here, 0.1, 0.9, -0.0016, 0.0016), g.fit(tuft, 0.3, 0.7, -0.0005, 0.0005)), g.fit(pull, 0.3, 0.7, -0.0008, 0.0008)))
        edge = g.fit(fray, 0.0, 0.0007, 0, 1, smooth=True)
        density = g.times(density, g.fit(fray, 0.0, 0.0100, 0.14, 1.0, smooth=True))
    density = g.times(g.math("MAXIMUM", density, 0.05), body)
    passed = g.add("ShaderNodeGamma", Color=through, Gamma=density).outputs[0]
    # Now and then a crumb of bark stays in the pulp.
    crumb = g.voronoi(Vector=uv, Scale=26, Randomness=1.0).outputs
    rare = g.fit(g.split(Vector=crumb["Color"]).outputs["X"], 0.90, 0.905)
    ragged = g.plus(g.times(crumb["Distance"], 1 / 26), g.fit(g.noise(Vector=uv, Scale=900, Detail=2).outputs["Factor"], 0.3, 0.7, -0.00028, 0.00028))
    bark = g.times(rare, g.fit(ragged, 0.00018, 0.00042, 0.75, 0, smooth=True))
    passed = g.mix(passed, (0.10, 0.055, 0.03), bark)
    bounced = g.mix(tuple(c * 0.84 for c in back), tuple(min(c * 1.24, 0.86) for c in back), g.fit(density, 0.4 * body, 2.0 * body))
    bounced = g.mix(bounced, (0.22, 0.15, 0.10), bark)
    bump = g.bump(Strength=min(1.0, 0.75 * relief), Distance=0.00018 * (1 if fibres == "wide" else 0.3), Height=height)
    sheet = g.both()
    g.feed(sheet.inputs[0], g.diffuse(Color=bounced, Roughness=0.6, Normal=bump))
    g.feed(sheet.inputs[1], g.translucent(Color=passed, Normal=bump))
    finish = g.blend(Factor=g.times(g.fresnel(IOR=1.38, Normal=bump).outputs[0], 0.42))
    g.feed(finish.inputs[1], sheet)
    g.feed(finish.inputs[2], g.gloss(Color=(1, 1, 1), Roughness=0.5, Normal=bump))
    if torn:
        whole, finish = finish, g.blend(Factor=edge)
        g.feed(finish.inputs[1], g.clear())
        g.feed(finish.inputs[2], whole)
    g.surface(finish)
    return made


def brass(name="Brass", rough=0.22, brushed=0.55, along="V", age=0.35, scale=1.0, colour=(0.90, 0.60, 0.235)):
    """Unlacquered brass: pale, finely brushed, with the start of a patina and a few handling marks."""
    made, g = material(name)
    where = g.coords()
    spot = where.outputs["Object"]
    stretch = {"V": (900, 900, 6), "turned": (14, 14, 1400), "X": (6, 900, 900), "Y": (900, 6, 900)}[along]
    lines = g.noise(Vector=g.mapping(Vector=spot, Scale=tuple(s * scale for s in stretch)), Scale=1, Detail=4, Roughness=0.62).outputs["Factor"]
    patina = g.noise(Vector=spot, Scale=26 * scale, Detail=2, Roughness=0.45, Distortion=0.3).outputs["Factor"]
    marks = g.noise(Vector=spot, Scale=240 * scale, Detail=3, Roughness=0.5, Distortion=1.2).outputs["Factor"]
    dull = g.fit(patina, 0.42, 0.72, 0, age, smooth=True)
    tone = g.mix(colour, (0.50, 0.315, 0.13), dull)
    roughness = g.plus(g.plus(rough, g.times(dull, 0.14)), g.plus(g.fit(lines, 0.3, 0.7, -0.03, 0.03), g.fit(marks, 0.35, 0.65, -0.008, 0.008)))
    bump = g.bump(Strength=0.10 * brushed / 0.55, Distance=0.00002 / scale, Height=lines)
    g.surface(
        g.metal(
            **{"Base Color": tone, "Edge Tint": (0.97, 0.82, 0.52), "Roughness": roughness, "Normal": bump, "Anisotropy": brushed * 0.7}
        )
    )
    return made


def opal(name="Opal", colour=(1.0, 0.62, 0.30), strength=30.0):
    """A lit opal tube: brighter face on, softer at its rim, with a glassy skin."""
    made, g = material(name)
    facing = g.facing(Blend=0.35).outputs["Facing"]
    light = g.emission(Color=colour, Strength=g.fit(facing, 0, 1, strength, strength * 0.55))
    if strength <= 0:
        light = g.principled(**{"Base Color": (0.86, 0.85, 0.82), "Roughness": 0.22, "Subsurface Weight": 0.6, "Subsurface Radius": (0.004, 0.004, 0.004), "Subsurface Scale": 1.0})
        g.surface(light)
        return made
    skin = g.blend(Factor=g.times(g.fresnel(IOR=1.45).outputs[0], 1.0))
    g.feed(skin.inputs[1], light)
    g.feed(skin.inputs[2], g.gloss(Color=(1, 1, 1), Roughness=0.12))
    g.surface(skin)
    return made


def plaster(name="Plaster", colour=(0.58, 0.565, 0.59), relief=1.0, scale=1.0, clouds=0.10):
    """A limewashed wall: slow swells, crossing brush sweeps, clouds in the wash, a fine tooth."""
    made, g = material(name)
    spot = g.coords().outputs["Object"]
    swell = g.noise(Vector=spot, Scale=2.2 * scale, Detail=3, Roughness=0.5).outputs["Factor"]
    sweeps = []
    for turn, seed in ((0.5, 0.0), (-0.7, 5.0)):
        where = g.mapping(Vector=spot, Location=(seed, seed, seed), Rotation=(turn, turn, turn), Scale=(5 * scale, 13 * scale, 9 * scale))
        sweeps.append(g.noise(Vector=where, Scale=1, Detail=5, Roughness=0.52, Distortion=1.1).outputs["Factor"])
    sweep = g.times(g.plus(*sweeps), 0.5)
    tooth = g.noise(Vector=spot, Scale=420 * scale, Detail=3, Roughness=0.6).outputs["Factor"]
    wash = g.noise(Vector=spot, Scale=3.4 * scale, Detail=6, Roughness=0.62, Distortion=0.6).outputs["Factor"]
    height = g.plus(g.plus(g.times(swell, 0.0050), g.times(sweep, 0.0026)), g.times(tooth, 0.00020))
    bump = g.bump(Strength=min(1, 0.7 * relief), Distance=1.0, Height=height)
    tone = g.mix(tuple(c * (1 - clouds) for c in colour), tuple(c * (1 + clouds) for c in colour), g.fit(g.plus(g.times(wash, 0.7), g.times(sweep, 0.3)), 0.32, 0.68))
    g.surface(g.diffuse(Color=tone, Roughness=0.8, Normal=bump))
    return made


def timber(
    name="Timber",
    light=(0.30, 0.185, 0.105),
    dark=(0.115, 0.062, 0.033),
    along="X",
    rings=170.0,
    rough=0.42,
    gloss=0.35,
    contrast=1.0,
    relief=1.0,
    per_board=True,
    scale=1.0,
):
    """Solid wood. Growth rings are cut by the board, so each face shows the grain it should."""
    made, g = material(name)
    spot = g.coords().outputs["Object"]
    turn = {"X": (0, 0, 0), "Y": (0, 0, math.pi / 2), "Z": (0, math.pi / 2, 0)}[along]
    spot = g.mapping(Vector=spot, Rotation=turn, Scale=(scale,) * 3).outputs["Vector"]
    if per_board:
        # Every board comes from its own place in a trunk, never far from the heart.
        luck = g.split(Vector=g.white(noise_dimensions="1D", W=g.object().outputs["Random"]).outputs["Color"])
        spot = g.vector("ADD", spot, g.join(X=g.times(luck.outputs["X"], 40.0), Y=g.fit(luck.outputs["Y"], 0, 1, -0.10, 0.10), Z=g.fit(luck.outputs["Z"], 0, 1, -0.06, 0.08)))
    # A trunk is long and nearly straight, so noise is stretched far along it.
    bend = g.noise(Vector=g.mapping(Vector=spot, Scale=(0.55, 2.4, 2.4)), Scale=1.0, Detail=2, Roughness=0.42).outputs["Color"]
    waver = g.vector("SCALE", g.vector("SUBTRACT", bend, (0.5, 0.5, 0.5)))
    g.feed(waver.node.inputs["Scale"], 0.050)
    parts = g.split(Vector=g.vector("ADD", spot, waver))
    y, z = g.plus(parts.outputs["Y"], 0.03), g.plus(parts.outputs["Z"], 0.11)
    radius = g.math("SQRT", g.plus(g.times(y, y), g.times(z, z)))
    drift = g.noise(Vector=g.join(X=radius, Y=0.0, Z=0.0), Scale=9, Detail=2).outputs["Factor"]
    phase = g.math("FRACT", g.plus(g.times(radius, rings), g.times(drift, 3.0)))
    ring = g.math("MULTIPLY", g.fit(phase, 0.05, 0.82, 0, 1, smooth=True), g.fit(phase, 0.86, 1.0, 1, 0, smooth=True))
    pores = g.noise(Vector=g.mapping(Vector=spot, Scale=(14, 900, 900)), Scale=1, Detail=3, Roughness=0.6).outputs["Factor"]
    streak = g.noise(Vector=g.mapping(Vector=spot, Scale=(1.6, 60, 60)), Scale=1, Detail=4, Roughness=0.6).outputs["Factor"]
    amount = g.plus(g.times(ring, 0.50 * contrast), g.plus(g.fit(streak, 0.3, 0.72, 0, 0.36), g.fit(pores, 0.42, 0.75, 0, 0.34)))
    tone = g.mix(light, dark, amount)
    if per_board:
        varied = g.hsv(Color=tone, Saturation=g.fit(g.object().outputs["Random"], 0, 1, 0.86, 1.06), Value=g.fit(g.white(noise_dimensions="1D", W=g.plus(g.object().outputs["Random"], 7.3)).outputs["Value"], 0, 1, 0.78, 1.18))
        tone = varied.outputs["Color"]
    height = g.plus(g.times(pores, -0.00020), g.times(ring, 0.00005))
    bump = g.bump(Strength=min(1, 0.6 * relief), Distance=1.0, Height=height)
    roughness = g.plus(rough, g.plus(g.fit(streak, 0.3, 0.7, -0.05, 0.07), g.fit(pores, 0.4, 0.7, 0, 0.10)))
    g.surface(g.principled(**{"Base Color": tone, "Roughness": roughness, "Specular IOR Level": gloss, "Normal": bump}))
    return made


def cloth(name="Cloth", colour=(0.42, 0.38, 0.44), scale=1.0):
    """The braided skin of a lamp cord. Needs a tube's UVs."""
    made, g = material(name)
    uv = g.split(Vector=g.coords().outputs["UV"])
    round_, run = g.times(uv.outputs["X"], 8.0), g.times(uv.outputs["Y"], 330.0 * scale)
    one = g.math("SINE", g.times(g.plus(round_, run), math.pi))
    two = g.math("SINE", g.times(g.math("SUBTRACT", round_, run), math.pi))
    weave = g.math("MAXIMUM", g.math("ABSOLUTE", one), g.math("ABSOLUTE", two))
    bump = g.bump(Strength=0.6, Distance=0.0006, Height=weave)
    tone = g.mix(tuple(c * 0.55 for c in colour), colour, g.fit(weave, 0.55, 0.95))
    g.surface(g.principled(**{"Base Color": tone, "Roughness": 0.85, "Sheen Weight": 0.25, "Normal": bump}))
    return made


def loose_fibre(name="Loose fibre", colour=(0.62, 0.59, 0.53)):
    made, g = material(name)
    both = g.both()
    g.feed(both.inputs[0], g.diffuse(Color=tuple(c * 0.6 for c in colour)))
    g.feed(both.inputs[1], g.translucent(Color=tuple(c * 0.6 for c in colour)))
    g.surface(both)
    return made


def dark_glass(name="Lens"):
    made, g = material(name)
    g.surface(g.principled(**{"Base Color": (0.012, 0.010, 0.016), "Roughness": 0.05, "IOR": 1.52, "Coat Weight": 1.0, "Coat Roughness": 0.02}))
    return made


__all__ = ["brass", "cloth", "dark_glass", "glow", "loose_fibre", "opal", "plaster", "timber", "washi"]
