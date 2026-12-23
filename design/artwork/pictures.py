"""The eighteen pictures: how large each one is, how long it is exposed and how it is printed."""

from dataclasses import dataclass, field


@dataclass(frozen=True)
class Grade:
    exposure: float = 0.0  # stops
    contrast: float = 1.32
    white: tuple = (1.0, 1.0, 1.0)
    saturation: float = 1.0
    glow: float = 0.07  # share of the light a lens spreads around
    halation: float = 0.02  # the red fringe film gives to very bright things
    veil: float = 0.0035
    shade: tuple = (0.265, 0.235, 0.40)
    shade_amount: float = 0.05
    light: tuple = (1.0, 0.93, 0.80)
    light_amount: float = 0.03
    vignette: float = 0.0
    grain: float = 0.009
    lift: float = 0.0


@dataclass(frozen=True)
class Picture:
    scene: str
    size: tuple
    samples: int = 1024
    grade: Grade = field(default_factory=Grade)


# The shapes come from the art directors, so that an album has a rhythm on the wall.
WIDE, PORTRAIT, SQUARE, TALL, CINEMA = (1600, 1067), (1280, 1600), (1600, 1600), (1067, 1600), (1600, 900)

LATE = (0.92, 0.97, 1.13)  # balanced for a low sun, so the light is cream and the shade lilac

PICTURES = {
    "media-moth-01": Picture("moth", WIDE),
    "media-moth-02": Picture("moth", PORTRAIT, grade=Grade(exposure=-0.35)),
    "media-moth-03": Picture("moth", SQUARE),
    "media-moth-04": Picture("moth", PORTRAIT),
    "media-moth-05": Picture("moth", WIDE),
    "media-moth-06": Picture("moth", SQUARE),
    "media-kura-01": Picture("kura", WIDE, grade=Grade(exposure=1.9, white=LATE)),
    "media-kura-02": Picture("kura", CINEMA, grade=Grade(exposure=1.7, white=LATE)),
    "media-kura-03": Picture("kura", TALL, grade=Grade(exposure=0.9, white=LATE)),
    "media-kura-04": Picture("kura", WIDE, grade=Grade(exposure=0.9, white=(0.90, 0.97, 1.16))),
}
