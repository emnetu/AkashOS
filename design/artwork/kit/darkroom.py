"""The darkroom: turns a rendered, scene-linear frame into a finished picture.

A lens that glows a little around bright things, a film curve that never clips,
cool shade and warm light, a fine grain, then WebP with nothing else inside.
"""

import io
from pathlib import Path

import numpy as np
from PIL import Image
from scipy import ndimage


WEIGHTS = np.array([0.2126, 0.7152, 0.0722])


def blur(field, sigma):
    """Wide blurs run on a smaller copy. Nobody can tell."""
    step = max(1, int(sigma / 4))
    height, width = field.shape[:2]
    if step == 1:
        return ndimage.gaussian_filter(field, (sigma, sigma, 0), mode="nearest")
    padded = np.pad(field, ((0, -height % step), (0, -width % step), (0, 0)), mode="edge")
    small = padded.reshape(padded.shape[0] // step, step, padded.shape[1] // step, step, 3).mean((1, 3))
    small = ndimage.gaussian_filter(small, (sigma / step, sigma / step, 0), mode="nearest")
    big = ndimage.zoom(small, (step, step, 1), order=1, mode="nearest", grid_mode=True)
    return big[:height, :width]


def crosstalk(amount):
    return np.eye(3) * (1 - 3 * amount) + amount


def develop(linear, grade, seed=1):
    pixels = np.maximum(np.nan_to_num(linear.astype(np.float32)), 0) * 2.0**grade.exposure * np.array(grade.white, np.float32)
    height, width = pixels.shape[:2]
    long = max(height, width)

    spread = blur(pixels, long * 0.004) * 0.5 + blur(pixels, long * 0.018) * 0.3 + blur(pixels, long * 0.07) * 0.2
    pixels = pixels * (1 - grade.glow) + spread * grade.glow
    bright = np.clip(pixels @ WEIGHTS - 1.2, 0, 8)[..., None]
    pixels = pixels + blur(np.repeat(bright, 3, -1), long * 0.006) * np.array([1.0, 0.34, 0.10]) * grade.halation
    pixels = pixels + grade.veil * np.array(grade.shade) / np.dot(grade.shade, WEIGHTS)

    if grade.vignette:
        y, x = np.mgrid[0:height, 0:width]
        r2 = ((x - width / 2) ** 2 + (y - height / 2) ** 2) / (width**2 + height**2) * 4
        pixels = pixels * (1 - grade.vignette * r2**1.3)[..., None]

    # Film: a little of each colour leaks into the others, so bright colours fade to white.
    pixels = pixels @ crosstalk(0.055).T
    n = grade.contrast
    shoulder = 0.18**n * (1 - 0.18) / 0.18
    print_ = pixels**n / (pixels**n + shoulder)
    print_ = np.clip(print_ @ np.linalg.inv(crosstalk(0.036)).T, 0, 1)

    tone = (print_ @ WEIGHTS)[..., None]
    print_ = tone + (print_ - tone) * grade.saturation
    shade = np.array(grade.shade) / np.dot(grade.shade, WEIGHTS)
    light = np.array(grade.light) / np.dot(grade.light, WEIGHTS)
    dark = (1 - np.clip(tone, 0, 1)) ** 3
    print_ = print_ * (1 + (shade - 1) * grade.shade_amount * dark * 4) * (1 + (light - 1) * grade.light_amount * (1 - dark) * 4)
    print_ = np.clip(print_ + grade.lift * shade * dark, 0, 1)

    shown = np.where(print_ <= 0.0031308, 12.92 * print_, 1.055 * np.maximum(print_, 1e-9) ** (1 / 2.4) - 0.055)
    if grade.grain:
        rng = np.random.default_rng(seed)
        size = long / 1600
        grain = ndimage.gaussian_filter(rng.standard_normal((height, width)), 0.62 * size)
        colour = ndimage.gaussian_filter(rng.standard_normal((height, width, 3)), (0.8 * size, 0.8 * size, 0))
        grain = grain[..., None] / grain.std() + 0.35 * colour / colour.std()
        luma = shown @ WEIGHTS
        shown = shown + grain * (grade.grain * np.sqrt(np.clip(luma * (1 - luma), 0.02, 1)) * 2)[..., None]
    return np.clip(shown, 0, 1)


def resize(pixels, size):
    if (pixels.shape[1], pixels.shape[0]) == tuple(size):
        return pixels
    planes = [Image.fromarray(pixels[..., i].astype(np.float32)).resize(size, Image.LANCZOS) for i in range(3)]
    return np.stack([np.asarray(p) for p in planes], -1)


def picture(shown):
    rng = np.random.default_rng(3)
    return Image.fromarray(np.clip(shown * 255 + rng.random(shown.shape), 0, 255).astype(np.uint8))


def write_webp(image, path, most_kb=240, best=95, least=62):
    """The best quality that fits, with no metadata of any kind. Below 90 the grain turns to small blocks."""
    clean = Image.new("RGB", image.size)
    clean.paste(image)
    for quality in range(best, least - 1, -1):
        data = io.BytesIO()
        clean.save(data, "WEBP", quality=quality, method=6)
        if data.tell() <= most_kb * 1024:
            break
    Path(path).write_bytes(data.getvalue())
    return quality, data.tell()
