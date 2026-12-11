"""fit_check.py [--docs DIR] [--break WHAT]: the AK's fit gates on the game
meshes (installed, or DIR/<name>.json with the body at DIR/ak_rifle.json).

  proportions  overall length, barrel, sight radius and the magazine's
               curve against the published values and the photo (DIMENSIONS.md)
  controls     the safety lever and the charging handle on the right (-x),
               the magazine catch behind the magazine
  seat         every magazine's body top at the receiver's bottom line (one
               depth), its rear lug at the catch, its lips under the bolt
  contact      every option on its mount (1 mm): stock on the receiver's
               rear, handguard on the receiver's front, the leaf on its base,
               the muzzle devices on the thread, the optic's jaws on the rail
  clear        the optic over the dust cover and the rear sight; every option
               pair of different slots apart
  sights       the iron line (notch to post) parallel to the bore within
               3 mrad; the optic's line parallel (by construction) and over
               the cover

--break WHAT moves one thing to show that its gate fails: seat (the 40-round
magazine 4 mm low), contact (the stock 5 mm back), selector (the lever on the
left), sight (the post 3 mm higher)."""
import json
import os
import sys

import numpy as np

here = os.path.dirname(os.path.abspath(__file__))
root = os.path.abspath(os.path.join(here, "../../../.."))
args = sys.argv[1:]
docs = args[args.index("--docs") + 1] if "--docs" in args else None
brk = args[args.index("--break") + 1] if "--break" in args else None


def path_of(name):
    if docs:
        return os.path.join(docs, name + ".json")
    return os.path.join(root, "assets/meshes/ak_rifle.json" if name == "ak_rifle" else "assets/meshes/ak/%s.json" % name)


def load(name):
    p = path_of(name)
    if not os.path.exists(p):
        return None
    d = json.load(open(p))
    mesh = d["mesh"]
    V = {v[0]: np.array(v[1:4]) for v in mesh["vertices"]}
    parts = {}
    for p_ in mesh["parts"]:
        parts[p_["name"]] = (p_.get("parent"), np.array([V[i] for i in p_["vertices"] if i in V]).reshape(-1, 3))
    socks = {s["name"]: np.array(s["position"]) for s in d.get("sockets", [])}
    return parts, socks


def fam(parts, name):
    out = [name]
    for n, (par, _) in parts.items():
        if par == name:
            out += fam(parts, n)
    return out


def pts(parts, names):
    arr = [parts[n][1] for n in names if n in parts and len(parts[n][1])]
    return np.concatenate(arr) if arr else np.zeros((0, 3))


body, bsock = load("ak_rifle")
results = []


def check(name, ok, detail):
    results.append(ok)
    print("%s %-12s %s" % ("PASS" if ok else "FAIL", name, detail))


OPTS = {"stock": ["stock_laminated", "stock_plain", "stock_underfolder"], "handguard": ["handguard_laminated", "handguard_plain"],
        "rear_sight": ["rear_sight"], "magazine": ["mag_steel_30", "mag_bakelite_30", "mag_rpk_40"], "muzzle": ["muzzle_brake", "muzzle_thread_protector"],
        "optic": ["optic_pso1"]}
placed = {}
for slot, names in OPTS.items():
    for n in names:
        got = load(n)
        if got is None:
            continue
        parts, socks = got
        at = bsock.get(slot, np.zeros(3))
        allp = pts(parts, list(parts))
        shift = at.copy()
        if brk == "seat" and n == "mag_rpk_40":
            shift = shift + np.array([0, -0.004, 0])
        if brk == "contact" and n == "stock_laminated":
            shift = shift + np.array([0, 0, -0.005])
        placed[n] = (slot, {k: (v[0], v[1] + shift) for k, v in parts.items()}, {k: v + shift for k, v in socks.items()})
B = {k: v[1] for k, v in body.items()}
if brk == "selector":
    for n in fam(body, "selector_lever"):
        B[n] = B[n] * np.array([-1, 1, 1])
if brk == "sight":
    B["front_sight_post"] = B["front_sight_post"] + np.array([0, 0.003, 0])

# ---- proportions -----------------------------------------------------------------------------------------
stock = placed["stock_laminated"][1]
butt = min(p[1][:, 2].min() for p in stock.values() if len(p[1]))
brake = placed["muzzle_brake"][1]
front = max(p[1][:, 2].max() for p in brake.values() if len(p[1]))
oal = (front - butt) * 1000
check("proportions", abs(oal - 880) <= 8.8, "overall length %.1f mm (published 880, 1 %%)" % oal)
crown = B["barrel"][:, 2].max()
face = B["bolt_face"][:, 2].min()
bl = (crown - face) * 1000
check("proportions", abs(bl - 415) <= 8.3, "barrel, bolt face to crown %.1f mm (published 415, 2 %%)" % bl)
post = B["front_sight_post"]
post_tip = post[post[:, 1].argmax()]
line = placed["rear_sight"][2]["sight_line"]
sr = (post_tip[2] - line[2]) * 1000
check("proportions", abs(sr - 378) <= 7.6, "sight radius %.1f mm (published 378, 2 %%; photo 374)" % sr)
mag = placed["mag_steel_30"][1]
mb = mag["mag_body"][1]
drop = (bsock["magazine"][1] - mb[:, 1].min()) * 1000
check("proportions", abs(drop - 168) <= 6, "30-round drop below the receiver %.1f mm (photo 168)" % drop)
# The curve: the body's lowest point lies forward of its top by the photo's 105 mm (back top 146.7 to floor 251).
lowest = mb[mb[:, 1].argmin()]
reach = (lowest[2] - bsock["magazine"][2]) * 1000
check("proportions", abs(reach - 104.5) <= 8, "30-round curve: floor plate's back %.1f mm forward of the body's back top (photo 104.5)" % reach)

# ---- controls ---------------------------------------------------------------------------------------------
sel = pts({k: (None, v) for k, v in B.items()}, fam(body, "selector_lever"))
check("controls", sel[:, 0].mean() < -0.0155, "safety lever at x %.1f mm (right side is -x; receiver face -15.5)" % (sel[:, 0].mean() * 1000))
knob = B["charging_handle"]
check("controls", knob[:, 0].min() < -0.03, "charging handle knob out to x %.1f mm on the right" % (knob[:, 0].min() * 1000))
catch = B["mag_catch"]
check("controls", catch[:, 2].max() <= bsock["magazine"][2] + 0.0005, "magazine catch behind the magazine's back (catch front %.1f, seat %.1f mm)" % (catch[:, 2].max() * 1000, bsock["magazine"][2] * 1000))

# ---- seat ------------------------------------------------------------------------------------------------------
tops, lugs = [], []
for n in OPTS["magazine"]:
    if n not in placed:
        continue
    parts = placed[n][1]
    body_top = parts["mag_body"][1][:, 1].max()
    lug = parts["mag_rear_lug"][1]
    tops.append((n, body_top * 1000))
    lugs.append((n, lug[:, 2].mean() * 1000, lug[:, 1].mean() * 1000))
    lips = parts["mag_feed_lips"][1][:, 1].max()
    bolt_bottom = (B["bolt"][:, 1].min())
    check("seat", lips < bolt_bottom - 0.001, "%s lips top %.1f mm under the bolt (%.1f)" % (n, lips * 1000, bolt_bottom * 1000))
spread = max(t for _, t in tops) - min(t for _, t in tops)
check("seat", spread <= 0.2 and abs(tops[0][1] - bsock["magazine"][1] * 1000) <= 0.3, "body tops %s mm at the receiver line %.1f (one depth, spread %.2f)" % (
    ", ".join("%s %.1f" % t for t in tops), bsock["magazine"][1] * 1000, spread))
lspread = max(abs(a[1] - lugs[0][1]) + abs(a[2] - lugs[0][2]) for a in lugs)
check("seat", lspread <= 0.2 and abs(lugs[0][1] - catch[:, 2].max() * 1000) <= 8.0, "rear lugs at the catch: %s (catch front z %.1f)" % (
    ", ".join("%s z %.1f y %.1f" % l for l in lugs), catch[:, 2].max() * 1000))

# ---- contact -----------------------------------------------------------------------------------------------------


def tris_of(name, which):
    """The triangles of part `name` of the body (which None) or of option `which`, placed."""
    path = path_of("ak_rifle" if which is None else which)
    d = json.load(open(path))["mesh"]
    V = {v[0]: np.array(v[1:4]) for v in d["vertices"]}
    shift = np.zeros(3) if which is None else placed[which][1][name][1].mean(0) - np.array([V[i] for i in next(q for q in d["parts"] if q["name"] == name)["vertices"]]).mean(0)
    members = set(next(q for q in d["parts"] if q["name"] == name)["vertices"])
    out = []
    for _, ids in d["faces"]:
        if all(i in members for i in ids):
            P = [V[i] + shift for i in ids]
            for k in range(1, len(P) - 1):
                out.append((P[0], P[k], P[k + 1]))
    return out


def point_tri(p, a, b, c):
    """Distances from points p (n x 3) to triangle abc."""
    ab, ac, ap = b - a, c - a, p - a
    n = np.cross(ab, ac)
    nn = n @ n
    if nn < 1e-18:
        return np.full(len(p), np.inf)
    t = (ap @ n) / nn
    q = p - np.outer(t, n)
    # barycentric of the projection
    v0, v1, v2 = ab, ac, q - a
    d00, d01, d11 = v0 @ v0, v0 @ v1, v1 @ v1
    d20, d21 = v2 @ v0, v2 @ v1
    den = d00 * d11 - d01 * d01
    v = (d11 * d20 - d01 * d21) / den
    w = (d00 * d21 - d01 * d20) / den
    inside = (v >= 0) & (w >= 0) & (v + w <= 1)
    dist = np.where(inside, np.abs(t) * np.sqrt(nn), np.inf)

    def seg(x, y):
        e = y - x
        u = np.clip(((p - x) @ e) / (e @ e), 0, 1)
        return np.linalg.norm(p - (x + np.outer(u, e)), axis=1)
    return np.minimum(dist, np.minimum(seg(a, b), np.minimum(seg(b, c), seg(c, a))))


def gap(a, b_tris):
    """Least distance (mm) from the points a to the triangles."""
    best = np.inf
    lo = np.min([np.min(t, axis=0) for t in b_tris], axis=0) - 0.005
    hi = np.max([np.max(t, axis=0) for t in b_tris], axis=0) + 0.005
    a = a[((a > lo) & (a < hi)).all(1)]
    if len(a) == 0:
        return np.inf
    for t in b_tris:
        best = min(best, point_tri(a, *t).min())
    return best * 1000


def body_tris(names):
    out = []
    for n in names:
        if n in B:
            out += tris_of(n, None)
    return out


rec = body_tris(["receiver", "rear_trunnion", "receiver_wall_low", "receiver_wall_rear", "dust_cover_rear"])
for n in OPTS["stock"]:
    if n in placed:
        p = pts({k: (None, v[1]) for k, v in placed[n][1].items()}, list(placed[n][1]))
        check("contact", gap(p, rec) <= 1.0, "%s on the receiver's rear: %.2f mm" % (n, gap(p, rec)))
front = body_tris(["front_trunnion", "receiver", "receiver_wall_front", "rear_sight_block", "lower_handguard_retainer", "handguard_retainer", "gas_tube"])
for n in OPTS["handguard"]:
    if n in placed:
        p = pts({k: (None, v[1]) for k, v in placed[n][1].items()}, list(placed[n][1]))
        check("contact", gap(p, front) <= 1.0, "%s on the receiver and its retainers: %.2f mm" % (n, gap(p, front)))
leaf = pts({k: (None, v[1]) for k, v in placed["rear_sight"][1].items()}, list(placed["rear_sight"][1]))
block = body_tris(["rear_sight_block"])
check("contact", gap(leaf, block) <= 1.0, "rear sight leaf on its base: %.2f mm" % gap(leaf, block))
for n in OPTS["muzzle"]:
    if n in placed:
        p = pts({k: (None, v[1]) for k, v in placed[n][1].items()}, list(placed[n][1]))
        bt = body_tris(["barrel"])
        check("contact", gap(p, bt) <= 1.0, "%s on the barrel's thread: %.2f mm" % (n, gap(p, bt)))
if "optic_pso1" in placed:
    jaws = placed["optic_pso1"][1]
    j = pts({k: (None, v[1]) for k, v in jaws.items()}, ["pso_mount", "pso_mount_jaw"])
    rail = body_tris(["side_rail"])
    check("contact", gap(j, rail) <= 1.0, "optic mount on the side rail: %.2f mm" % gap(j, rail))
    scope = pts({k: (None, v[1]) for k, v in jaws.items()}, fam({k: (v[0], v[1]) for k, v in jaws.items()}, "pso_body"))
    over = pts({k: (None, v) for k, v in B.items()}, ["dust_cover", "rear_sight_block"])
    over = np.concatenate([over, leaf])
    zr = (scope[:, 2].min(), scope[:, 2].max())
    below = over[(over[:, 2] >= zr[0]) & (over[:, 2] <= zr[1])]
    clear = (scope[:, 1].min() - below[:, 1].max()) * 1000
    check("clear", clear >= 2.0, "optic %.1f mm over the cover, the rear sight base and the leaf" % clear)
    sl = placed["optic_pso1"][2]["sight_line"]
    check("sights", sl[1] > below[:, 1].max() + 0.01, "optic line %.1f mm over the bore, %.1f mm over the leaf" % (sl[1] * 1000, (sl[1] - below[:, 1].max()) * 1000))

# ---- iron line ------------------------------------------------------------------------------------------------------
mrad = (post_tip[1] - line[1]) / (post_tip[2] - line[2]) * 1000
check("sights", abs(mrad) <= 3.0, "iron line notch y %.1f to post tip y %.1f: %.2f mrad from the bore's direction" % (line[1] * 1000, post_tip[1] * 1000, mrad))

# ---- options apart: no part of one option inside a part's box of another slot's option ----------------
worst = None
names = [n for n in placed]
for i, a in enumerate(names):
    for b in names[i + 1:]:
        if placed[a][0] == placed[b][0]:
            continue
        for pa_name, (_, pa) in placed[a][1].items():
            for pb_name, (_, pb) in placed[b][1].items():
                if len(pa) == 0 or len(pb) == 0:
                    continue
                lo, hi = np.maximum(pa.min(0), pb.min(0)) + 0.0002, np.minimum(pa.max(0), pb.max(0)) - 0.0002
                if (hi > lo).all():
                    inside = ((pa > lo) & (pa < hi)).all(1).sum() + ((pb > lo) & (pb < hi)).all(1).sum()
                    if inside and (worst is None or inside > worst[2]):
                        worst = ("%s:%s" % (a, pa_name), "%s:%s" % (b, pb_name), int(inside))
check("clear", worst is None, "option parts of different slots: %s" % ("none shares a box" if worst is None else "%s x %s share a box holding %d vertices" % worst))
print("ALL PASS" if all(results) else "SOME FAIL")
sys.exit(0 if all(results) else 1)
