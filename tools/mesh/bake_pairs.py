"""Blender 5 study of normal transfer between named Genos mesh parts.

blender -b --python-exit-code 1 -P tools/mesh/bake_pairs.py -- --help
"""
import argparse
import json
import math
from pathlib import Path
import sys

import bmesh
import bpy
from mathutils import Vector
import numpy as np


def arguments():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--low", type=Path, required=True, help="Genos target JSON")
    parser.add_argument("--high", type=Path, required=True, help="Genos source JSON")
    parser.add_argument("--out", type=Path, default=Path("genos-debug/pairs"),
                        help="Destination for low.blend, normal.png and review images")
    parser.add_argument("--size", type=int, default=2048, help="Square atlas width in pixels")
    parser.add_argument("--cage", type=float, default=.006,
                        help="Projection distance in metres either side of the target")
    parser.add_argument("--samples", type=int, default=8, help="Cycles samples per review pixel")
    options = parser.parse_args(sys.argv[sys.argv.index("--") + 1:])
    if options.size < 256 or options.samples < 1 or not 0 < options.cage < math.inf:
        parser.error("Use size >= 256, positive samples and a positive finite cage")
    options.out = options.out.resolve()
    options.out.mkdir(parents=True, exist_ok=True)
    return options


def objects(source, material):
    doc = json.loads(source.read_text())["mesh"]
    coords = {i: (-z, -x, y) for i, x, y, z in doc["vertices"]}
    result = {}
    for part in doc["parts"]:
        name, ids = part["name"], part["vertices"]
        if not name or name in result:
            raise ValueError(f"Expected unique named parts in {source}, got {name!r}")
        local = {v: i for i, v in enumerate(ids)}
        faces = [[local[v] for v in face] for _, face in doc["faces"] if face[0] in local]
        mesh = bpy.data.meshes.new(name)
        mesh.from_pydata([coords[i] for i in ids], [], faces)
        mesh.update()
        mesh.shade_smooth()
        mesh.set_sharp_from_angle(angle=math.radians(40))
        mesh.materials.append(material)
        result[name] = bpy.data.objects.new(name, mesh)
        bpy.context.scene.collection.objects.link(result[name])
    if not result or sum(len(o.data.polygons) for o in result.values()) != len(doc["faces"]):
        raise ValueError(f"Expected a named part for every face in {source}")
    return result


def select(active, *others):
    bpy.ops.object.select_all(action='DESELECT')
    bpy.context.view_layer.objects.active = active
    for obj in (active, *others):
        obj.select_set(True)


def atlas(low, size):
    for obj in low.values():
        select(obj)
        for edge in obj.data.edges:
            edge.use_seam = edge.use_edge_sharp
        tri = obj.modifiers.new("Freeze tangent basis", 'TRIANGULATE')
        tri.quad_method = 'FIXED'
        bpy.ops.object.modifier_apply(modifier=tri.name)
    select(*low.values())
    bpy.ops.object.mode_set(mode='EDIT')
    bpy.ops.mesh.select_all(action='SELECT')
    bpy.ops.uv.smart_project(angle_limit=math.radians(38))
    # Smart project can leave both sides of a marked seam in the same island.
    # Detach one triangle at each remaining weld before packing all charts.
    for obj in low.values():
        mesh = bmesh.from_edit_mesh(obj.data)
        uv = mesh.loops.layers.uv.active
        for edge in mesh.edges:
            if edge.smooth or not edge.is_manifold:
                continue
            a, b = edge.link_loops
            if ((a[uv].uv - b.link_loop_next[uv].uv).length < 1e-5 and
                    (b[uv].uv - a.link_loop_next[uv].uv).length < 1e-5):
                for corner in a.face.loops:
                    corner[uv].uv.x += 0.1 + a.face.index / len(mesh.faces)
        bmesh.update_edit_mesh(obj.data)
    bpy.ops.uv.select_all(action='SELECT')
    bpy.ops.uv.average_islands_scale()
    padding = max(2, size // 256)
    bpy.ops.uv.pack_islands(margin_method='FRACTION', margin=padding/size,
                            shape_method='AABB')
    bpy.ops.object.mode_set(mode='OBJECT')
    sharp = 0
    for obj in low.values():
        mesh = bmesh.new()
        mesh.from_mesh(obj.data)
        uv = mesh.loops.layers.uv.active
        for edge in mesh.edges:
            if edge.smooth or not edge.is_manifold:
                continue
            sharp += 1
            a, b = edge.link_loops
            if (a[uv].uv == b.link_loop_next[uv].uv and
                    b[uv].uv == a.link_loop_next[uv].uv):
                raise ValueError(f"Shared UVs at sharp edge {edge.index} on {obj.name}")
        mesh.free()
    print("Sharp edges checked", sharp)
    return padding


def coverage(low, size):
    """Count strictly interior atlas texel centres, excluding shared edges."""
    hits = np.zeros((size, size), dtype=np.uint16)
    for obj in low.values():
        uv = obj.data.uv_layers.active.uv
        coords = np.empty(len(uv) * 2, dtype=np.float32)
        uv.foreach_get("vector", coords)
        for triangle in coords.astype(float).reshape(-1, 3, 2)*size:
            x, y = np.maximum(0, np.floor(triangle.min(axis=0)).astype(int))
            r, t = np.minimum(size, np.ceil(triangle.max(axis=0)).astype(int))
            yy, xx = np.ogrid[y:t, x:r]
            tests = [(xx+.5-a)*(d-b) - (yy+.5-b)*(c-a)
                     for (a, b), (c, d) in zip(triangle, np.roll(triangle, -1, axis=0))]
            hits[y:t, x:r] += (np.min(tests, axis=0) > 0) | (np.max(tests, axis=0) < 0)
    print("UV texels", np.count_nonzero(hits), "overlapping", np.count_nonzero(hits > 1))
    if not hits.any() or hits.max() > 1:
        raise ValueError("Expected a non-empty atlas with unique texels")


def bake(low, high, mat, args, padding):
    tree = mat.node_tree
    tex = tree.nodes.new("ShaderNodeTexImage")
    tree.nodes.active = tex
    image = bpy.data.images.new("Tangent +Y", args.size, args.size, alpha=False)
    image.colorspace_settings.name = "Non-Color"
    image.generated_color = (.5, .5, 1, 1)
    tex.image = image
    # Only one matching source can contribute rays, even on intersecting shells.
    for i, (name, obj) in enumerate(low.items()):
        select(obj, high[name])
        bpy.ops.object.bake(type='NORMAL', normal_space='TANGENT',
                            use_selected_to_active=True, use_clear=i == 0,
                            cage_extrusion=args.cage, max_ray_distance=2*args.cage,
                            margin=padding, margin_type='EXTEND')
    image.filepath_raw = str(args.out / "normal.png")
    image.file_format = 'PNG'
    image.save()
    image.pack()
    normal = tree.nodes.new("ShaderNodeNormalMap")
    tex.location = (-700, 0)
    normal.location = (-380, 0)
    tree.links.new(tex.outputs["Color"], normal.inputs["Color"])
    tree.links.new(normal.outputs["Normal"], tree.nodes["Principled BSDF"].inputs["Normal"])


def point(obj, pos, target=(0, 0, 0)):
    obj.location = pos
    obj.rotation_euler = (Vector(target)-Vector(pos)).to_track_quat('-Z', 'Y').to_euler()


def studio(scene, samples):
    scene.render.engine = 'CYCLES'
    scene.cycles.samples = samples
    scene.cycles.use_denoising = True
    scene.render.resolution_x = 1350
    scene.render.resolution_y = 630
    scene.render.resolution_percentage = 100
    scene.render.film_transparent = True
    scene.world = bpy.data.worlds.new('Studio')
    scene.world.color = (.32, .36, .44)
    bpy.ops.object.camera_add()
    camera = scene.camera = bpy.context.object
    camera.data.type = 'ORTHO'
    camera.data.ortho_scale = .53
    point(camera, (-.47, -1, .32), (-.02, 0, .006))
    for pos, power, width, height, color in [
        ((-.25, -.36, .52), 8, .55, .15, (1, .88, .74)),
        ((.3, .25, .35), 13, .55, .12, (.75, .86, 1)),
        ((-.58, .08, .12), 5, .14, .36, (1, .86, .67)),
        ((.2, -.42, -.13), 3, .5, .06, (.65, .8, 1)),
    ]:
        bpy.ops.object.light_add(type='AREA')
        lamp = bpy.context.object
        point(lamp, pos)
        lamp.data.energy = power
        lamp.data.shape = 'RECTANGLE'
        lamp.data.size = width
        lamp.data.size_y = height
        lamp.data.color = color


def render(scene, path):
    scene.render.filepath = str(path)
    bpy.ops.render.render(write_still=True)
    img = bpy.data.images.load(str(path))
    img.colorspace_settings.name = 'Non-Color'
    pixels = np.empty(len(img.pixels), dtype=np.float32)
    img.pixels.foreach_get(pixels)
    bpy.data.images.remove(img)
    return pixels.reshape(-1, 4)


def main(args):
    bpy.ops.wm.read_factory_settings(use_empty=True)
    scene = bpy.context.scene
    studio(scene, args.samples)
    mat = bpy.data.materials.new("Inspection")
    mat.use_nodes = True
    inputs = mat.node_tree.nodes["Principled BSDF"].inputs
    inputs["Base Color"].default_value = (.38, .038, .026, 1)
    inputs["Metallic"].default_value = .38
    inputs["Roughness"].default_value = .29
    low = objects(args.low, mat)
    high = objects(args.high, mat.copy())
    if high.keys() != low.keys():
        raise ValueError(f"Unpaired parts: {high.keys() ^ low.keys()}")
    for obj in low.values():
        obj.hide_render = True
    target = render(scene, args.out / "high.png")
    for obj in low.values():
        obj.hide_render = False
    for obj in high.values():
        obj.hide_render = True
    padding = atlas(low, args.size)
    coverage(low, args.size)
    raw = render(scene, args.out / "low.png")
    for obj in high.values():
        obj.hide_render = False
    bake(low, high, mat, args, padding)
    for obj in high.values():
        bpy.data.objects.remove(obj, do_unlink=True)
    baked = render(scene, args.out / "baked.png")
    valid = np.minimum(target[:, 3], raw[:, 3]) == 1
    if not valid.any():
        raise ValueError("No opaque pixels in common for the study camera")
    for label, result in [("low", raw), ("baked", baked)]:
        print(label, "opaque RGB MAE", np.abs(target[valid,:3] - result[valid,:3]).mean()*255)
    select(*low.values())
    bpy.ops.wm.save_as_mainfile(filepath=str(args.out / "low.blend"))


main(arguments())
