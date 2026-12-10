#!/usr/bin/env python3
"""Print the mesh_do command list that gives the dressed soldier its
materials (config `part_materials`) and its atlases: one `set_texture`
with `part` for each root part in `atlas_roots`, pointing at
MAPS_DIR/<prefix><atlas>_albedo.png (the normal and ORM maps sit beside).

Usage: commands.py MAPS_DIR [--prefix soldier_] [--config config.json] > cmds.json
"""

from __future__ import annotations

import argparse
import json
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from doc import load_config  # noqa: E402


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("maps_dir")
    ap.add_argument("--prefix", default="")
    ap.add_argument("--config")
    a = ap.parse_args()
    cfg = load_config(a.config)
    cmds = [{"command": "set_part_material", "name": p, "material": m, "quiet": True} for p, m in cfg["part_materials"].items()]
    for part, atlas in cfg["atlas_roots"].items():
        cmds.append({"command": "set_texture", "part": part, "path": f"{a.maps_dir}/{a.prefix}{atlas}_albedo.png", "quiet": True})
    cmds.append({"command": "describe"})
    print(json.dumps(cmds))


if __name__ == "__main__":
    main()
