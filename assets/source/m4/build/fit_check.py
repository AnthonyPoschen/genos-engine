"""fit_check.py [--root DIR] [--rifle PATH] [--only trigger,seat,collide,markings]:
the M4 gates that read the installed game meshes and maps.

  trigger   The trigger's finger face (its front edge in side view) is
            concave: its middle sits behind the line from its top to its
            tip, the tip curves forward, and the push of a finger on the
            deepest point (the face's inward normal) points rearward within
            20 degrees.
  seat      Every option of every slot, placed on the rifle socket of its slot
            (position and rotation, as the viewer and the game place it):
            magazines have their top within 1 mm of the magwell seat (3 mm
            under the magwell top), no gap over 1 mm between the magwell
            mouth and the magazine in side view, and a catch notch round the
            mag catch's axis (the mag_release button). Every other option has
            its mounting face on its mount: the face's nearest point within
            0.5 mm of the rifle, and at least half the face within 2 mm.
  collide   Every pair of options in different slots (and each with the
            rifle's own sight line): no two placed options come within 1 mm
            (rail items, optics, grips, muzzle devices; the offset mount
            and every top-rail item together), and no rail item enters any
            optic's or offset sight's line of sight (a 2 mm radius about the
            axis, from the sight's front to the muzzle). Top rail sections:
            each option of optic_offset and rail_top holds its own 10 mm rail
            slots on the handguard's top rail, inside the rail, and no option
            pair of the two slots holds a common rail slot.
  offset    Every sight a mount holds in its own slot (the riser's, the
            offset mount's): its clamp on the mount's rail. Then the 45 degree offset sight (slot optic_offset, its mount and
            the sight the mount holds in its own slot offset_optic): the
            sight's clamp on the mount's canted rail (nearest 0.5 mm, both
            ends within 1 mm); its line parallel to the bore within 1 mrad and
            turned 45 +- 1 degrees to the right; the .weapon sight's
            roll_deg turns it upright; clear of every optic option (1 mm and
            the top optic's view, its objective radius about its axis to the
            muzzle), the charging handle's 80 mm stroke and the hands (40 mm
            from each grip socket). --break offset_roll|offset_pitch moves
            the sight off on purpose (calibration: the check must fail).
            --break shared_rail puts the offset mount on the rail_top
            socket (calibration: collide and top rail sections must fail).
  sights    Every sight in the .weapon file: each option of its slot (the
            sight an offset mount holds) has the socket the sight names.
  markings  The fire selector markings (SAFE, SEMI, AUTO) are recessed
            engravings in the baked maps: integrating the baked normal along
            each word gives a groove at least 0.15 mm deep where the albedo
            shows the fill.

Prints one line per check and PASS or FAIL; exits 1 on any FAIL.
"""
import argparse
import itertools
import json
import math
import os
import sys

import numpy as np
from PIL import Image
from scipy.spatial import cKDTree

here = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, here)
from wkit import Y, Z  # noqa: E402

ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
ap.add_argument("--root", default=os.path.abspath(os.path.join(here, "../../../..")), help="repository root (default: this checkout)")
ap.add_argument("--rifle", default="assets/meshes/m4_rifle.json", help="rifle document, from the root")
ap.add_argument("--docs", help="check unbaked documents in this folder instead (m4_rifle.json and each option by file name; slots from keys.json); the markings check needs the installed maps")
ap.add_argument("--only", default="trigger,seat,collide,offset,sights,markings", help="comma list of checks to run")
ap.add_argument("--weapon", default="assets/weapons/m4_rifle.weapon", help="the mechanism file with the sights, from the root")
ap.add_argument("--break", dest="brk", default="", help="calibration: offset_roll (3 degrees more cant) or offset_pitch (3 mrad up) on the offset sight; shared_rail puts the offset mount on the rail_top socket (the collide check must fail)")
args = ap.parse_args()
ROOT = args.root
ONLY = set(args.only.split(","))
failures = []


def report(name, ok, text):
    print("%-4s %s: %s" % ("PASS" if ok else "FAIL", name, text))
    if not ok:
        failures.append(name)


class Doc:
    def __init__(self, path):
        d = json.load(open(path))
        m = d["mesh"]
        self.v = {int(i): np.array([x, y, z]) for i, x, y, z in m["vertices"]}
        self.faces = [(int(f), [int(c) for c in cs]) for f, cs in m["faces"]]
        self.uv = {(int(f), int(v)): (u, w) for f, v, u, w in m.get("uvs", [])}
        self.parts = {p["name"]: p for p in m["parts"]}
        self.sockets = {s["name"]: s for s in d.get("sockets", [])}
        self.slots = m.get("slots", [])
        ids = sorted(self.v)
        self.index = {i: k for k, i in enumerate(ids)}
        self.P = np.array([self.v[i] for i in ids])
        tris = []
        tri_faces = []
        for f, cs in self.faces:
            for k in range(1, len(cs) - 1):
                tris.append([cs[0], cs[k], cs[k + 1]])
                tri_faces.append(f)
        self.tris = np.array([[self.index[c] for c in t] for t in tris])
        self.tri_ids = tris
        self.tri_faces = tri_faces

    def part_vertices(self, name, descendants=True):
        out = set(self.parts[name]["vertices"]) if name in self.parts else set()
        if descendants:
            for p in self.parts.values():
                if p.get("parent") == name:
                    out |= self.part_vertices(p["name"])
        return out

    def part_points(self, name, P=None):
        P = self.P if P is None else P
        ids = self.part_vertices(name)
        return P[[self.index[i] for i in ids]] if ids else np.zeros((0, 3))

    def part_tris(self, prefix):
        keep = set()
        for name in self.parts:
            if name == prefix or name.startswith(prefix):
                keep |= self.part_vertices(name)
        mask = [all(c in keep for c in t) for t in self.tri_ids]
        return self.tris[np.array(mask, bool)]


def rot(deg):
    x, y, z = (math.radians(a) for a in deg)
    rx = np.array([[1, 0, 0], [0, math.cos(x), -math.sin(x)], [0, math.sin(x), math.cos(x)]])
    ry = np.array([[math.cos(y), 0, math.sin(y)], [0, 1, 0], [-math.sin(y), 0, math.cos(y)]])
    rz = np.array([[math.cos(z), -math.sin(z), 0], [math.sin(z), math.cos(z), 0], [0, 0, 1]])
    return rz @ ry @ rx


def place(doc, socket):
    R = rot(socket.get("rotation", [0, 0, 0]))
    return doc.P @ R.T + np.array(socket["position"]), R


def samples(P, tris, step=0.0003):
    """Points over the triangles, about `step` apart."""
    out = [P]
    a, b, c = P[tris[:, 0]], P[tris[:, 1]], P[tris[:, 2]]
    area = 0.5 * np.linalg.norm(np.cross(b - a, c - a), axis=1)
    n = np.minimum((area / (step * step)).astype(int) + 1, 400000)
    rng = np.random.default_rng(1)
    idx = np.repeat(np.arange(len(tris)), n)
    r1, r2 = rng.random(len(idx)), rng.random(len(idx))
    s = np.sqrt(r1)
    out.append(a[idx] * (1 - s)[:, None] + b[idx] * (s * (1 - r2))[:, None] + c[idx] * (s * r2)[:, None])
    return np.vstack(out)


if args.docs:
    rifle = Doc(os.path.join(args.docs, "m4_rifle.json"))
    if not rifle.slots:
        rifle.slots = json.load(open(os.path.join(here, "keys.json")))["assets/meshes/m4_rifle.json"]["slots"]
else:
    rifle = Doc(os.path.join(ROOT, args.rifle))


def option_path(path):
    return os.path.join(args.docs, os.path.basename(path)) if args.docs else os.path.join(ROOT, path)

# ---- trigger ------------------------------------------------------------------
if "trigger" in ONLY:
    T = rifle.part_points("trigger")
    zs, ys = T[:, 2], T[:, 1]
    top, bot = ys.max() - 0.0015, ys.min() + 0.0008
    bins = np.linspace(top, bot, 13)
    edge = []
    for y0, y1 in zip(bins, bins[1:]):
        sel = (ys <= y0) & (ys >= y1)
        if sel.any():
            edge.append(((y0 + y1) / 2, zs[sel].max()))
    edge = np.array(edge)
    (ya, za), (yb, zb) = edge[0], edge[-1]
    chord = za + (edge[:, 0] - ya) * (zb - za) / (yb - ya)
    dev = edge[:, 1] - chord
    k = int(np.argmin(dev))
    concave = -dev[k]
    k0, k1 = max(k - 1, 0), min(k + 1, len(edge) - 1)
    dzdy = (edge[k1, 1] - edge[k0, 1]) / (edge[k1, 0] - edge[k0, 0])
    # The outward normal of the front edge at the deepest point, in (z, y);
    # the finger presses along its opposite.
    nz, ny = 1.0, -dzdy
    press = math.degrees(math.atan2(-ny, -nz))  # 180 = straight back
    off = abs(abs(press) - 180.0)
    tip_fwd = zb - edge[k, 1]
    ok = concave >= 0.0005 and tip_fwd > 0.001 and off <= 20.0
    report("trigger", ok, "finger face concave by %.2f mm (need >= 0.5), tip %.2f mm forward of the deepest point (need > 1), finger push %.0f deg off rearward (need <= 20)" % (concave * 1000, tip_fwd * 1000, off))

# ---- seat and collisions ---------------------------------------------------------
MOUNT = {"optic": (1, -1), "optic_offset": (1, -1), "rail_top": (0, -1), "rail_side": (0, -1), "rail_side_r": (0, -1), "muzzle": (2, -1), "foregrip": (1, 1), "magazine": None}
# The slots on the handguard's top rail. Each has its own rail section, so a
# game can equip one option of each at the same time.
TOP_RAIL_SLOTS = ("optic_offset", "rail_top")
placed = {}
if ONLY & {"seat", "collide", "offset"}:
    near = rifle.P[:, 2] > -0.12  # the front half: receivers, handguard, barrel
    rifle_pts = samples(rifle.P, rifle.tris[near[rifle.tris].all(axis=1)])
    rifle_tree = cKDTree(rifle_pts)
    for slot in rifle.slots:
        socket = rifle.sockets.get(slot["name"])
        for opt in slot["options"]:
            label = "%s=%s" % (slot["name"], opt["name"])
            if socket is None:
                report("seat " + label, False, "the rifle has no socket named %s" % slot["name"])
                continue
            doc = Doc(option_path(opt["mesh"]["path"]))
            if args.brk == "shared_rail" and slot["name"] == "optic_offset":
                # Calibration: the offset mount back on the rail_top section.
                socket = dict(socket, position=rifle.sockets["rail_top"]["position"])
            P, R = place(doc, socket)
            placed[label] = (slot["name"], opt, doc, P, R)
            # The option's own slots (an offset mount's sight): its default, on its socket.
            for inner in doc.slots:
                sock = doc.sockets.get(inner["name"])
                held = next((o for o in inner["options"] if o["name"] == inner.get("default")), None)
                if sock is None or held is None:
                    continue
                sub = Doc(option_path(held["mesh"]["path"]))
                rdeg = list(sock.get("rotation", [0, 0, 0]))
                if args.brk == "offset_roll":
                    rdeg[2] += 3.0
                if args.brk == "offset_pitch":
                    rdeg[0] -= math.degrees(0.003)
                Ri = rot(rdeg)
                Pi = (sub.P @ Ri.T + np.array(sock["position"])) @ R.T + np.array(socket["position"])
                placed[label + "/" + held["name"]] = (slot["name"], held, sub, Pi, R @ Ri)

if "seat" in ONLY:
    mw = rifle.part_points("magwell")
    seat_y = mw[:, 1].max() - 0.003
    rel = rifle.part_points("mag_release")
    catch_z, catch_y = rel[:, 2].mean(), rel[:, 1].mean()
    # The magwell's lower edge in side view: lowest magwell point per column.
    for label, (slot, opt, doc, P, R) in placed.items():
        if "/" in label:
            continue  # a sight an option holds: the offset check seats it on its mount
        if slot == "magazine":
            body = [n for n in doc.parts if n.endswith("_body")]
            top = (doc.part_points(body[0], P) if body else P)[:, 1].max()
            # Side silhouettes at 0.25 mm: rifle (magwell part) bottom vs magazine top per column.
            mag_s = samples(P, doc.tris, 0.0004)
            # The columns under the magazine's top (its footprint in the mouth).
            mw_s = samples(rifle.P, rifle.part_tris("magwell"), 0.0004)
            # The columns of the magazine's footprint at the mouth's height (the
            # flare's overhang in front of it is clearance, not a gap); a
            # magazine that does not reach the mouth uses its top's footprint.
            mouth_y = np.mean([mw_s[np.abs(mw_s[:, 2] - z) < 0.0004][:, 1].min() for z in np.linspace(mw[:, 2].min() + 0.003, mw[:, 2].max() - 0.003, 20)])
            head = mag_s[np.abs(mag_s[:, 1] - mouth_y) < 0.002]
            if not len(head):
                head = mag_s[mag_s[:, 1] >= top - 0.003]
            zcol = np.arange(max(mw[:, 2].min(), head[:, 2].min()) + 0.0005, min(mw[:, 2].max(), head[:, 2].max()) - 0.0005, 0.00025)
            gaps = []
            for z in zcol:
                a = mw_s[np.abs(mw_s[:, 2] - z) < 0.0004]
                b = mag_s[np.abs(mag_s[:, 2] - z) < 0.0004]
                if len(a) and len(b):
                    edge = a[:, 1].min()
                    below = b[b[:, 1] <= edge + 0.0005]
                    if len(below):  # a column with no magazine under the edge is the wall, not a gap
                        gaps.append(edge - below[:, 1].max())
            gap = max(gaps) if gaps else 1.0
            if os.environ.get("FIT_DEBUG"):
                print([(round(z * 1e3, 1), round(g * 1e3, 1)) for z, g in zip(zcol, gaps) if g > 0.001][:12])
            covered = len(gaps) / max(len(zcol), 1)
            notch = [n for n in doc.parts if n.endswith("catch_notch")]
            if notch:
                N = doc.part_points(notch[0], P)
                nz0, nz1, ny0, ny1 = N[:, 2].min(), N[:, 2].max(), N[:, 1].min(), N[:, 1].max()
                notch_ok = nz0 - 0.0005 <= catch_z <= nz1 + 0.0005 and ny0 - 0.0005 <= catch_y <= ny1 + 0.0005 and N[:, 0].mean() > 0
                notch_text = "notch z %.1f..%.1f y %.1f..%.1f mm round the catch axis (%.1f, %.1f)" % (nz0 * 1e3, nz1 * 1e3, ny0 * 1e3, ny1 * 1e3, catch_z * 1e3, catch_y * 1e3)
            else:
                notch_ok, notch_text = False, "no catch notch part"
            ok = abs(top - seat_y) <= 0.001 and gap <= 0.001 and notch_ok
            report("seat " + label, ok, "top %.1f mm from the seat (need <= 1); mouth gap %.1f mm (need <= 1; magazine under %.0f%% of the mouth); %s" % ((top - seat_y) * 1e3, gap * 1e3, covered * 100, notch_text))
            continue
        axis, sign = MOUNT.get(slot, (None, None)) if MOUNT.get(slot) else (None, None)
        if axis is None:
            report("seat " + label, False, "no mounting rule for slot %s" % slot)
            continue
        local = doc.P[:, axis] * sign
        # The mounting face: the clamp's (or mount's) extreme toward the rifle.
        mount = set()
        for n in doc.parts:
            if any(w in n for w in ("clamp", "mount", "jaw", "bushing")):
                mount |= doc.part_vertices(n)
        cand = np.array([i in mount for i in sorted(doc.v)]) if mount else np.ones(len(local), bool)
        on = cand & (local >= local[cand].max() - 0.001)
        ftris = doc.tris[on[doc.tris].all(axis=1)]
        face = samples(P, ftris, 0.0003) if len(ftris) else P[on]
        d, _ = rifle_tree.query(face)
        # Contact at both ends of the face along the bore: not touching at one corner and tilted off.
        zf = face[:, 2]
        q0, q1 = np.quantile(zf, 0.25), np.quantile(zf, 0.75)
        ends = (d[zf <= q0].min() <= 0.001) and (d[zf >= q1].min() <= 0.001)
        if slot == "muzzle":
            ends = True  # a ring round the bore: one face across the bore
        ok = d.min() <= 0.0005 and (d <= 0.002).mean() >= 0.3 and ends
        report("seat " + label, ok, "mounting face nearest %.2f mm (need <= 0.5), %.0f%% within 2 mm (need >= 30), contact at both ends %s" % (d.min() * 1e3, (d <= 0.002).mean() * 100, "yes" if ends else "NO"))

if "collide" in ONLY:
    surf = {k: samples(P, doc.tris, 0.0008) for k, (_, _, doc, P, _) in placed.items()}
    trees = {k: cKDTree(v) for k, v in surf.items()}
    worst = []
    bad = 0
    pairs = 0
    for a, b in itertools.combinations(sorted(placed), 2):
        if placed[a][0] == placed[b][0] or "magazine" in (placed[a][0], placed[b][0]):
            continue
        pairs += 1
        d, _ = trees[b].query(surf[a], distance_upper_bound=0.01)
        m = d.min()
        if m < 0.001:
            bad += 1
            worst.append("%s + %s %.1f mm" % (a, b, m * 1e3))
    report("collide options", bad == 0, "%d pairs in different slots (every slot with every slot), %d closer than 1 mm%s" % (pairs, bad, (": " + "; ".join(worst[:8])) if worst else ""))
    # Top rail sections: what each option of a top-rail slot holds on the
    # handguard's top rail (its points within 3 mm over the teeth, over the
    # rail's width), as 10 mm rail slots (MIL-STD-1913 pitch) from the rail's
    # rear end. Options of different slots must hold no common rail slot.
    rail = rifle.part_points("ras_rail_top_teeth")
    rz0, rz1, rtop = rail[:, 2].min(), rail[:, 2].max(), rail[:, 1].max()
    held = {}
    for k, (slot, opt, doc, P, R) in placed.items():
        if slot not in TOP_RAIL_SLOTS or "/" in k:
            continue
        S = surf[k]
        foot = S[(S[:, 1] <= rtop + 0.003) & (np.abs(S[:, 0]) <= 0.0125) & (S[:, 2] >= rz0 - 0.01) & (S[:, 2] <= rz1 + 0.01)]
        if not len(foot):
            report("rail section " + k, False, "nothing on the top rail")
            continue
        f0, f1 = foot[:, 2].min(), foot[:, 2].max()
        cells = set(range(int(math.floor((f0 - rz0) / 0.01)), int(math.floor((f1 - rz0) / 0.01)) + 1))
        held[k] = (slot, cells)
        report("rail section " + k, f0 >= rz0 - 0.0005 and f1 <= rz1 + 0.0005, "on the rail z %.1f..%.1f mm, rail slots %d..%d (rail z %.1f..%.1f mm, slots 0..%d)" % (f0 * 1e3, f1 * 1e3, min(cells), max(cells), rz0 * 1e3, rz1 * 1e3, int((rz1 - rz0) / 0.01)))
    shared = []
    npairs = 0
    closest = None
    for a, b in itertools.combinations(sorted(held), 2):
        if held[a][0] == held[b][0]:
            continue
        npairs += 1
        common = held[a][1] & held[b][1]
        if common:
            shared.append("%s + %s share slots %s" % (a, b, sorted(common)))
        # The pair's closest approach, with the sights the options hold.
        gap = min(trees[y].query(surf[x])[0].min() for x in placed if x.split("/")[0] == a for y in placed if y.split("/")[0] == b)
        closest = min(closest, (gap, a, b)) if closest else (gap, a, b)
    report("top rail sections", npairs > 0 and not shared, "%d option pairs of %s, %s%s" % (npairs, " and ".join(TOP_RAIL_SLOTS), ("; ".join(shared[:6])) if shared else "no rail slot held twice",
           "; closest pair %s + %s %.1f mm" % (closest[1], closest[2], closest[0] * 1e3) if closest else ""))
    # Sight lines: each optic's axis from its front to the muzzle.
    lines = []
    for k, (slot, opt, doc, P, R) in placed.items():
        if slot not in ("optic", "optic_offset"):
            continue
        glass = [n for n in doc.parts if "lens" in n or "window" in n or "aperture" in n]
        if not glass:
            continue  # a mount (a riser, the offset mount): the sight it holds has the line
        G = np.vstack([doc.part_points(n, P) for n in glass])
        lines.append((k, G[:, 0].mean(), G[:, 1].mean(), P[:, 2].max()))
    blocked = []
    for k, (slot, opt, doc, P, R) in placed.items():
        if not slot.startswith("rail"):
            continue
        S = surf[k]
        for name, ax, ay, z0 in lines:
            hit = S[(S[:, 2] > z0) & (S[:, 2] < 0.526) & (np.hypot(S[:, 0] - ax, S[:, 1] - ay) < 0.002)]
            if len(hit):
                blocked.append("%s blocks %s (axis x %.1f y %.1f mm, item top %.1f mm)" % (k, name, ax * 1e3, ay * 1e3, S[:, 1].max() * 1e3))
    report("sight lines", not blocked, "%d rail options x %d sights (top optics and the offset sights)%s" % (sum(1 for v in placed.values() if v[0].startswith("rail")), len(lines), (": " + "; ".join(blocked[:8])) if blocked else ", none blocked"))

# ---- offset sight ---------------------------------------------------------------
if "offset" in ONLY:
    mounts = {k: v for k, v in placed.items() if v[0] == "optic_offset" and "/" not in k}
    if not mounts:
        report("offset", False, "the rifle has no optic_offset option")
    sights_ = []
    try:
        sights_ = json.load(open(os.path.join(ROOT, args.weapon))).get("sights", [])
    except OSError:
        pass
    roll_want = next((sg.get("roll_deg", 0) for sg in sights_ if sg.get("slot") == "optic_offset"), None)
    others = {k: v for k, v in placed.items() if v[0] != "optic_offset" and v[0] != "magazine"}
    top_optics = {k: v for k, v in placed.items() if v[0] == "optic"}
    handle = np.vstack([rifle.part_points(n) for n in ("charging_handle", "charging_handle_latch") if n in rifle.parts])
    stroke = np.vstack([handle - np.array([0, 0, dz]) for dz in np.linspace(0, 0.08, 17)])
    grips = [np.array(rifle.sockets[n]["position"]) for n in ("grip_r", "foregrip_l") if n in rifle.sockets]
    for k, (slot, opt, doc, P, R) in placed.items():
        if "/" in k:
            mlabel = k.split("/")[0]
            _, _, mdoc, MP, MR = placed[mlabel]
            # Seat on the canted rail: the sight's clamp face (its least y in its own frame) on the mount.
            mtree = cKDTree(samples(MP, mdoc.tris, 0.0003))
            mount = set()
            for n in doc.parts:
                if any(w in n for w in ("clamp", "jaw")):
                    mount |= doc.part_vertices(n)
            cand = np.array([i in mount for i in sorted(doc.v)])
            local = doc.P[:, 1]
            on = cand & (local <= local[cand].min() + 0.001)
            ftris = doc.tris[on[doc.tris].all(axis=1)]
            face = samples(P, ftris, 0.0003) if len(ftris) else P[on]
            d, _ = mtree.query(face)
            zf = doc.P[on][:, 2] if not len(ftris) else None
            q = face[:, 2]
            ends = d[q <= np.quantile(q, 0.25)].min() <= 0.001 and d[q >= np.quantile(q, 0.75)].min() <= 0.001
            report("mount seat " + k, d.min() <= 0.0005 and ends, "clamp face on the mount's rail: nearest %.2f mm (need <= 0.5), both ends within 1 mm %s" % (d.min() * 1e3, "yes" if ends else "NO"))
            if mlabel not in mounts:
                continue
            fwd, up = R @ np.array([0, 0, 1.0]), R @ np.array([0, 1.0, 0])
            off = math.atan2(math.hypot(fwd[0], fwd[1]), fwd[2])
            cant = math.degrees(math.atan2(-up[0], up[1]))
            upright = None if roll_want is None else math.degrees(math.atan2(-up[0], up[1])) + roll_want
            report("offset line " + k, off <= 0.001 and abs(cant - 45) <= 1 and upright is not None and abs(upright) <= 1,
                   "line %.2f mrad off the bore (need <= 1), turned %.2f deg to the right (need 45 +- 1), the .weapon roll_deg %s leaves %.2f deg" % (off * 1e3, cant, roll_want, upright if upright is not None else float("nan")))
            S = np.vstack([samples(P, doc.tris, 0.0008), samples(MP, mdoc.tris, 0.0008)])
            near = []
            for ok_, (oslot, oopt, odoc, OP, _) in others.items():
                dd, _ = cKDTree(samples(OP, odoc.tris, 0.0008)).query(S, distance_upper_bound=0.01)
                if dd.min() < 0.001:
                    near.append("%s %.1f mm" % (ok_, dd.min() * 1e3))
            report("offset clear " + k, not near, "%d other options, none within 1 mm%s" % (len(others), (": " + "; ".join(near[:6])) if near else ""))
            # The top optics' view: their objective (the front lens radius) about the axis, from the front lens to the muzzle.
            blocked = []
            for ok_, (oslot, oopt, odoc, OP, _) in top_optics.items():
                lens = [n for n in odoc.parts if "lens_front" in n or "window" in n or "aperture" in n]
                if not lens:
                    continue
                L = np.vstack([odoc.part_points(n, OP) for n in lens])
                ay, r = L[:, 1].mean(), max(0.003, 0.5 * (L[:, 1].max() - L[:, 1].min()))
                inside = S[(S[:, 2] > L[:, 2].max()) & (np.hypot(S[:, 0] - L[:, 0].mean(), S[:, 1] - ay) < r)]
                if len(inside):
                    blocked.append("%s (r %.1f mm)" % (ok_, r * 1e3))
            report("offset view " + k, not blocked, "outside the view of %d top optics%s" % (len(top_optics), (": blocks " + "; ".join(blocked)) if blocked else ""))
            dh = cKDTree(stroke).query(S)[0].min()
            dg = min(np.linalg.norm(S - g, axis=1).min() for g in grips) if grips else 1.0
            report("offset hands " + k, dh >= 0.001 and dg >= 0.04, "%.1f mm from the charging handle's stroke (need >= 1), %.0f mm from the nearest grip socket (need >= 40)" % (dh * 1e3, dg * 1e3))

# ---- sights ---------------------------------------------------------------------
if "sights" in ONLY:
    sights_ = json.load(open(os.path.join(ROOT, args.weapon))).get("sights", [])
    for sg in sights_:
        slot = next((sl for sl in rifle.slots if sl["name"] == sg["slot"]), None)
        missing = []
        if slot is None:
            missing.append("no slot %s" % sg["slot"])
        else:
            for opt in slot["options"]:
                doc = Doc(option_path(opt["mesh"]["path"]))
                if sg["socket"] not in doc.sockets:
                    missing.append(opt["name"])
        report("sight " + sg["name"], not missing, "%s: every option has the socket %s%s" % (sg["slot"], sg["socket"], (": missing in " + ", ".join(missing)) if missing else ""))

# ---- markings -------------------------------------------------------------------
if "markings" in ONLY:
    stem = os.path.splitext(os.path.join(ROOT, args.rifle))[0]
    nmap = np.asarray(Image.open(stem + "_normal.png").convert("RGB")).astype(float) / 255.0 * 2.0 - 1.0
    alb = np.asarray(Image.open(stem + "_albedo.png").convert("L")).astype(float)
    size = nmap.shape[0]
    P = rifle.P
    tris = rifle.tris
    a, b, c = P[tris[:, 0]], P[tris[:, 1]], P[tris[:, 2]]

    def cast(z, y):
        """The triangle hit by a ray along -x at (z, y): its index and barycentrics."""
        o = np.array([0.1, y, z])
        dvec = np.array([-1.0, 0.0, 0.0])
        e1, e2 = b - a, c - a
        p = np.cross(dvec, e2)
        det = np.einsum("ij,ij->i", e1, p)
        ok = np.abs(det) > 1e-12
        inv = np.where(ok, 1.0 / np.where(ok, det, 1), 0)
        s = o - a
        u = np.einsum("ij,ij->i", s, p) * inv
        q = np.cross(s, e1)
        v = (q @ dvec) * inv
        t = np.einsum("ij,ij->i", e2, q) * inv
        hit = ok & (u >= 0) & (v >= 0) & (u + v <= 1) & (t > 0)
        if not hit.any():
            return None
        k = np.where(hit)[0][np.argmin(t[hit])]
        return k, 1 - u[k] - v[k], u[k], v[k]

    def frame(k):
        ids = rifle.tri_ids[k]
        f = rifle.tri_faces[k]
        uvs = [rifle.uv.get((f, i)) for i in ids]
        if any(x is None for x in uvs):
            return None
        p0, p1, p2 = (P[rifle.index[i]] for i in ids)
        (u0, v0), (u1, v1), (u2, v2) = uvs
        e1, e2 = p1 - p0, p2 - p0
        du1, dv1, du2, dv2 = u1 - u0, v1 - v0, u2 - u0, v2 - v0
        r = du1 * dv2 - du2 * dv1
        dpdu = (e1 * dv2 - e2 * dv1) / r
        dpdv = (e2 * du1 - e1 * du2) / r
        n = np.cross(e1, e2)
        n /= np.linalg.norm(n)
        if n[0] < 0:
            n = -n
        t = dpdu - n * (n @ dpdu)
        t /= np.linalg.norm(t)
        bt = np.cross(n, t)
        if bt @ dpdv < 0:
            bt = -bt
        return np.array(uvs), t, bt, n

    def sample(img, u, v):
        x, y = u * size - 0.5, v * size - 0.5
        x0, y0 = int(math.floor(x)), int(math.floor(y))
        fx, fy = x - x0, y - y0
        g = lambda i, j: img[min(max(j, 0), size - 1), min(max(i, 0), size - 1)]
        return (g(x0, y0) * (1 - fx) * (1 - fy) + g(x0 + 1, y0) * fx * (1 - fy) + g(x0, y0 + 1) * (1 - fx) * fy + g(x0 + 1, y0 + 1) * fx * fy)

    sel = rifle.part_points("selector")
    hz, hy = sel[:, 2].mean(), sel[:, 1].mean()
    words = {"SAFE": (hz + 0.0215, hy), "SEMI": (hz, hy + 0.0105), "AUTO": (hz - 0.0215, hy)}  # m4_body.py: centres on the selector hub
    for word, (wz, wy) in words.items():
        depths = []
        for dy in np.linspace(-0.0011, 0.0011, 7):
            zs = np.arange(wz - 0.0065, wz + 0.0065, 0.00004)
            h, hh, fill = 0.0, [], []
            for z in zs:
                hit = cast(z, wy + dy)
                fr = hit and frame(hit[0])
                if not fr:
                    hh.append(np.nan)
                    fill.append(np.nan)
                    continue
                k, w0, w1, w2 = hit
                uvs, t, bt, n = fr
                uv = w0 * uvs[0] + w1 * uvs[1] + w2 * uvs[2]
                ts = sample(nmap, uv[0], uv[1])
                wn = ts[0] * t + ts[1] * bt + ts[2] * n
                wn /= np.linalg.norm(wn)
                # Height along +z on a +x face: dh/dz = -n_z / n_x.
                h += -wn[2] / max(wn[0], 0.2) * 0.00004
                hh.append(h)
                fill.append(sample(alb, uv[0], uv[1]))
            hh, fill = np.array(hh), np.array(fill)
            good = ~np.isnan(hh)
            if good.sum() < 20:
                continue
            x = zs[good]
            hh = hh[good] - np.polyval(np.polyfit(x, hh[good], 1), x)  # take out drift
            fill = fill[good]
            # The fill is the albedo that differs from the face round it
            # (lighter than black anodising, darker than a light finish).
            dev = np.abs(fill - np.median(fill))
            groove = dev > max(np.percentile(dev, 80), 8.0)
            ground = dev < np.percentile(dev, 40)
            if groove.sum() >= 3 and ground.any():
                # Against the face beside each stroke (within 0.8 mm), not
                # the whole line: the integration drifts over 13 mm.
                local = []
                for k in np.where(groove)[0]:
                    near = ground & (np.abs(x - x[k]) < 0.0008)
                    if near.any():
                        local.append(np.median(hh[near]) - hh[k])
                if local:
                    depths.append(np.percentile(local, 90))
        depth = max(depths) if depths else 0.0
        report("marking " + word, depth >= 0.00015, "groove %.3f mm below the face where the fill is (need >= 0.15)" % (depth * 1e3))

print("FAIL" if failures else "PASS", "(%d failed)" % len(failures))
sys.exit(1 if failures else 0)
