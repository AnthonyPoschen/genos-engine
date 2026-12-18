"""Draw the selected faces with the same scale, camera and colors across poses."""

import numpy as np
from PIL import Image, ImageDraw, ImageFont

WIDTH, HEIGHT, PAD = 500, 356, 16
STRIDE = HEIGHT + 82
SCALE = 2
PANEL = np.array([WIDTH, HEIGHT]) * SCALE

# Each display range and count guide stays fixed even when every sample improves.
FIELDS = {
    "aspect": ("Aspect ratio", 1, 8, 5, ":1"),
    "corner_deg": ("Corner narrowing", 0, 70, 70, "°"),
    "bend_deg": ("Internal quad bend", 0, 60, 45, "°"),
    "stretch": ("Stretch", 1, 2.5, 2, "×"),
    "compression": ("Compression", 1, 4, 3, "×"),
    "twist_deg": ("Twist", 0, 45, 35, "°"),
    "fold_deg": ("Fold", 0, 120, 90, "°"),
    "shear_deg": ("Shear", 0, 80, 60, "°"),
    "area_loss": ("Area loss", 1, 3, 2, "×"),
    "area_gain": ("Area gain", 1, 3, 2, "×"),
    "crowding": ("Crowding", 1, 3, 2, "×"),
}
TOPOLOGY = ("aspect", "corner_deg", "bend_deg")
RAMP = np.array(
    [
        [0, 0, 6],
        [34, 12, 73],
        [85, 15, 108],
        [142, 35, 104],
        [196, 57, 80],
        [238, 100, 36],
        [251, 166, 9],
        [243, 222, 67],
        [255, 255, 181],
    ]
)


def _colors(fractions):
    x = np.nan_to_num(np.clip(fractions, 0, 1)) * (len(RAMP) - 1)
    return np.column_stack([np.interp(x, np.arange(len(row)), row) for row in RAMP.T]).astype("uint8")


def _project(poses, view):
    yaw, pitch = np.deg2rad(view)
    cy, sy = np.cos(yaw), np.sin(yaw)
    cp, sp = np.cos(pitch), np.sin(pitch)
    basis = np.array([[cy, 0, -sy], [sy * sp, -cp, cy * sp], [sy * cp, sp, cy * cp]])
    projected = [pose @ basis.T for pose in poses]
    extent = np.max([np.ptp(p[:, :2], axis=0) for p in projected], axis=0)
    scale = 0.94 / np.max(extent / PANEL)
    for points in projected:
        uv = points[:, :2]
        uv[:] = (uv - (uv.min(0) + uv.max(0)) * 0.5) * scale + PANEL / 2
    return projected


def _visible(projected, triangles, parents):
    """Resolve the nearest polygon at each pixel, even across crossing triangles."""
    width, height = PANEL
    uv, z = projected[:, :2], projected[:, 2]
    xy = uv[triangles]
    lo = np.floor(xy.min(1)).astype(int)
    sizes = np.ceil(xy.max(1)).astype(int) - lo
    a, b, c = xy.transpose(1, 0, 2)
    basis = np.stack([b - a, c - a], 2)
    valid = abs(np.linalg.det(basis)) > 1e-10
    inverse = np.zeros_like(basis)
    inverse[valid] = np.linalg.inv(basis[valid])
    counts = sizes.prod(1) * valid
    ends = counts.cumsum()
    nearest = np.full(width * height, -np.inf)
    faces = np.full(width * height, -1)
    # Limit the temporary arrays for long, narrow triangles and overlapping layers.
    batch = 250_000
    for start in range(0, ends[-1], batch):
        idx = np.arange(start, min(start + batch, ends[-1]))
        tri = np.searchsorted(ends, idx, side="right")
        offset = idx - ends[tri] + counts[tri]
        dy, dx = np.divmod(offset, sizes[tri, 0])
        pixel = lo[tri] + np.column_stack([dx, dy])
        bc = np.einsum("ijk,ik->ij", inverse[tri], pixel + 0.5 - a[tri])
        bary = np.column_stack([1 - bc.sum(1), bc])
        hit = bary.min(1) >= -1e-8
        ids = tri[hit]
        rays = pixel[hit] @ [1, width]
        depth = (z[triangles[ids]] * bary[hit]).sum(1)
        np.maximum.at(nearest, rays, depth)
        front = nearest[rays] == depth
        faces[rays[front]] = parents[ids[front]]
    if (faces < 0).all():
        raise ValueError("No visible faces. Try another --view YAW PITCH")
    faces = faces.reshape(height, width)
    wire = (np.diff(faces, axis=0, prepend=-1) != 0) | (np.diff(faces, axis=1, prepend=-1) != 0)
    return faces, wire


def _font(size, bold=False):
    try:
        weight = "Bold" if bold else "Regular"
        return ImageFont.truetype(f"LiberationSans-{weight}.ttf", size)
    except OSError:
        return ImageFont.load_default(size=size)


def _column(image, pos, title, name, values, visibility, limits, ids):
    x, y = pos
    label, low, high, guide, unit = FIELDS[name]
    cutoff = limits.get(name, guide)
    count = int(np.count_nonzero(values > cutoff)) if np.isfinite(values).any() else None
    colors = _colors((values - low) / (high - low))
    colors[~np.isfinite(values)] = [98, 110, 122]
    faces, wire = visibility
    tile = colors[faces]
    # Keep the heat visible even when a face is only one pixel wide.
    tile[wire] = tile[wire] * 0.45 + [43, 64, 82]
    tile[faces < 0] = [35, 45, 57]
    image.paste(Image.fromarray(tile).resize((WIDTH, HEIGHT), Image.Resampling.LANCZOS), (x, y + 32))
    draw = ImageDraw.Draw(image)
    heading = f"{title}   /   {label}"
    font = _font(18, True)
    if draw.textlength(heading, font=font) > 260:
        font = _font(15, True)
    draw.text((x, y), heading, font=font, fill="white")
    if name == "corner_deg":
        low, high = 90 - low, 90 - high
        desc = f"with a corner < {90 - cutoff:g}°"
    else:
        desc = f"above {cutoff:g}{unit}"
    gradient = _colors(np.linspace(0, 1, 112))
    image.paste(Image.fromarray(np.tile(gradient[None], (12, 1, 1))), (x + 312, y + 5))
    draw.text((x + 305, y + 11), f"{low:g}{unit}", anchor="rm", font=_font(15), fill="#d4dfef")
    draw.text((x + 431, y + 11), f"{high:g}{unit}", anchor="lm", font=_font(15), fill="#d4dfef")
    caption = y + HEIGHT + 39
    result = {"threshold": cutoff, "faces_above": count}
    if count is None:
        draw.text((x, caption), "No measurements", font=_font(16), fill="#bdcfe2")
        return result
    draw.text(
        (x, caption), f"{count:,} {'face' if count == 1 else 'faces'} {desc}", font=_font(16), fill="#e6eef8"
    )
    idx = np.nanargmax(values)
    peak = values[idx]
    visible = bool(np.any(faces == idx))
    result.update(face=int(ids[idx]), visible=visible)
    value = f"Min {90 - peak:.2f}°" if name == "corner_deg" else f"Max {peak:.2f}{unit}"
    value += f"   #{ids[idx]}" + ("" if visible else " hidden")
    draw.text((x + WIDTH, caption), value, anchor="ra", font=_font(16), fill="#bdcfe2")
    return result


def save_map(scan, posed, path, *, clip, time, metric, view, limits, peaks=None):
    """Write one image. Count and color a face by its worst triangle, including hidden faces."""
    poses = [scan.rest] if time is None else [scan.rest, posed]
    has_quads = len(scan.quads) > 0
    last = "twist_deg" if has_quads else "fold_deg"
    if metric not in (*TOPOLOGY, "stretch", "compression"):
        last = metric
    strain = ("stretch", "compression", last)
    rows = [("bind", TOPOLOGY if has_quads else strain)]
    if time is not None:
        if has_quads:
            rows.append(("posed", TOPOLOGY))
        rows.append(("posed", strain))
        if peaks is not None:
            rows.append(("clip", strain))
    image = Image.new("RGB", (WIDTH * 3 + 4 * PAD, 88 + STRIDE * len(rows)), "#141b24")
    draw = ImageDraw.Draw(image)
    subject = "Bind pose" if time is None else f"{clip}    /    {time:.6g} s"
    draw.text((PAD, 10), f"Mesh deformation    /    {subject}", font=_font(26, True), fill="white")
    note = (
        f"{len(scan.faces):,} faces    ·    Same face IDs and scale    ·    Counts include hidden faces"
        "    ·    Gray indicates unavailable measurements"
    )
    draw.text((PAD, 47), note, font=_font(17), fill="#c2d1e2")
    draw.text(
        (image.width - PAD, 47),
        f"Yaw {view[0]:g}°    Pitch {view[1]:g}°",
        anchor="ra",
        font=_font(17),
        fill="#c2d1e2",
    )
    ids = np.fromiter(scan.faces, dtype=int)
    parents = np.repeat(np.arange(len(ids)), [len(loop) - 2 for loop in scan.faces.values()])
    counts = {}
    views = [_visible(projection, scan.triangles, parents) for projection in _project(poses, view)]
    fields = {"bind": scan.fields(scan.rest), "clip": peaks}
    if time is not None:
        fields["posed"] = scan.fields(posed)
    for row, (key, names) in enumerate(rows):
        # Every face can peak at a different time. Show the combined values
        # on the bind surface so they cannot be mistaken for a single pose.
        visibility = views[1 if key == "posed" else 0]
        title = "Clip max on bind" if key == "clip" else key.capitalize()
        panels = counts.setdefault(key, {})
        for column, name in enumerate(names):
            values = np.full(len(scan.faces), np.nan)
            np.fmax.at(values, parents, fields[key][name])
            pos = (PAD + column * (WIDTH + PAD), 84 + row * STRIDE)
            panels[name] = _column(image, pos, title, name, values, visibility, limits, ids)
    path.parent.mkdir(parents=True, exist_ok=True)
    image.save(path)
    return {"path": str(path), "time": time, "peak": metric, "view": view, "counts": counts}
