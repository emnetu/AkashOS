"""Makes the sample pictures, from nothing but these scripts.

    python design/artwork/make.py --blender <blender.exe> --cache <a roomy folder> [id ...]

With no ids it makes all of them. `--quality draft` takes seconds and leaves its
pictures in the cache, never in the seed folder. `--print-only` skips rendering and
develops the frames already in the cache again, which is how a grade is adjusted.
`--through` puts another command in front of Blender, such as a queue for a shared
graphics card.

Needs Python with numpy, scipy and Pillow, an NVIDIA RTX card and Blender 5.3. The
committed pictures were made with blender-5.3.1-windows-x64.zip, whose SHA-256 is
7545c1e6e505297e8ba63d2cd6939daeba6c90c91946a8f6b7ef741e334b8005.

Every shape, texture and light is made here. The one thing by someone else is the
typeface of the labels on the contact sheet: Aileron, CC0, which comes with Pillow
(https://dotcolon.net/fonts/aileron).
"""

import argparse
import os
import shlex
import subprocess
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
sys.dont_write_bytecode = True

import numpy as np  # noqa: E402
from PIL import Image, ImageDraw, ImageFont  # noqa: E402

from kit import darkroom  # noqa: E402
from pictures import PICTURES  # noqa: E402

MEDIA = HERE.parents[1] / "crates/akash-fs/seed/media"
WALL = (203, 194, 211)
INK = (38, 28, 48)


def render(ids, options):
    settings = {
        "ARTWORK_CACHE": str(options.cache),
        "ARTWORK_QUALITY": options.quality,
        "BLENDER_USER_RESOURCES": str(options.cache / "blender"),
    }
    blender = [str(options.blender), "-b", "--factory-startup", "-noaudio", "--python-exit-code", "1", "-P", str(HERE / "render.py"), "--"]
    # A fresh Blender for each picture, so none can lean on what another left behind.
    for name in ids:
        done = subprocess.run([*shlex.split(options.through, posix=False), *blender, name], env={**os.environ, **settings}, capture_output=True, text=True, encoding="utf-8", errors="replace")
        if done.returncode:
            sys.exit(f"{name} did not render:\n{done.stdout[-3000:]}\n{done.stderr[-3000:]}")
        print(f"rendered {name}", flush=True)


def finish(name, cache, folder):
    picture = PICTURES[name]
    frame = np.load(cache / "linear" / f"{name}.npy")
    if folder == MEDIA and frame.shape[1] < picture.size[0]:
        sys.exit(f"The cache only holds a draft of {name}. Render it again first.")
    shown = darkroom.resize(darkroom.develop(frame, picture.grade), picture.size)
    path = folder / f"{name}.webp"
    quality, size = darkroom.write_webp(darkroom.picture(np.clip(shown, 0, 1)), path)
    print(f"{path.name}  {picture.size[0]}x{picture.size[1]}  {size / 1024:.0f} KB at quality {quality}")


def contact_sheet(path, width=2400, gap=26, small=140):
    """Every album as one row, then every picture again at the size of a thumbnail."""
    albums = {}
    for name in PICTURES:
        if (MEDIA / f"{name}.webp").exists():
            albums.setdefault(name.rsplit("-", 1)[0], []).append(name)
    pictures = {name: Image.open(MEDIA / f"{name}.webp").convert("RGB") for names in albums.values() for name in names}
    rows, y = [], gap
    for names in albums.values():
        shapes = [pictures[n].width / pictures[n].height for n in names]
        height = min(round((width - gap * (len(names) + 1)) / sum(shapes)), 760)
        rows.append((names, y, height))
        y += height + 48
    sheet = Image.new("RGB", (width, y + 2 * (small + 10) + gap), WALL)
    draw, font = ImageDraw.Draw(sheet), ImageFont.load_default(17)
    for names, top, height in rows:
        x = gap
        for name in names:
            copy = pictures[name].resize((round(height * pictures[name].width / pictures[name].height), height), Image.LANCZOS)
            sheet.paste(copy, (x, top))
            draw.text((x, top + height + 8), name, fill=INK, font=font)
            x += copy.width + gap
    x = gap
    for i, image in enumerate(pictures.values()):
        image.thumbnail((small, small), Image.LANCZOS)
        if i == (len(pictures) + 1) // 2:
            x, y = gap, y + small + 10
        sheet.paste(image, (x, y))
        x += image.width + 10
    quality, size = darkroom.write_webp(sheet, path, most_kb=900)
    print(f"{path.name}  {sheet.width}x{sheet.height}  {size / 1024:.0f} KB")


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("ids", nargs="*", help="pictures to make, all of them by default")
    parser.add_argument("--blender", type=Path)
    parser.add_argument("--cache", type=Path, required=True)
    parser.add_argument("--quality", choices=("draft", "proof", "final"), default="final")
    parser.add_argument("--print-only", action="store_true")
    parser.add_argument("--through", default="", help="a command to run Blender through")
    options = parser.parse_args()
    ids = options.ids or list(PICTURES)
    unknown = [name for name in ids if name not in PICTURES]
    if unknown:
        sys.exit(f"No such picture: {', '.join(unknown)}")
    options.cache = options.cache.resolve()
    if not options.print_only:
        if not options.blender:
            sys.exit("--blender is needed to render")
        if not (options.cache / "textures/washi-close.png").exists():
            from kit import textures

            textures.main(options.cache / "textures")
        render(ids, options)
    folder = MEDIA if options.quality == "final" else options.cache / options.quality
    folder.mkdir(parents=True, exist_ok=True)
    for name in ids:
        finish(name, options.cache, folder)
    if folder == MEDIA:
        contact_sheet(HERE / "contact-sheet.webp")


if __name__ == "__main__":
    main()
