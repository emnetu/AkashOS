"""Mixes the palettes and writes `style/palette.css`.

    python design/palette/build.py

Every theme is a pair: a shade the wall sits in, and the light that falls across it.
Colours are written in OKLCH as (lightness, chroma, hue) and come out as sRGB hex.
The script refuses to write a palette whose text would be hard to read.
"""

import math
import sys
from pathlib import Path

OUT = Path(__file__).parents[2] / "crates/akash-surface/style/palette.css"

# ground   the wall                    far     the wall away from the light
# light    where the light lands       paper   a pinned sheet
# dust     what a sketch is made of    ink..   text: main, secondary, quiet
# own      the same two for things you wrote yourself: notes and tasks are on your own paper
# hue      charts and selection        pair    the second series
# call     "this needs you", nothing else       call-ink  text on it, `call-text` as text
THEMES = {
    "akasha": {
        "light": dict(
            ground=(0.806, 0.019, 304), far=(0.748, 0.030, 294), light=(0.925, 0.050, 80),
            paper=(0.968, 0.011, 84), dust=(0.957, 0.011, 330),
            ink=(0.255, 0.040, 312), ink2=(0.325, 0.036, 310), ink3=(0.378, 0.034, 308),
            hue=(0.445, 0.105, 350), pair=(0.655, 0.105, 74),
            call=(0.655, 0.190, 37), call_ink=(0.200, 0.045, 30), call_text=(0.395, 0.135, 33),
            shade=(0.330, 0.050, 300), swarm_ink=(0.300, 0.058, 305), swarm_glint=(0.700, 0.125, 66),
            own=(0.945, 0.044, 93), own_paper=(0.946, 0.040, 92),
        ),
        "dark": dict(
            ground=(0.232, 0.038, 288), far=(0.172, 0.034, 284), light=(0.452, 0.074, 62),
            paper=(0.318, 0.026, 312), dust=(0.800, 0.045, 298),
            ink=(0.935, 0.018, 82), ink2=(0.858, 0.022, 70), ink3=(0.824, 0.024, 330),
            hue=(0.765, 0.095, 350), pair=(0.815, 0.105, 78),
            call=(0.735, 0.160, 45), call_ink=(0.190, 0.040, 40), call_text=(0.832, 0.104, 53),
            shade=(0.090, 0.025, 285), swarm_ink=(0.880, 0.032, 84), swarm_glint=(0.800, 0.135, 66),
            own=(0.782, 0.062, 80), own_paper=(0.322, 0.034, 70),
        ),
    },
    "tidal": {
        "light": dict(
            ground=(0.806, 0.028, 206), far=(0.742, 0.040, 220), light=(0.930, 0.040, 76),
            paper=(0.972, 0.010, 100), dust=(0.957, 0.014, 200),
            ink=(0.255, 0.048, 232), ink2=(0.325, 0.046, 226), ink3=(0.374, 0.045, 222),
            hue=(0.450, 0.080, 232), pair=(0.640, 0.115, 52),
            call=(0.655, 0.180, 27), call_ink=(0.200, 0.050, 20), call_text=(0.392, 0.130, 25),
            shade=(0.310, 0.055, 225), swarm_ink=(0.295, 0.058, 232), swarm_glint=(0.680, 0.120, 52),
            own=(0.942, 0.038, 72), own_paper=(0.944, 0.034, 74),
        ),
        "dark": dict(
            ground=(0.232, 0.036, 218), far=(0.172, 0.032, 224), light=(0.440, 0.062, 66),
            paper=(0.318, 0.030, 212), dust=(0.800, 0.042, 212),
            ink=(0.940, 0.018, 130), ink2=(0.850, 0.026, 185), ink3=(0.816, 0.030, 200),
            hue=(0.780, 0.080, 210), pair=(0.810, 0.105, 58),
            call=(0.730, 0.150, 32), call_ink=(0.190, 0.040, 25), call_text=(0.830, 0.092, 38),
            shade=(0.090, 0.025, 225), swarm_ink=(0.890, 0.036, 180), swarm_glint=(0.800, 0.120, 56),
            own=(0.800, 0.058, 64), own_paper=(0.322, 0.030, 58),
        ),
    },
    "persimmon": {
        "light": dict(
            ground=(0.800, 0.043, 38), far=(0.738, 0.060, 24), light=(0.908, 0.068, 72),
            paper=(0.972, 0.014, 70), dust=(0.952, 0.018, 46),
            ink=(0.265, 0.060, 18), ink2=(0.325, 0.066, 22), ink3=(0.374, 0.066, 26),
            hue=(0.450, 0.125, 26), pair=(0.655, 0.110, 78),
            call=(0.450, 0.150, 264), call_ink=(0.975, 0.012, 80), call_text=(0.385, 0.150, 264),
            shade=(0.330, 0.080, 20), swarm_ink=(0.330, 0.085, 18), swarm_glint=(0.480, 0.140, 262),
            own=(0.948, 0.046, 96), own_paper=(0.948, 0.044, 96),
        ),
        "dark": dict(
            ground=(0.232, 0.050, 18), far=(0.172, 0.042, 12), light=(0.452, 0.110, 46),
            paper=(0.318, 0.046, 24), dust=(0.800, 0.045, 24),
            ink=(0.940, 0.022, 70), ink2=(0.853, 0.036, 55), ink3=(0.821, 0.040, 42),
            hue=(0.765, 0.105, 40), pair=(0.825, 0.095, 84),
            call=(0.785, 0.095, 236), call_ink=(0.190, 0.040, 250), call_text=(0.818, 0.080, 236),
            shade=(0.090, 0.030, 15), swarm_ink=(0.890, 0.045, 66), swarm_glint=(0.785, 0.095, 236),
            own=(0.805, 0.064, 82), own_paper=(0.322, 0.038, 74),
        ),
    },
    "lichen": {
        "light": dict(
            ground=(0.802, 0.033, 130), far=(0.740, 0.043, 150), light=(0.928, 0.060, 102),
            paper=(0.972, 0.012, 104), dust=(0.955, 0.016, 122),
            ink=(0.255, 0.040, 152), ink2=(0.325, 0.044, 150), ink3=(0.374, 0.045, 148),
            hue=(0.445, 0.082, 152), pair=(0.615, 0.100, 62),
            call=(0.650, 0.195, 34), call_ink=(0.200, 0.050, 30), call_text=(0.392, 0.135, 32),
            shade=(0.310, 0.050, 150), swarm_ink=(0.300, 0.054, 152), swarm_glint=(0.655, 0.150, 44),
            own=(0.944, 0.046, 88), own_paper=(0.946, 0.042, 90),
        ),
        "dark": dict(
            ground=(0.230, 0.032, 158), far=(0.170, 0.028, 162), light=(0.440, 0.074, 84),
            paper=(0.316, 0.030, 148), dust=(0.800, 0.042, 150),
            ink=(0.940, 0.024, 108), ink2=(0.855, 0.034, 120), ink3=(0.821, 0.036, 132),
            hue=(0.785, 0.090, 140), pair=(0.800, 0.098, 74),
            call=(0.735, 0.155, 42), call_ink=(0.190, 0.040, 38), call_text=(0.833, 0.098, 50),
            shade=(0.085, 0.022, 160), swarm_ink=(0.890, 0.050, 112), swarm_glint=(0.795, 0.135, 60),
            own=(0.800, 0.058, 84), own_paper=(0.320, 0.034, 84),
        ),
    },
    "selenium": {
        "light": dict(
            ground=(0.812, 0.005, 62), far=(0.748, 0.007, 40), light=(0.950, 0.010, 88),
            paper=(0.980, 0.004, 90), dust=(0.965, 0.004, 80),
            ink=(0.215, 0.008, 40), ink2=(0.310, 0.008, 45), ink3=(0.372, 0.008, 50),
            hue=(0.360, 0.012, 45), pair=(0.610, 0.014, 60),
            call=(0.640, 0.215, 31), call_ink=(0.170, 0.030, 30), call_text=(0.400, 0.160, 30),
            shade=(0.290, 0.012, 40), swarm_ink=(0.240, 0.008, 40), swarm_glint=(0.620, 0.205, 31),
            own=(0.922, 0.014, 78), own_paper=(0.926, 0.012, 80),
        ),
        "dark": dict(
            ground=(0.212, 0.005, 50), far=(0.158, 0.004, 50), light=(0.410, 0.016, 72),
            paper=(0.300, 0.005, 55), dust=(0.800, 0.006, 60),
            ink=(0.945, 0.006, 85), ink2=(0.840, 0.007, 75), ink3=(0.802, 0.008, 70),
            hue=(0.860, 0.010, 80), pair=(0.665, 0.012, 65),
            call=(0.720, 0.185, 36), call_ink=(0.170, 0.030, 32), call_text=(0.812, 0.115, 43),
            shade=(0.070, 0.003, 50), swarm_ink=(0.910, 0.008, 85), swarm_glint=(0.720, 0.185, 36),
            own=(0.770, 0.016, 72), own_paper=(0.330, 0.012, 66),
        ),
    },
}


def linear(colour):
    lightness, chroma, hue = colour
    a, b = chroma * math.cos(math.radians(hue)), chroma * math.sin(math.radians(hue))
    l = (lightness + 0.3963377774 * a + 0.2158037573 * b) ** 3
    m = (lightness - 0.1055613458 * a - 0.0638541728 * b) ** 3
    s = (lightness - 0.0894841775 * a - 1.2914855480 * b) ** 3
    return (
        4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s,
        -1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s,
        -0.0041960863 * l - 0.7034186147 * m + 1.7076147010 * s,
    )


def rgb(colour):
    while any(c < -0.0005 or c > 1.0005 for c in linear(colour)):
        colour = (colour[0], colour[1] - 0.002, colour[2])
    encode = lambda c: 12.92 * c if c <= 0.0031308 else 1.055 * c ** (1 / 2.4) - 0.055
    return tuple(round(255 * encode(min(max(c, 0), 1))) for c in linear(colour))


def luminance(value):
    decode = lambda c: c / 12.92 if c <= 0.04045 else ((c + 0.055) / 1.055) ** 2.4
    r, g, b = (decode(c / 255) for c in value)
    return 0.2126 * r + 0.7152 * g + 0.0722 * b


def contrast(one, other):
    high, low = sorted((luminance(one), luminance(other)), reverse=True)
    return (high + 0.05) / (low + 0.05)


def mix(one, other, share):
    return tuple(a * share + b * (1 - share) for a, b in zip(one, other))


def problems(theme, mode, c):
    # Text sits on the wall (in light, out of it), on a sketch and on a sheet.
    behind = {
        "wall": c["ground"],
        "wall in light": mix(c["light"], c["ground"], 0.72),
        "wall in shade": mix(c["far"], c["ground"], 0.6),
        "sheet": c["paper"],
        "own sheet": c["own_paper"],
    }
    # By day a sketch is mostly paper. After dark it is a haze, and at its brightest
    # when it hangs near the lamp.
    if mode == "light":
        behind["sketch"] = mix(c["dust"], c["ground"], 0.6)
        behind["own sketch"] = mix(c["own"], c["ground"], 0.6)
    else:
        behind["sketch"] = mix(c["dust"], c["ground"], 0.2)
        behind["sketch by the lamp"] = mix(c["dust"], mix(c["light"], c["ground"], 0.5), 0.2)
        behind["own sketch"] = mix(c["own"], c["ground"], 0.2)
        behind["own sketch by the lamp"] = mix(c["own"], mix(c["light"], c["ground"], 0.5), 0.2)
    needs = {"ink": 7, "ink2": 5.5, "ink3": 4.5, "call_text": 4.5, "hue": 3}
    for name, least in needs.items():
        for where, back in behind.items():
            got = contrast(c[name], back)
            if got < (min(least, 5) if "lamp" in where else least):
                yield f"{theme} {mode}: {name} on {where} is {got:.2f}, needs {least}"
    if contrast(c["call_ink"], c["call"]) < 4.5:
        yield f"{theme} {mode}: call_ink on call is {contrast(c['call_ink'], c['call']):.2f}"


blocks, failed = [], []
for theme, modes in THEMES.items():
    for mode, colours in modes.items():
        values = {name: rgb(colour) for name, colour in colours.items()}
        failed += problems(theme, mode, values)
        lines = [f"  --{name.replace('ink2', 'ink-2').replace('ink3', 'ink-3').replace('_', '-')}: #{r:02x}{g:02x}{b:02x};" for name, (r, g, b) in values.items()]
        blocks.append(f'[data-theme="{theme}"][data-mode="{mode}"] {{\n  color-scheme: {mode};\n' + "\n".join(lines) + "\n}\n")

if failed:
    sys.exit("\n".join(failed))
OUT.write_text("/* Written by design/palette/build.py. Change the colours there. */\n\n" + "\n".join(blocks), encoding="utf-8", newline="\n")
print(f"{len(blocks)} palettes, all readable")
