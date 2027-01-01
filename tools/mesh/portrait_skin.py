"""Paint the cylindrical head atlas, iris and groom swatches."""

from pathlib import Path

import numpy as np
from PIL import Image
from portrait_groom import sat, screen
from scipy.ndimage import distance_transform_edt, gaussian_filter, map_coordinates

SIZE = 3072


def _paint(cfg, size=2048):
    rng = np.random.default_rng(131)

    def noise(r):
        n = gaussian_filter(
            rng.standard_normal((size, size), dtype=np.float32), r, mode="wrap"
        )
        return n / n.std()

    a = np.arange(size, dtype="f") + 0.5
    x, y = np.meshgrid((a / size - 0.5) * 628.31853, 124 - a / size * 400)
    u = abs(x)

    def spot(x0, y0, w, h):
        return np.exp(-(((u - x0) / w) ** 2) - ((y - y0) / h) ** 2)

    fine = noise(0.52)
    grain = noise(1.8)
    mid = noise(7)
    wide = noise(21)
    pores = 2.1 * fine + 1.6 * grain
    colour = np.empty((*x.shape, 3), "f")
    # Scale skin markings and lip pigment with each channel of the base tone.
    colour[:] = 0

    def tint(rgb, factor):
        for k, v in enumerate(rgb):
            colour[:, :, k] += factor * v

    def mix(rgb, t):
        for k, v in enumerate(rgb):
            colour[:, :, k] += (v - colour[:, :, k]) * t

    tint([1, 0.95, 0.8], pores + mid * 2.8 + wide * 2)
    tint([4, -3, -2], 0.5 * wide + 0.3 * mid)
    tint(
        [11, -8, -5],
        spot(42, -24, 24, 17) + spot(0, -33, 15, 19) + spot(176, -27, 42, 42),
    )
    tint([-28, -26, -18], spot(33, 1, 20, 11) + 0.49 * spot(33, -9, 16, 7))
    tint([-21, -18, -14], spot(0, -45, 16, 4) + spot(6, -43, 6, 5))
    tint([-50, -39, -34], sat((grain - 2.34) * 1.5) * spot(33, -20, 60, 50))
    tint([-10, -10, -9], spot(32, -14, 17, 3) + spot(35, 7, 14, 2))
    tint([7, -5, -4], spot(18, -6, 8, 6) + spot(34, -27, 20, 12))
    tint([-11, -7, -4], spot(3, -57, 2, 6) * 0.4 + spot(0, -83, 17, 4))
    tint([-9, -5, -1], spot(0, -87, 55, 32) * sat((grain + 0.2) * 0.9))
    for level in (32, 44, 54):
        crease = np.exp(
            -(((y - level + 0.002 * u * u + mid * 0.18) / 0.62) ** 2) - (u / 39) ** 4
        )
        tint([-9, -7, -6], crease)
    lip = sat(
        (
            1
            - (u / 21) ** 2
            - ((y + 69.7 + 0.5 * np.cos(x * 0.6)) / cfg["lip_radius_mm"]) ** 2
        )
        * 3
    )
    colour[:] = (1 + colour / [186, 131, 106]) * cfg["skin_rgb"]
    mix(np.asarray(cfg["skin_rgb"]) * cfg["lip_tint"], lip * 0.85)
    tint(np.asarray(cfg["skin_rgb"]) * -0.39, spot(0, -70, 21, 0.87))
    tint(np.asarray(cfg["lower_lip_tint"]), spot(0, -76, 15, 4))
    scalp, brow = screen(x + fine * 0.27, y + grain * 0.65 + fine * 0.4, cfg)
    groom = np.maximum(scalp, brow)
    mix(
        cfg["hair_rgb"],
        sat((0.9 * scalp + 0.70 * brow) * (1 + 0.09 * fine + 0.09 * grain)),
    )
    tint([1, 1, 1], groom * (fine * 5 + grain * 4))
    rough = (
        150 + fine * 9 + grain * 6 + mid * 4 + groom * 25 - spot(0, -14, 12, 42) * 32
    )
    height = fine * 0.052 + grain * 0.072 + mid * 0.08 + groom * 0.08 * grain
    # Lower strip holds an eye disk and a root-to-tip palette for the locks.
    disk = (a[:, None] / size > 0.825) & (a[None, :] / size < 0.21)
    dx, dy = np.meshgrid((a / size - 0.1) * 200, (a / size - 0.91) * 200)
    r = np.hypot(dx, dy)
    theta = np.arctan2(dy, dx)
    iris = sat((6 - r) * 3)
    mix(cfg["sclera_rgb"], disk)
    mix(cfg["iris_rgb"], iris * disk)
    ray = (
        13 * np.sin(theta * 102 + r * 0.35)
        + 10 * np.sin(theta * 43 - r * 0.34)
        + 8 * fine
    )
    tint([1, 0.84, 0.41], ray * iris * disk)
    mix(np.asarray(cfg["iris_rgb"]) * 0.54, sat((r - 4.8) * 1.25) * iris * disk)
    mix([17, 13, 12], sat((2.53 - r) * 5) * disk)
    rough[disk] = 31
    height[disk] = 0
    hair = (a[:, None] / size > 0.825) & (a[None, :] / size > 0.23)
    value = (
        sat((a[None, :] / size - 0.25) / 0.72) * 54
        + sat((a[:, None] / size - 0.84) * 7) * 19
        + 3 * fine
    )
    for k, v in enumerate(cfg["hair_rgb"]):
        colour[:, :, k][hair] = (v * (0.52 + value / 50))[hair]
    rough[hair] = 177
    height[hair] = 0
    return colour, rough.astype("f"), height.astype("f")


def _projection(photo, pupils):
    left, right = np.asarray(pupils, dtype="f")
    # The fitted head uses a 63 mm eye baseline, with +Y up.
    dx, dy = (right - left) / 63
    scale = np.hypot(dx, dy)
    if scale == 0:
        raise ValueError("Pupils must be distinct")
    cx, cy = (left + right) / 2
    with Image.open(photo) as image:
        grey = np.asarray(image.convert("L"), dtype="f")
    band = gaussian_filter(grey, 0.52 * scale) - gaussian_filter(grey, 6.3 * scale)

    def sample(x, y):
        return map_coordinates(
            band, [cy + dy * x - dx * y, cx + dx * x + dy * y], order=1
        )

    return sample


def _skin_masks(x, y, z):
    """Locate cavities and exposed skin in the B19 rest pose, in mm."""
    u = abs(x)
    nostril = (
        sat((139 - z) / 4)
        * sat((z - 125) / 4)
        * sat((6 - abs(u - 9)) / 2)
        * sat((4 - abs(y + 42)) / 2)
    )
    mouth = (
        sat((123 - z) / 8)
        * sat((z - 96) / 6)
        * sat((20 - u) / 4)
        * sat((7 - abs(y + 70)) / 3)
    )
    shade = 1 - np.maximum(0.65 * nostril, 0.95 * mouth)
    skin = (
        sat((z - 90) / 25)
        * sat((61 - u) / 12)
        * sat((72 - y) / 17)
        * sat((y + 119) / 16)
    )
    skin *= 1 - sat((12 - abs(y)) / 5) * sat((23 - abs(u - 31)) / 6)
    skin *= 1 - sat((15 - abs(y + 70)) / 6) * sat((33 - u) / 7)
    skin *= 1 - sat((10 - abs(y + 42)) / 6) * sat((18 - u) / 6)
    return shade, skin


def _triangles(a):
    return a[:, [[0, 1, 2], [2, 3, 0]]].reshape(-1, 3, a.shape[-1])


def _cross(s, t):
    return s[0] * t[1] - s[1] * t[0]


def _raster(charts, sample, strength, cavities):
    tri = _triangles(charts["dst"]) * SIZE - 0.5
    attr = _triangles(
        np.concatenate([charts["src"], charts["q"], charts["rest"]], axis=2)
    )
    tex = np.zeros((SIZE, SIZE, 4), "f")
    lo = np.ceil(tri.min(1)).astype(int)
    hi = np.floor(tri.max(1)).astype(int)
    dx, dy = (hi - lo + 1).T
    for chunk in np.array_split(np.arange(len(tri)), 90):
        size = (dx * dy)[chunk]
        i = np.repeat(chunk, size)
        k = np.arange(len(i)) - np.repeat(size.cumsum() - size, size)
        x = lo[i, 0] + k % dx[i]
        y = lo[i, 1] + k // dx[i]
        a, b, c = tri[i].transpose(1, 2, 0)
        u = b - a
        v = c - a
        d = np.stack([x, y]) - a
        det = _cross(u, v)
        with np.errstate(invalid="ignore", divide="ignore"):
            r = _cross(d, v) / det
            t = _cross(u, d) / det
        ok = (r >= 0) & (t >= 0) & (r + t <= 1)
        w = np.stack([1 - r - t, r, t], 1)[ok]
        s, h, px, py, _, rx, ry, rz = np.einsum("ij,ijk->ik", w, attr[i[ok]]).T
        shade, skin = _skin_masks(rx, ry, rz)
        if cavities:
            # Recessed nostril tubes and lip returns receive little direct fill.
            # Locate the lining before deformation so the mask tracks the fit.
            tube = (
                sat((140 - rz) / 3)
                * sat((rz - 126) / 5)
                * sat((6 - abs(abs(rx) - 10)) / 2)
                * sat((9 - abs(ry + 37)) / 4)
            )
            contact = (
                sat((23 - abs(rx)) / 6)
                * sat((4.8 - abs(ry + 70)) / 2.8)
                * sat((rz - 123) / 10)
            )
            shade *= 1 - np.maximum(0.82 * tube, 0.76 * contact)
        eye = h > 0.825
        shade[eye] = 1
        skin[eye] = 0
        detail = skin * strength * np.clip(0.56 * sample(px, py), -16, 13)
        tex[y[ok], x[ok]] = np.stack([s % 1, h, shade, detail], 1)
    # Fill chart margins before taking derivatives. The groom samples the strip directly.
    ids = distance_transform_edt(
        tex[:, :, 2] == 0, return_distances=False, return_indices=True
    )
    tex = tex[tuple(ids)]
    off = int(SIZE * 0.825)
    idx = (np.arange(SIZE, dtype="f") + 0.5) / SIZE
    tex[off:, :, 0] = idx
    tex[off:, :, 1] = idx[off:, None]
    tex[off:, :, 2:] = [1, 0]
    return tex


def bake(folder: Path, photo: Path, cfg: dict):
    """Bake colour, roughness and tangent normals for the packed portrait charts."""
    sample = _projection(photo, cfg["pupils"])
    with np.load(folder / "charts.npz") as charts:
        tex = _raster(charts, sample, cfg["detail"], cfg["cavity_shade"])
    colour, rough, height = _paint(cfg)
    coords = tex[:, :, [1, 0]].transpose(2, 0, 1) * len(height) - 0.5

    def resample(channel):
        return map_coordinates(channel, coords, order=1, mode="nearest")

    def save(name, data):
        Image.fromarray(data.clip(0, 255).astype("uint8")).save(
            folder / (name + ".png"), compress_level=2
        )

    rgb = np.empty((SIZE, SIZE, 3), "f")
    for i in range(3):
        rgb[:, :, i] = resample(colour[:, :, i]) * tex[:, :, 2] + tex[:, :, 3]
    save("colour", rgb)
    save("roughness", resample(rough))
    # Genos discovers material maps by the colour filename. Keep eye surfaces
    # distinct from skin. Steep lid and lip returns need broad highlights.
    if cfg["native_skin"]:
        layer = tex[:, :, 1]
        matte = np.clip(0.38 * resample(rough) + 146, 155, 229)
        # Broaden grazing highlights at recessed lid and lip returns.
        co = tex[:, :, 0]
        u = abs(co - 0.5) * 628.31853
        y = 124 - 400 * layer
        lids = sat((21 - abs(u - 31)) / 7) * sat((10 - abs(y)) / 4)
        lips = sat((31 - u) / 7) * sat((9 - abs(y + 70)) / 3)
        nose = sat((21 - u) / 7) * sat((9 - abs(y + 39)) / 4)
        matte += np.maximum.reduce([lids, lips, nose]) * (253 - matte)
        skin = layer < 0.825
        native = np.where(skin, matte, np.where(tex[:, :, 0] < 0.21, 109, 192))
        save("colour_roughness", native)
    # Packed charts rotate independently. Texture V increases upward in Blender.
    dy, dx = np.gradient(resample(height))
    normal = np.stack([-dx, dy, np.ones_like(dx)], 2)
    normal /= np.linalg.norm(normal, axis=2, keepdims=True)
    save("normal", 127.5 * (1 + normal))
