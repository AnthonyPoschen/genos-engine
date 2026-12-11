#!/usr/bin/env python3
"""Measure an OCP-style camouflage and compare it with the reference photographs.

Usage (from the repository root):
  python3 -I tools/character/soldier_tex/camo_check.py fetch [--out DIR]
  python3 -I tools/character/soldier_tex/camo_check.py reference [--out DIR] [--write]
  python3 -I tools/character/soldier_tex/camo_check.py check SWATCH.png --px-per-cm N
          --colors FILE [--out DIR] [--name LABEL]

fetch      downloads the reference photographs named in camo_refs.json into
           DIR/refs (default ./genos-debug/soldier/camo). The photographs stay
           out of the repository.
reference  measures the reference patches: the palette (k-means in CIELAB on
           the patches, after the white balance to the backdrop), the coverage
           per colour, the blob sizes and the orientation. --write stores the
           numbers in camo_reference.json beside this script. It also writes
           crop thumbnails (256 px or less) to DIR/thumbs for review.
check      measures a flat swatch (sRGB PNG, vertical axis up, N pixels per
           centimetre on the cloth) and compares it with camo_reference.json.
           --colors is a JSON list of the swatch's flat colours (linear RGB, the
           recipe base_color and layer colours); each pixel takes the nearest.
           Prints PASS or FAIL per measure and exits 1 on any FAIL.

Measures (one per OCP colour name, the colours named in camo_refs.json):
  coverage     the share of the cloth, PASS within 5 percentage points.
  blob size    the area-weighted median of the equivalent diameter of the
               connected shapes (cm), for colours that cover 4 % or more in
               both; PASS within 40 %.
  orientation  over all the shape outlines, (Gx2 - Gy2) / (Gx2 + Gy2) of the
               class-boundary gradient: above 0 the shapes are tall (vertical),
               below 0 wide. PASS within 0.08.
"""
import json
import math
import os
import sys
import urllib.request

import numpy as np
from PIL import Image, ImageFilter
from scipy import ndimage

HERE = os.path.dirname(os.path.abspath(__file__))
REFS = os.path.join(HERE, "camo_refs.json")
STATS = os.path.join(HERE, "camo_reference.json")
COVER_TOL = 0.05
SIZE_TOL = 0.40
ORIENT_TOL = 0.08
SIZE_MIN_SHARE = 0.04
# The common sampling of every measure: the swatch is resampled to this.
PX_PER_CM = 7.8


def srgb_to_linear(c):
    c = c / 255.0
    return np.where(c <= 0.04045, c / 12.92, ((c + 0.055) / 1.055) ** 2.4)


def linear_to_lab(lin):
    m = np.array([[0.4124, 0.3576, 0.1805], [0.2126, 0.7152, 0.0722], [0.0193, 0.1192, 0.9505]])
    xyz = lin @ m.T / np.array([0.9505, 1.0, 1.089])
    f = np.where(xyz > 0.008856, np.cbrt(np.maximum(xyz, 0)), 7.787 * xyz + 16 / 116)
    return np.stack([116 * f[..., 1] - 16, 500 * (f[..., 0] - f[..., 1]), 200 * (f[..., 1] - f[..., 2])], -1)


def load_refs():
    with open(REFS) as f:
        return json.load(f)


def fetch(out):
    refs = load_refs()
    os.makedirs(os.path.join(out, "refs"), exist_ok=True)
    for src in refs["sources"]:
        path = os.path.join(out, "refs", src["file"])
        if os.path.exists(path):
            continue
        req = urllib.request.Request(src["download"], headers={"User-Agent": "genos-asset-research/1.0 (reference lookup)"})
        with urllib.request.urlopen(req, timeout=60) as r, open(path, "wb") as f:
            f.write(r.read())
        print("fetched", path)


def patch_pixels(out, src, box):
    im = Image.open(os.path.join(out, "refs", src["file"])).convert("RGB").crop(tuple(box))
    # A 3 px median removes the ripstop grid and the JPEG noise, not shapes.
    im = im.filter(ImageFilter.MedianFilter(3))
    lin = srgb_to_linear(np.asarray(im).astype(float))
    wb = src.get("white")
    if wb:
        lin = lin / srgb_to_linear(np.array(wb, dtype=float)) * src.get("white_albedo", 0.8)
    return im, lin


def mode_filter(cls, n):
    """3 x 3 majority: a lone pixel takes its neighbours' class."""
    counts = np.stack([ndimage.uniform_filter((cls == k).astype(float), 3, mode="nearest") for k in range(n)])
    return counts.argmax(0)


def granulometric_width(mask, px_per_cm):
    """The shape width (cm) at which an opening removes half of the colour's
    area. Thin bridges and broken outlines change it little, so a photo's
    noise and a clean print measure alike (a connected-region size does not)."""
    area = mask.sum()
    if area == 0:
        return 0.0
    cross = ndimage.generate_binary_structure(2, 1)
    # Mirror the patch at its border, so a shape cut by the crop keeps its width.
    pad = min(80, mask.shape[0] - 1, mask.shape[1] - 1)
    big = np.pad(mask, pad, mode="reflect")
    inner = (slice(pad, pad + mask.shape[0]), slice(pad, pad + mask.shape[1]))
    for r in range(1, 80):
        left = ndimage.binary_opening(big, structure=cross, iterations=r)[inner].sum()
        if left < 0.5 * area:
            # An opening of r steps keeps shapes about 2 r + 1 pixels wide.
            return float((2 * r + 1) / px_per_cm)
    return float(161 / px_per_cm)


def measure(cls, names, px_per_cm, lum):
    n = len(names)
    cls = mode_filter(cls, n)
    total = cls.size
    out = {"coverage": {}, "blob_cm": {}, "blobs_per_dm2": {}}
    for k, name in enumerate(names):
        mask = cls == k
        out["coverage"][name] = float(mask.sum() / total)
        lab, count = ndimage.label(mask, structure=np.ones((3, 3)))
        if count == 0:
            out["blob_cm"][name] = 0.0
            out["blobs_per_dm2"][name] = 0.0
            continue
        out["blob_cm"][name] = granulometric_width(mask, px_per_cm)
        areas = np.bincount(lab.ravel())[1:].astype(float)
        diam = 2 * np.sqrt(areas / math.pi) / px_per_cm
        big = (diam >= 0.4).sum()
        out["blobs_per_dm2"][name] = float(big / (total / px_per_cm**2 / 100))
    # The gradient of the class map drawn in the palette's lightness, blurred
    # 0.25 cm so pixel noise (which has no direction) weighs little.
    img = ndimage.gaussian_filter(np.asarray(lum, dtype=float)[cls], 0.25 * px_per_cm)
    gx = (ndimage.sobel(img, axis=1) ** 2).sum()
    gy = (ndimage.sobel(img, axis=0) ** 2).sum()
    # gx is the change along x: vertical edges, which tall shapes have more of.
    out["orientation"] = float((gx - gy) / max(gx + gy, 1e-9))
    return out


def classify(lab, centres, weight=(0.7, 1.0, 1.0)):
    w = np.array(weight)
    d = (((lab[..., None, :] - centres[None, None, :, :]) * w) ** 2).sum(-1)
    return d.argmin(-1)


def merge(stats, weights):
    out = {"coverage": {}, "blob_cm": {}, "blobs_per_dm2": {}, "orientation": 0.0}
    wsum = sum(weights)
    for key in ("coverage", "blob_cm", "blobs_per_dm2"):
        for name in stats[0][key]:
            out[key][name] = sum(s[key][name] * w for s, w in zip(stats, weights)) / wsum
    out["orientation"] = sum(s["orientation"] * w for s, w in zip(stats, weights)) / wsum
    return out


def reference(out, write):
    refs = load_refs()
    names = [c["name"] for c in refs["colors"]]
    by_file = {s["id"]: s for s in refs["sources"]}
    os.makedirs(os.path.join(out, "thumbs"), exist_ok=True)
    # The palette is sampled by hand from k-means clusters (see palette_note).
    palette = np.array([c["lab"] for c in refs["colors"]], dtype=float)
    stats, cover_stats, w_size, w_cover = [], [], [], []
    for p in refs["patches"]:
        src = by_file[p["source"]]
        im, lin = patch_pixels(out, src, p["box"])
        lab = linear_to_lab(lin)
        if p.get("exposure_match"):
            lab[..., 0] += float(np.median(palette[:, 0]) - np.median(lab[..., 0]))
        cls = classify(lab, palette)
        s = measure(cls, names, p.get("px_per_cm", PX_PER_CM), palette[:, 0])
        p_id = f"{p['source']}:{','.join(map(str, p['box']))}"
        print(f"{p_id:34s} " + " ".join(f"{n[:6]}={s['coverage'][n]*100:4.1f}" for n in names) + f"  orient {s['orientation']:+.3f}")
        if p.get("weight", 1.0) > 0:
            cover_stats.append(s)
            w_cover.append(p.get("weight", 1.0))
        if p.get("scale_known"):
            stats.append(s)
            w_size.append(p.get("weight", 1.0))
        # The crop beside its class map, for review (256 px or less).
        pal_rgb = linear_to_srgb8(lab_to_linear(palette)).astype(np.uint8)
        pair = Image.new("RGB", (im.width * 2, im.height))
        pair.paste(im, (0, 0))
        pair.paste(Image.fromarray(pal_rgb[mode_filter(cls, len(names))]), (im.width, 0))
        pair.thumbnail((256, 256))
        pair.save(os.path.join(out, "thumbs", f"{p['source']}_{p['box'][0]}_{p['box'][1]}.png"))
    cov = merge(cover_stats, w_cover)
    shape = merge(stats, w_size)
    lin_pal = lab_to_linear(palette)
    result = {
        "note": "Measured by camo_check.py reference from the patches in camo_refs.json. Colours are linear albedo after the white balance to the backdrop (white_albedo).",
        "colors": [{"name": n, "lab": [round(v, 1) for v in palette[i]], "linear": [round(v, 4) for v in lin_pal[i]], "srgb": [int(round(v)) for v in linear_to_srgb8(lin_pal[i])]} for i, n in enumerate(names)],
        "coverage": {n: round(cov["coverage"][n], 4) for n in names},
        "coverage_spread": {n: round(float(np.std([s["coverage"][n] for s in cover_stats])), 4) for n in names},
        "blob_cm": {n: round(shape["blob_cm"][n], 2) for n in names},
        "blobs_per_dm2": {n: round(shape["blobs_per_dm2"][n], 1) for n in names},
        "orientation": round(shape["orientation"], 3),
        "orientation_spread": round(float(np.std([s["orientation"] for s in stats])), 3),
        "px_per_cm": PX_PER_CM,
    }
    print(json.dumps({k: v for k, v in result.items() if k not in ("note", "colors")}))
    if write:
        with open(STATS, "w") as f:
            json.dump(result, f, indent=1)
            f.write("\n")
        print("wrote", STATS)


def lab_to_linear(lab):
    lab = np.asarray(lab, dtype=float)
    fy = (lab[..., 0] + 16) / 116
    fx = fy + lab[..., 1] / 500
    fz = fy - lab[..., 2] / 200
    inv = lambda t: np.where(t**3 > 0.008856, t**3, (t - 16 / 116) / 7.787)
    xyz = np.stack([inv(fx) * 0.9505, inv(fy), inv(fz) * 1.089], -1)
    m = np.array([[3.2406, -1.5372, -0.4986], [-0.9689, 1.8758, 0.0415], [0.0557, -0.2040, 1.0570]])
    return np.clip(xyz @ m.T, 0, 1)


def linear_to_srgb8(lin):
    lin = np.clip(np.asarray(lin, dtype=float), 0, 1)
    return 255 * np.where(lin <= 0.0031308, lin * 12.92, 1.055 * lin ** (1 / 2.4) - 0.055)


def check(swatch, px_per_cm, colors_file, out, label):
    with open(STATS) as f:
        ref = json.load(f)
    names = [c["name"] for c in ref["colors"]]
    pal_lab = np.array([c["lab"] for c in ref["colors"]])
    with open(colors_file) as f:
        flat = np.array(json.load(f), dtype=float)
    im = Image.open(swatch).convert("RGB")
    k = PX_PER_CM / px_per_cm
    im = im.resize((max(8, round(im.width * k)), max(8, round(im.height * k))), Image.BOX)
    lab = linear_to_lab(srgb_to_linear(np.asarray(im).astype(float)))
    flat_lab = linear_to_lab(flat)
    # Each pixel takes the nearest flat colour; each flat colour takes the
    # nearest reference name (after one exposure shift for the whole palette).
    pix = classify(lab, flat_lab, (1.0, 1.0, 1.0))
    shift = float(np.median(pal_lab[:, 0]) - np.median(flat_lab[:, 0]))
    shifted = flat_lab + np.array([shift, 0, 0])
    to_name = classify(shifted[None, :, :], pal_lab)[0]
    cls = to_name[pix]
    s = measure(cls, names, PX_PER_CM, pal_lab[:, 0])
    fails = 0
    lines = []
    for i, n in enumerate(names):
        d = s["coverage"][n] - ref["coverage"][n]
        ok = abs(d) <= COVER_TOL
        fails += not ok
        lines.append(f"coverage {n:11s} {s['coverage'][n]*100:5.1f}% ref {ref['coverage'][n]*100:5.1f}%  {'PASS' if ok else 'FAIL'}")
    for n in names:
        if ref["coverage"][n] < SIZE_MIN_SHARE or s["coverage"][n] < SIZE_MIN_SHARE:
            continue
        r = s["blob_cm"][n] / max(ref["blob_cm"][n], 1e-6)
        ok = abs(r - 1) <= SIZE_TOL
        fails += not ok
        lines.append(f"blob size {n:10s} {s['blob_cm'][n]:5.2f} cm ref {ref['blob_cm'][n]:5.2f} cm (x{r:.2f})  {'PASS' if ok else 'FAIL'}")
    d = s["orientation"] - ref["orientation"]
    ok = abs(d) <= ORIENT_TOL
    fails += not ok
    lines.append(f"orientation {s['orientation']:+.3f} ref {ref['orientation']:+.3f}  {'PASS' if ok else 'FAIL'}")
    for j, c in enumerate(flat_lab):
        n = names[to_name[j]]
        de = float(np.linalg.norm(shifted[j] - pal_lab[to_name[j]]))
        lines.append(f"colour {j} -> {n:11s} dE76 {de:5.1f} (exposure shift {shift:+.1f} L)")
    verdict = "PASS" if fails == 0 else "FAIL"
    lines.append(f"{label}: {verdict} ({fails} failed)")
    print("\n".join(lines))
    os.makedirs(out, exist_ok=True)
    with open(os.path.join(out, f"check_{label}.json"), "w") as f:
        json.dump({"swatch": swatch, "measured": s, "verdict": verdict, "lines": lines}, f, indent=1)
    # The class map, for review.
    pal_rgb = np.array([c["srgb"] for c in ref["colors"]], dtype=np.uint8)
    Image.fromarray(pal_rgb[mode_filter(cls, len(names))]).save(os.path.join(out, f"classes_{label}.png"))
    return fails == 0


def main(argv):
    if not argv or argv[0] in ("-h", "--help"):
        print(__doc__)
        return 0
    cmd, rest = argv[0], argv[1:]
    opts = {"--out": "genos-debug/soldier/camo"}
    pos = []
    i = 0
    while i < len(rest):
        a = rest[i]
        if a in ("--out", "--px-per-cm", "--colors", "--name"):
            opts[a] = rest[i + 1]
            i += 2
        elif a == "--write":
            opts[a] = True
            i += 1
        else:
            pos.append(a)
            i += 1
    if cmd == "fetch":
        fetch(opts["--out"])
    elif cmd == "reference":
        reference(opts["--out"], opts.get("--write", False))
    elif cmd == "check":
        if not pos or "--px-per-cm" not in opts or "--colors" not in opts:
            print("check needs SWATCH.png, --px-per-cm and --colors", file=sys.stderr)
            return 2
        name = opts.get("--name", os.path.splitext(os.path.basename(pos[0]))[0])
        return 0 if check(pos[0], float(opts["--px-per-cm"]), opts["--colors"], opts["--out"], name) else 1
    else:
        print(f"unknown command {cmd}; run with --help", file=sys.stderr)
        return 2
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
