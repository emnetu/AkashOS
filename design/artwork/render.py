"""Runs inside Blender: `blender -b -P render.py -- <picture id>...`"""

import importlib
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))
sys.dont_write_bytecode = True

from kit import stage
from pictures import PICTURES

for name in sys.argv[sys.argv.index("--") + 1 :]:
    picture = PICTURES[name]
    stage.clear()
    scene = importlib.import_module(f"scenes.{picture.scene}")
    options = getattr(scene, name.replace("media-", "").replace("-", "_"))() or {}
    stage.shoot(name, picture.size, samples=picture.samples, **options)
