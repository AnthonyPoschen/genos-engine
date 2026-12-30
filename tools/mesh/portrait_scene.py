"""Internal Blender steps for build-portrait.py. Start each from the B19 studio."""

import json
import sys
from pathlib import Path

import bpy as b
import numpy as np
from mathutils.bvhtree import BVHTree

sys.path.insert(0, str(Path(__file__).resolve().parent))
from portrait_groom import grow, sat


def reshape(rest, faces, cfg):
    """Warp the continuous B19 rest cage. Leave the globes and lid openings fixed."""
    p = rest.copy()
    x, y, z = rest.T

    def bell(a, c, r):
        return np.exp(-(((a - c) / r) ** 2))

    face = sat((z - 30) / 65)
    lower = sat((-y - 9) / 34)
    centre = bell(x, 0, 45)
    nose = bell(y, -37, 16) * bell(x, 0, 19) * face
    mouth = bell(y, -70, 17) * bell(x, 0, 32) * face
    p[:, 0] *= (
        1
        + (cfg["cheek_scale"] - 1) * bell(y, -23, 33) * sat((abs(x) - 44) / 21)
        + (cfg["jaw_scale"] - 1) * bell(y, -83, 46) * sat((abs(x) - 22) / 30)
    )
    p[:, 0] *= 1 + (cfg["nose_scale"] - 1) * nose + (cfg["mouth_scale"] - 1) * mouth
    offsets = np.interp(
        -y,
        [8, 44, 70, 121, 175],
        [
            0,
            cfg["nose_drop_mm"] - 44,
            cfg["mouth_drop_mm"] - 70,
            cfg["chin_drop_mm"] - 121,
            0,
        ],
    )
    p[:, 1] -= offsets * face * (centre + (1 - centre) * lower * 0.8)
    p[:, 1] += (y + 70) * (cfg["lip_scale"] - 1) * mouth * bell(y, -70, 10)
    p[:, 2] += (
        cfg["nose_depth_mm"] * nose
        + cfg["mouth_depth_mm"] * mouth
        + cfg["chin_depth_mm"] * bell(y, -104, 22) * centre * face
    )
    # Separate the outer ear and temple from the central width controls.
    u = abs(x)
    p[:, 0] -= np.sign(x) * (
        sat((u - 50) / 25)
        * (cfg["temple_inset_mm"] + cfg["ear_inset_mm"] * sat((64 - z) / 30))
        + np.maximum(u - 75, 0) * cfg["ear_tuck"]
    )
    p[:, 1] -= cfg["ear_drop_mm"] * sat((u - 64) / 12) * bell(y, -12, 43)
    p[:, 1] -= cfg["crown_drop_mm"] * sat((y - 23) / 84)
    p[:, 0] *= 1 + (cfg["forehead_scale"] - 1) * sat((y - 8) / 52)
    p[:, 2] += (
        cfg["bridge_depth_mm"] * bell(x, 0, 15) * bell(y, -14, 19) * sat((z - 122) / 14)
    )
    # Shape the two rolls relative to the rest seam before the photo transfer.
    h = y + 70
    v = sat((z - 112) / 19) * bell(x, 0, 28)
    p[:, 1] += (
        cfg["lip_roll"] * h * bell(h, 0, 14)
        - cfg["lip_close_mm"] * np.tanh(h / 1.65) * bell(h, 0, 7)
    ) * v
    p[:, 2] += v * (
        cfg["upper_lip_mm"] * bell(h, 6, 6)
        + cfg["lower_lip_mm"] * bell(h, -6, 6)
        - cfg["seam_inset_mm"] * bell(h, 0, 1.8)
    )
    p[:, 2] -= cfg["chin_inset_mm"] * bell(y, -101, 20) * bell(x, 0, 32) * face
    p[:, 2] += cfg["tip_depth_mm"] * bell(x, 0, 15) * bell(y, -30, 13) * face
    p[:, 1] -= cfg["tip_drop_mm"] * bell(x, 0, 21) * bell(y, -39, 10) * face
    if cfg["bridge_relax"]:
        i = faces.ravel()
        j = np.roll(faces, 1, axis=1).ravel()
        w = bell(y, -14, 7) * bell(x, 0, 20) * sat((z - 121) / 10)
        degree = np.maximum(1, np.bincount(i))
        for _ in range(cfg["bridge_relax"]):
            local = np.bincount(i, p[j, 2]) / degree
            p[:, 2] += 0.7 * w * (local - p[:, 2])
    return p


stage, folder = sys.argv[sys.argv.index("--") + 1 :]
folder = Path(folder)
cfg = json.loads((folder / "settings.json").read_text())
sc = b.context.scene
head = b.data.objects["Evan"]
head.name = cfg["name"]
for ob in list(sc.objects):
    if ob.type == "MESH" and ob != head:
        b.data.objects.remove(ob, do_unlink=True)
b.ops.object.select_all(action="DESELECT")
b.context.view_layer.objects.active = head
head.select_set(True)
me = head.data
raw = np.array([v.co[:] for v in me.vertices])[:, [0, 2, 1]] * [1000, 1000, -1000] - [
    0,
    1684,
    0,
]
f = np.array([poly.vertices[:] for poly in me.polygons])
names = np.array(
    [
        head.vertex_groups[max(v.groups, key=lambda g: g.weight).group].name
        for v in me.vertices
    ]
)
eye = np.char.startswith(names, "eye")
p = reshape(raw, f, cfg)
p[eye] = raw[eye]
if cfg["lid_wrap"]:
    from portrait_lids import fit_lids

    fit_lids(p, names, cfg["lid_wrap"])
if "profile" in cfg:
    from portrait_profile import fit_profile

    fit_profile(
        p,
        f,
        names,
        cfg["profile"],
        cfg["profile_strength"],
        cfg["lip_seal"],
        cfg["mouth_drop_mm"],
        cfg["profile_shift_mm"],
    )
me.vertices.foreach_set(
    "co", (p[:, [0, 2, 1]] * [1, -1, 1] / 1000 + [0, 0, 1.684]).astype("f").ravel()
)
me.update()
tree = BVHTree.FromPolygons(p, f)
hits = [(i, j) for i, j in tree.overlap(tree) if i < j and not set(f[i]) & set(f[j])]
if hits:
    raise ValueError(
        f"{len(hits)} intersecting head faces near {p[f[hits[0][0]]].mean(0)} mm"
    )


def angle(p):
    return np.arctan2(p[..., 0], p[..., 2] - 22) * 100


q = p[f]
# Paint lips relative to the unposed template. Hair and brows follow the fitted skin.
old = raw[f]
blend = sat((-q[:, :, 1] - 36) / 24) * sat((q[:, :, 2] - 90) / 25)
u = (angle(q) * (1 - blend) + angle(old) * blend) / 628.31853 + 0.5
seam = np.ptp(u, 1) > 0.5
u[seam] = np.where(u[seam] < 0.5, u[seam] + 1, u[seam])
uv = np.stack([u, (124 - q[:, :, 1] * (1 - blend) - old[:, :, 1] * blend) / 400], 2)
is_eye = eye[f[:, 0]]
uv[is_eye] = np.stack(
    [
        0.1 + (q[:, :, 0] - np.sign(q[:, :, 0]) * 31.5) / 200,
        0.91 - (q[:, :, 1] - 0.6) / 200,
    ],
    2,
)[is_eye]
# Ear islands get a warm skin sample instead of the scalp projection.
uv[np.isin(names[f], "ear").any(1)] = np.stack(
    [0.55 + q[:, :, 2] / 1400, 0.365 - q[:, :, 1] / 1300], 2
)[np.isin(names[f], "ear").any(1)]


def unwrap():
    b.ops.object.mode_set(mode="EDIT")
    b.ops.mesh.select_all(action="SELECT")
    b.ops.uv.smart_project(angle_limit=1.12, island_margin=0.0016, scale_to_bounds=True)
    b.ops.object.mode_set(mode="OBJECT")
    a = np.empty((len(f) * 4, 2), "f")
    me.uv_layers.active.data.foreach_get("uv", a.ravel())
    # Set aside the bottom strip for groom colour variation.
    a[:, 1] = 0.01 + 0.8 * a[:, 1]
    return a.reshape(-1, 4, 2)


if stage == "unwrap":
    np.savez(folder / "charts.npz", rest=old, src=uv, dst=unwrap(), q=q)
    sys.exit(0)
uv = np.load(folder / "charts.npz")["dst"].astype(float)
me.uv_layers.active.data.foreach_set("uv", (uv * [1, -1] + [0, 1]).astype("f").ravel())

blocks = [("Head", p, f, uv)]

for old_image in list(b.data.images):
    new = b.data.images.load(str((folder / old_image.name).resolve()))
    new.colorspace_settings.name = old_image.colorspace_settings.name
    old_image.user_remap(new)
    b.data.images.remove(old_image)
    new.name = Path(new.filepath).name
    new.pack()
    new.filepath = "//" + new.name
hair = b.data.materials["Hair"]


def make(name, p, f, mat):
    me = b.data.meshes.new(name)
    me.from_pydata(
        (p[:, [0, 2, 1]] * [1, -1, 1] / 1000 + [0, 0, 1.684]).tolist(), [], f.tolist()
    )
    me.update()
    o = b.data.objects.new(name, me)
    sc.collection.objects.link(o)
    me.materials.append(mat)
    me.polygons.foreach_set("use_smooth", np.ones(len(f), bool))
    return o


def uvmap(me, uv):
    layer = me.uv_layers.new()
    layer.data.foreach_set("uv", (uv * [1, -1] + [0, 1]).astype("f").ravel())


normals = np.array([v.normal[:] for v in me.vertices])[:, [0, 2, 1]] * [1, 1, -1]
for name, points, quads, tex in grow(p, f, names, normals, cfg):
    obj = make(name, points, quads, hair)
    uvmap(obj.data, tex)
    if not name.endswith(" fine"):
        blocks.append((name, points, quads, tex))
rng = np.random.default_rng(59)


def lashes():
    from mathutils.bvhtree import BVHTree

    tree = BVHTree.FromPolygons(p, f)
    bases = []
    for side in (1, -1):
        for px in np.linspace(22, 43, 104):
            px = side * (px + rng.uniform(-0.09, 0.09))
            for y in np.arange(7.0, -4.0, -0.12):
                _pos, _, idx, _ = tree.ray_cast((px, y, 180), (0, 0, -1))
                if idx is not None and is_eye[idx]:
                    root = tree.ray_cast((px, y + 0.32, 180), (0, 0, -1))[0]
                    if root is not None:
                        bases.append(list(root))
                    break
    root = np.array(bases)
    n = len(root)
    side = np.sign(root[:, 0])
    d = np.stack(
        [
            side * rng.uniform(0.25, 1.6, n),
            rng.uniform(-0.35, 0.25, n),
            rng.uniform(1.7, 3.8, n),
        ],
        1,
    )
    ring = []
    for step in (0, 0.45, 1):
        center = root + d * step + [0, step**2 * 1.42, -0.26]
        for sign in (-1, 1):
            ring.append(center + [sign * (0.115 - 0.098 * step), 0, 0])
    pts = np.stack(ring, 1).reshape(-1, 3)
    fs = (
        np.arange(n)[:, None, None] * 6 + np.array([[0, 1, 3, 2], [2, 3, 5, 4]])
    ).reshape(-1, 4)
    obj = make("Upper lashes", pts, fs, hair)
    uvmap(
        obj.data,
        np.tile(
            [[0.272, 0.86], [0.277, 0.86], [0.277, 0.94], [0.272, 0.94]],
            (len(fs), 1, 1),
        ),
    )


lashes()


doc = json.loads(Path("assets/built/dunlin-b16/head.json").read_text())
m = doc["mesh"]


def export():
    verts = []
    faces = []
    uvs = []
    parts = []
    for name, pts, fs, v in blocks:
        start = len(verts) + 1
        parts.append(
            dict(
                m["parts"][0], name=name, vertices=list(range(start, start + len(pts)))
            )
        )
        verts.extend(
            [
                [i, *row]
                for i, row in enumerate(
                    ((pts + [0, 1684, 0]) / 1000).round(8).tolist(), start
                )
            ]
        )
        for face, loop in zip((fs + start).tolist(), v.round(7).tolist()):
            idx = len(faces) + 1
            faces.append([idx, face])
            uvs.extend([[idx, i, *xy] for i, xy in zip(face, loop)])
    m.update(
        vertices=verts,
        faces=faces,
        parts=parts,
        uvs=uvs,
        next_vertex=len(verts) + 1,
        next_face=len(faces) + 1,
        texture=cfg["texture"],
    )
    doc["key"] = cfg["key"]
    json.dump(
        doc,
        (folder / (head.name + ".json")).open("w"),
        separators=(",", ":"),
        allow_nan=False,
    )
    print("Native", len(verts), len(faces), flush=True)


export()


sc.render.filepath = "//portrait.png"
b.context.preferences.filepaths.save_version = 0
b.ops.wm.save_as_mainfile(
    filepath=str((folder / (head.name + ".blend")).resolve()), compress=True
)
