"""Render portrait meshes in the same reference studio."""

import argparse
import sys
from pathlib import Path

import bpy
from mathutils import Vector

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument(
    "portrait",
    type=Path,
    help="Packed Blender scene with the head in the B19 world frame",
)
parser.add_argument(
    "--out",
    type=Path,
    default=Path("genos-debug/portrait-review"),
    help="Folder for the four studio views",
)
args = parser.parse_args(sys.argv[sys.argv.index("--") + 1 :])
args.out.mkdir(parents=True, exist_ok=True)
sc = bpy.context.scene
if args.portrait.resolve() != Path(bpy.data.filepath).resolve():
    for ob in list(sc.objects):
        if ob.type not in {"CAMERA", "LIGHT"}:
            bpy.data.objects.remove(ob, do_unlink=True)
    with bpy.data.libraries.load(str(args.portrait.resolve())) as (src, dst):
        dst.objects = src.objects
    for obj in dst.objects:
        if obj and obj.type in {"MESH", "CURVE", "CURVES", "EMPTY", "ARMATURE"}:
            sc.collection.objects.link(obj)
            print(obj.name, obj.hide_render, obj.location[:])
cam = sc.camera
cam.data.type = "ORTHO"
cam.data.ortho_scale = 0.312
sc.render.resolution_x = 530
sc.render.resolution_y = 650
sc.cycles.samples = 12
for light in sc.objects:
    if light.type == "LIGHT" and light.data.size >= 0.1:
        light.data.energy = (
            1.65 if light.location.y < -0.4 else 7 if light.location.y < 0 else 0.65
        )
focus = Vector((0, -0.05, 1.663))
for view, v in [
    ("Front", (0, -1, 0)),
    ("Side", (-1, 0, 0)),
    ("Turn", (0.63, -0.78, 0)),
    ("Rear", (0, 1, 0)),
]:
    cam.location = focus + Vector(v)
    cam.rotation_euler = (focus - cam.location).to_track_quat("-Z", "Y").to_euler()
    sc.render.filepath = str((args.out / (view + ".png")).resolve())
    bpy.ops.render.render(write_still=True)
