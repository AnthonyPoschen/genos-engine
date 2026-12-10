"""mag_ref_check.py NAME MASTER.json: the magazine master's side-panel detail
against its reference photographs. NAME is mag_stanag_30 or mag_pmag_40;
MASTER is the master document (before subdivision) built from
`m4_attach.py NAME hi`.

Positions are fractions of the side panel's width (front edge 0, rear edge 1)
at three heights down the visible panel (15, 50 and 85 % from the magwell's
mouth to the floor plate), on the left side (+x).

mag_stanag_30 (USGI aluminium 30-round; references/usgi_30rd_left_side.jpg,
references/usgi_30rd_epm_three_quarter.jpg): two ribs pressed out of each
side panel, running the length of the body and following its curve. Measured
on the left-side photograph: rib centres at 0.33 and 0.61 of the width at the
top, 0.37 and 0.67 at the bottom; tolerance 0.05. Each rib covers at least
80 % of the visible panel.

mag_pmag_40 (polymer, PMAG style; references/pmag_cereghino_2000.jpg): a
round-count window near the rear edge (centre 0.83), square panels down the
middle (centre 0.52, at least 3), and grip bars along the front edge (centre
0.13, at least 5); tolerance 0.06.

Prints PASS or FAIL per feature; exits 1 on any FAIL.
"""
import json
import sys

import numpy as np

sys.path.insert(0, __import__("os").path.dirname(__file__))
from wkit import Y  # noqa: E402

name, path = sys.argv[1], sys.argv[2]
m = json.load(open(path))["mesh"]
V = {int(i): np.array([x, y, z]) for i, x, y, z in m["vertices"]}
F = [[int(c) for c in cs] for _, cs in m["faces"]]
parts = {p["name"]: set(p["vertices"]) for p in m["parts"]}
fails = []


def tris_of(names):
    keep = set()
    for n in names:
        keep |= parts[n]
    out = []
    for cs in F:
        if all(c in keep for c in cs):
            for k in range(1, len(cs) - 1):
                out.append((V[cs[0]], V[cs[k]], V[cs[k + 1]]))
    return out


def z_span(tris, y, xmin):
    """The z range where the triangles (on the +x side) cross height y."""
    zs = []
    for a, b, c in tris:
        if min(a[0], b[0], c[0]) < xmin:
            continue
        for p, q in ((a, b), (b, c), (c, a)):
            if (p[1] - y) * (q[1] - y) <= 0 and p[1] != q[1]:
                t = (y - p[1]) / (q[1] - p[1])
                zs.append(p[2] + t * (q[2] - p[2]))
    return (min(zs), max(zs)) if zs else None


def report(label, ok, text):
    print("%-4s %s %s: %s" % ("PASS" if ok else "FAIL", name, label, text))
    if not ok:
        fails.append(label)


body = tris_of(["mag_body"])
xcap = max(V[i][0] for i in parts["mag_body"]) - 0.0002  # the left cap
floor = min(V[i][1] for i in parts["mag_floorplate"]) if "mag_floorplate" in parts else min(V[i][1] for i in parts["mag_body"])
top = Y(222) - 0.0129
bot = floor + 0.006
heights = [top + (bot - top) * t for t in (0.15, 0.5, 0.85)]


def fractions(feature_parts):
    """Each feature part's centre as a fraction of the panel width at each height (None where absent)."""
    out = {}
    for n in feature_parts:
        tri = tris_of([n])
        row = []
        for y in heights:
            span = z_span(body, y, xcap)
            f = z_span(tri, y, xcap)
            row.append(None if not (span and f) else (span[1] - (f[0] + f[1]) / 2) / (span[1] - span[0]))
        out[n] = row
    return out


def side(prefix):
    return sorted(n for n in parts if n.startswith(prefix) and "_-1_" not in n and not n.endswith("_-1"))


if name == "mag_stanag_30":
    ribs = fractions(side("mag_rib_"))
    report("rib count", len(ribs) == 2, "%d ribs on the left panel (reference 2)" % len(ribs))
    want = [(0.33, 0.37), (0.61, 0.67)]
    got = sorted(ribs.values(), key=lambda r: next((v for v in r if v is not None), 9))
    for k, (f0, f1) in enumerate(want):
        row = got[k] if k < len(got) else [None] * 3
        exp = [f0 + (f1 - f0) * t for t in (0.15, 0.5, 0.85)]
        ok = all(v is not None and abs(v - e) <= 0.05 for v, e in zip(row, exp))
        report("rib %d" % (k + 1), ok, "centres %s of the width (reference %s)" % (["-" if v is None else "%.2f" % v for v in row], ["%.2f" % e for e in exp]))
else:
    win = fractions(side("mag_window"))
    ok = bool(win) and all(v is not None and abs(v - 0.83) <= 0.06 for v in list(win.values())[0][:2])
    report("window", ok, "%s (reference 0.83 at the top and middle)" % ({k: ["-" if v is None else "%.2f" % v for v in r] for k, r in win.items()} or "none"))
    panels = fractions(side("mag_panel_"))
    cen = [v for r in panels.values() for v in r if v is not None]
    report("panels", len(panels) >= 3 and cen and all(abs(v - 0.52) <= 0.06 for v in cen), "%d panels, centres %s (reference >= 3 at 0.52)" % (len(panels), ["%.2f" % v for v in cen]))
    bars = fractions(side("mag_bar_"))
    cen = [v for r in bars.values() for v in r if v is not None]
    report("bars", len(bars) >= 5 and cen and all(abs(v - 0.13) <= 0.06 for v in cen), "%d bars, centres %s (reference >= 5 at 0.13)" % (len(bars), ["%.2f" % v for v in cen]))
print("FAIL" if fails else "PASS")
sys.exit(1 if fails else 0)
