"""Use the same triangle corners and maps in a single portable glTF mesh."""

from functools import partial

import numpy as np
import trimesh
from atlas import raster
from glb_skin import add_skin
from PIL import Image
from wardrobe import visible_faces


def check_atlas(model):
    """Detect double-painted texel centres after glTF UV quantisation."""
    size = model.visual.material.baseColorTexture.width
    uv = model.visual.uv[model.faces] * size
    check_interiors(uv, size, "GLB")


def check_interiors(uv, size, label):
    if not np.isfinite(uv).all() or uv.min() < 0 or uv.max() > size:
        raise ValueError(f"{label} UV outside the atlas")
    counts = np.zeros(size * size, dtype=np.uint32)
    for triangles in np.array_split(uv, 96):
        x, y, _, bary = raster(triangles)
        # An exact shared edge may be rasterised by either neighbouring face.
        inside = bary.min(axis=1) > 1e-6
        np.add.at(counts, y[inside] * size + x[inside], 1)
    covered = np.count_nonzero(counts)
    repeated = int(counts.sum()) - covered
    if not covered or repeated:
        raise ValueError(
            f"{label} atlas covers {covered} texels with {repeated} repeats"
        )
    print(f"{label} atlas covers {covered} texel interiors without overlap")


def export_glb(doc, folder, uv):
    mesh = doc["mesh"]
    points = np.array(mesh["vertices"])[:, 1:]
    faces = np.array([f for _, f in mesh["faces"]]) - 1
    # The portable preview only exercises one outfit. Check the UVs of
    # every alternative together before filtering out unworn triangles.
    with Image.open(folder / "dunlin_albedo.png") as image:
        check_interiors(uv * image.width, image.width, "Wardrobe")
    shown = visible_faces(mesh, faces)
    uv = uv[shown]
    used, remap = np.unique(faces[shown], return_inverse=True)
    points = points[used]
    faces = remap.reshape(-1, 3)
    surface = trimesh.Trimesh(points, faces, process=False)
    normals = surface.vertex_normals[faces].copy()
    triangle = surface.face_normals
    sharp = np.sum(normals * triangle[:, None, :], axis=2) < np.cos(np.deg2rad(55))
    normals[sharp] = np.broadcast_to(triangle[:, None, :], normals.shape)[sharp]
    packed = Image.open(folder / "dunlin_orm.png")
    material = trimesh.visual.material.PBRMaterial(
        name="Dunlin",
        baseColorTexture=Image.open(folder / "dunlin_albedo.png"),
        metallicRoughnessTexture=packed,
        occlusionTexture=packed,
        normalTexture=Image.open(folder / "dunlin_normal.png"),
        metallicFactor=1.0,
        roughnessFactor=1.0,
    )
    corners = np.concatenate([points[faces], normals, uv], axis=2).reshape(-1, 8)
    if mesh.get("bones"):
        corners = np.column_stack((corners, used[faces.ravel()] + 1))
    data, indices = np.unique(corners, axis=0, return_inverse=True)
    tex = trimesh.visual.TextureVisuals(
        uv=data[:, 6:8] * [1, -1] + [0, 1], material=material
    )
    model = trimesh.Trimesh(
        vertices=data[:, :3],
        faces=indices.reshape(-1, 3),
        vertex_normals=data[:, 3:6],
        visual=tex,
        process=False,
    )
    out = folder / "dunlin.glb"
    skin = (
        partial(add_skin, mesh, data[:, 8].astype(int)) if mesh.get("bones") else None
    )
    model.export(out, include_normals=True, buffer_postprocessor=skin)
    read = trimesh.load_mesh(out, process=False)
    if len(read.faces) != len(faces) or not np.allclose(read.bounds, surface.bounds):
        raise ValueError("GLB shape differs from the native mesh")
    check_atlas(read)
