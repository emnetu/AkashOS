"""Cuts the three faces down to what the surface uses. Run once; the result is committed.

    python design/fonts/build.py <folder with the original .ttf files>

Sources and licences: docs/THIRD_PARTY.md
"""

import sys
from pathlib import Path

from fontTools import subset
from fontTools.ttLib import TTFont
from fontTools.varLib import instancer

SOURCE = Path(sys.argv[1])
OUT = Path(__file__).parents[2] / "crates/akash-surface/assets/fonts"

LATIN = [*range(0x20, 0x7F), *range(0xA0, 0x180), 0x18F, 0x192, 0x1FD, *range(0x218, 0x21C), 0x237, 0x259, *range(0x2C6, 0x2C8), *range(0x2D8, 0x2DE), 0x1E9E]
LATIN += [0x2009, 0x200A, 0x202F, *range(0x2010, 0x2016), *range(0x2018, 0x201F), *range(0x2020, 0x2023), 0x2026, 0x2030, 0x2032, 0x2033, 0x2039, 0x203A, 0x2044, 0x20A9, 0x20AC, 0x20BA, 0x20BD, 0x20B9, 0x2116, 0x2122, 0x2190, 0x2191, 0x2192, 0x2193, 0x2197, 0x2212, 0x2215, 0x2248, 0x2260, 0x2264, 0x2265, 0x00D7, 0x00F7]

FACES = [
    # name, source, axes kept (or pinned), OpenType features beyond the defaults
    ("ysabeau", "Ysabeau.ttf", {"wght": (300, 700)}, ["lnum", "onum", "tnum", "pnum", "case", "frac", "sups", "ordn"]),
    ("commissioner", "Commissioner.ttf", {"wght": (350, 700), "slnt": 0, "FLAR": 0, "VOLM": 0}, ["tnum", "pnum", "case", "frac", "sups", "ordn"]),
    ("literata", "Literata.ttf", {"wght": (400, 650), "opsz": (12, 36)}, ["lnum", "onum", "tnum", "pnum", "case", "frac"]),
    ("literata-italic", "Literata-Italic.ttf", {"wght": 400, "opsz": 16}, ["lnum", "onum", "case"]),
]

OUT.mkdir(parents=True, exist_ok=True)
for name, source, axes, features in FACES:
    font = TTFont(SOURCE / source)
    options = subset.Options()
    options.flavor = "woff2"
    options.layout_features = subset.Options().layout_features + features
    options.name_IDs = [0, 1, 2, 3, 4, 5, 6, 13, 14]
    options.notdef_outline = True
    cutter = subset.Subsetter(options)
    cutter.populate(unicodes=LATIN)
    cutter.subset(font)
    font = instancer.instantiateVariableFont(font, axes)
    font.flavor = "woff2"
    path = OUT / f"{name}.woff2"
    font.save(path)
    print(f"{path.name:24} {path.stat().st_size / 1024:6.1f} KB")
