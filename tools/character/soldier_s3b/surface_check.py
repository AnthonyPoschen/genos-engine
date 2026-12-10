"""Posed surface checks of the dressed soldier: weight tears and exposed
hidden regions (the `surface` set of posed_check.py).

layer_check measures one layer through another. It passed (0 of 190 pairs)
while aiming down tore the carrier's lower back open and showed the hidden
coat under it: a torn layer does not go through the layer under it, and a
hidden region is not judged. These two checks see that fault:

- tear: on each drawn face of a garment or kit item, each edge keeps between
  TEAR_SHORT and TEAR_LONG times its rest length, and the face normal does
  not turn over against the local rotation of the surface round it (the
  best rotation of the face's corners' neighbours, rest to posed).
- exposed: each face of a hidden region stays under a part of the option
  that hides it. A ray from the face centre along its posed normal must meet
  that part within EXPOSE_REACH (the reach that made the region at rest,
  bind.py COVER_REACH).

Each pose is skinned by the engine (sample_clip: weights, correctives).
"""
import json
import os
import subprocess
import sys

import numpy as np
from scipy.sparse import coo_matrix
from scipy.sparse.csgraph import connected_components
from scipy.spatial import cKDTree

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from bind import COVER_REACH, parts_of  # noqa: E402

TEAR_LONG, TEAR_SHORT = 1.6, 0.5
# A tear patch fails the gate when it is large enough to see: at least
# TEAR_MIN_AREA of posed face area (faces with two corners in the patch), or
# at least TEAR_MIN_ELEMENTS connected bad edges and turned faces. A smaller
# patch (one 6 mm edge on a sleeve) is reported as info.
TEAR_MIN_AREA, TEAR_MIN_ELEMENTS = 2e-4, 3
EXPOSE_REACH = COVER_REACH


def mesh_json(mesh_do, doc, out):
    # mesh_do saves a document only under its own name.
    path = os.path.join(out, os.path.splitext(os.path.basename(doc))[0] + ".json")
    subprocess.run([mesh_do, doc, json.dumps({"command": "save", "path": path}), "--no-save"], check=True, capture_output=True)
    mesh = json.load(open(path))["mesh"]
    for p in (path, path + ".history.json"):
        if os.path.exists(p):
            os.remove(p)
    return mesh


def pose_positions(mesh_do, doc, out, clips):
    """name -> posed positions (id -> xyz) for each set_clip command, and the worn reply."""
    cmds = list(clips) + [{"command": "worn"}] + [{"command": "sample_clip", "name": c["name"], "time": 0} for c in clips]
    path = os.path.join(out, "surface_commands.json")
    json.dump(cmds, open(path, "w"))
    r = subprocess.run([mesh_do, doc, path, "--no-save", "--full"], capture_output=True, text=True)
    if r.returncode != 0:
        sys.exit(r.stderr[-2000:])
    replies = json.loads(r.stdout[: r.stdout.rindex("}") + 1], strict=False)["replies"]
    worn = replies[len(clips)]
    posed = {}
    for c, rep in zip(clips, replies[len(clips) + 1:]):
        posed[c["name"]] = {v["id"]: v["position"] for v in rep["vertices"]}
    return posed, worn


class Surface:
    def __init__(self, mesh, worn):
        parts, under = parts_of(mesh)
        self.ids = np.array([v[0] for v in mesh["vertices"]])
        self.row = {v: i for i, v in enumerate(self.ids)}
        self.rest = np.array([v[1:4] for v in mesh["vertices"]])
        faces = [(f, [self.row[v] for v in c]) for f, c in mesh["faces"]]
        body = under("body")
        # Each vertex's leaf part (the smallest part that holds it) names a fault.
        leaf = {}
        for p in sorted(mesh["parts"], key=lambda p: len(p["vertices"]), reverse=True):
            for v in p["vertices"]:
                leaf[self.row[v]] = p["name"]
        self.leaf = leaf
        hiders = {}
        for slot in mesh["slots"]:
            for opt in slot["options"]:
                if opt["name"] == slot.get("default"):
                    for h in opt.get("hides") or []:
                        hiders.setdefault(h, set()).update(opt["parts"])
        region_rows = {}
        for name in worn.get("regions", {}):
            region_rows[name] = {self.row[v] for v in under(name)}
        hidden = {}
        for name, rows in region_rows.items():
            hidden[name] = [k for k, (_, c) in enumerate(faces) if all(v in rows for v in c)]
        hid = set().union(*hidden.values()) if hidden else set()
        self.faces = [c for _, c in faces]
        kit = {self.row[v] for v in self.ids if v not in body}
        self.kit_faces = [k for k, c in enumerate(self.faces) if k not in hid and all(v in kit for v in c)]
        edges = set()
        for k in self.kit_faces:
            c = self.faces[k]
            for a, b in zip(c, c[1:] + c[:1]):
                edges.add((min(a, b), max(a, b)))
        self.edges = np.array(sorted(edges))
        self.vert_faces = {}
        for k in self.kit_faces:
            for v in self.faces[k]:
                self.vert_faces.setdefault(v, []).append(k)
        self.rest_len = np.linalg.norm(self.rest[self.edges[:, 0]] - self.rest[self.edges[:, 1]], axis=1)
        # The neighbours of each vertex (for the local rotation).
        nbr = set()
        for c in self.faces:
            for a, b in zip(c, c[1:] + c[:1]):
                nbr.add((a, b))
                nbr.add((b, a))
        self.nbr = np.array(sorted(nbr))
        # Hidden regions and the faces that may cover each: every drawn face
        # of another garment or kit item (not the body, not the region's own
        # garment). The hiding option's part alone is too strict: at rest the
        # belt, not the coat, covers the skin at the waist.
        parent = {p["name"]: p.get("parent") for p in mesh["parts"]}

        def top(name):
            while parent.get(name):
                name = parent[name]
            return name
        drawn = [k for k in range(len(self.faces)) if k not in hid]
        self.regions = []
        for name, fs in hidden.items():
            own = {self.row[v] for v in under(top(name))} | {self.row[v] for v in body}
            cover = [k for k in drawn if not all(v in own for v in self.faces[k])]
            if fs and cover:
                self.regions.append((name, sorted(hiders.get(name, ())), np.array(fs), self.tris(cover)))
        self.hidden_faces = len(hid)

    def tris(self, face_list):
        out = []
        for k in face_list:
            c = self.faces[k]
            for i in range(1, len(c) - 1):
                out.append((c[0], c[i], c[i + 1]))
        return np.array(out)

    def face_normals(self, P, face_list):
        n = np.zeros((len(face_list), 3))
        for j, k in enumerate(face_list):
            c = self.faces[k]
            p = P[c]
            n[j] = np.cross(p - p.mean(0), np.roll(p, -1, axis=0) - p.mean(0)).sum(0)
        return n

    def posed_array(self, posed):
        return np.array([posed.get(int(v), self.rest[i]) for i, v in enumerate(self.ids)])

    def tears(self, P):
        ratio = np.linalg.norm(P[self.edges[:, 0]] - P[self.edges[:, 1]], axis=1) / np.maximum(self.rest_len, 1e-9)
        bad = (ratio > TEAR_LONG) | (ratio < TEAR_SHORT)
        # Local rotation per vertex: Kabsch on its neighbours (rest -> posed).
        a = self.rest[self.nbr[:, 1]] - self.rest[self.nbr[:, 0]]
        b = P[self.nbr[:, 1]] - P[self.nbr[:, 0]]
        H = np.zeros((len(P), 3, 3))
        np.add.at(H, self.nbr[:, 0], a[:, :, None] * b[:, None, :])
        kf = self.kit_faces
        Hf = np.zeros((len(kf), 3, 3))
        for j, k in enumerate(kf):
            Hf[j] = H[self.faces[k]].sum(0)
        u, _, vt = np.linalg.svd(Hf)
        d = np.sign(np.linalg.det(np.transpose(vt, (0, 2, 1)) @ np.transpose(u, (0, 2, 1))))
        D = np.zeros((len(kf), 3, 3))
        D[:, 0, 0] = 1
        D[:, 1, 1] = 1
        D[:, 2, 2] = d
        R = np.transpose(vt, (0, 2, 1)) @ D @ np.transpose(u, (0, 2, 1))
        n0 = self.face_normals(self.rest, kf)
        n1 = self.face_normals(P, kf)
        turned = np.einsum("fij,fj->fi", R, n0)
        dot = np.einsum("fi,fi->f", turned, n1) / (np.linalg.norm(n0, axis=1) * np.linalg.norm(n1, axis=1) + 1e-30)
        flipped = np.nonzero(dot < 0)[0]
        # One fault is a connected patch of bad edges and turned faces.
        bad_e = np.nonzero(bad)[0]
        a_list = [self.edges[bad_e, 0]]
        b_list = [self.edges[bad_e, 1]]
        for f in flipped:
            c = self.faces[kf[f]]
            a_list.append(np.array(c))
            b_list.append(np.array(c[1:] + c[:1]))
        ai, bi = np.concatenate(a_list).astype(int), np.concatenate(b_list).astype(int)
        n = len(P)
        g = coo_matrix((np.ones(len(ai)), (ai, bi)), shape=(n, n))
        _, label = connected_components(g, directed=False)
        touched = np.unique(np.concatenate([ai, bi]))
        change = np.abs(np.linalg.norm(P[self.edges[:, 0]] - P[self.edges[:, 1]], axis=1) - self.rest_len)
        faults = []
        for lab in np.unique(label[touched]):
            vs = touched[label[touched] == lab]
            es = bad_e[label[self.edges[bad_e, 0]] == lab]
            fl = [f for f in flipped if label[self.faces[kf[f]][0]] == lab]
            names = {}
            for v in vs:
                names[self.leaf.get(v, "?")] = names.get(self.leaf.get(v, "?"), 0) + 1
            span = self.rest[vs].max(0) - self.rest[vs].min(0)
            vset = set(vs.tolist())
            fk = {k for v in vs for k in self.vert_faces.get(v, ())}
            fk = [k for k in fk if sum(v in vset for v in self.faces[k]) >= 2]
            area = float(np.linalg.norm(self.face_normals(P, fk), axis=1).sum() / 2) if fk else 0.0
            elements = int(len(es)) + len(fl)
            faults.append({
                "part": max(names, key=names.get), "edges": int(len(es)), "flipped": len(fl),
                "area_cm2": round(area * 1e4, 2),
                "visible": bool(area >= TEAR_MIN_AREA or elements >= TEAR_MIN_ELEMENTS),
                "change_mm": round(float(change[es].max() * 1000) if len(es) else 0.0, 1),
                "span_mm": round(float(np.linalg.norm(span) * 1000), 1),
                "centre": np.round(self.rest[vs].mean(0), 3).tolist(),
            })
        faults.sort(key=lambda x: (not x["visible"], -(x["edges"] + x["flipped"])))
        return {
            "visible": sum(f["visible"] for f in faults), "small": sum(not f["visible"] for f in faults),
            "edges": int(bad.sum()), "flipped": len(flipped),
            "max_ratio": float(ratio.max()), "min_ratio": float(ratio.min()),
            "faults": faults,
        }

    def exposed(self, P, reach=EXPOSE_REACH):
        out = {}
        total = 0
        for name, hiders, fs, cover in self.regions:
            c = np.array([P[self.faces[k]].mean(0) for k in fs])
            n = self.face_normals(P, fs)
            n /= np.linalg.norm(n, axis=1, keepdims=True) + 1e-30
            v0, v1, v2 = P[cover[:, 0]], P[cover[:, 1]], P[cover[:, 2]]
            tc = (v0 + v1 + v2) / 3
            rad = np.max(np.linalg.norm(np.stack([v0, v1, v2]) - tc, axis=2))
            tree = cKDTree(tc)
            cand = tree.query_ball_point(c + n * reach / 2, reach / 2 + rad)
            hit = np.zeros(len(fs), bool)
            ri = np.concatenate([np.full(len(x), i) for i, x in enumerate(cand)]).astype(int) if len(fs) else np.zeros(0, int)
            ti = np.concatenate([np.array(x, int) for x in cand]) if len(fs) else np.zeros(0, int)
            if len(ri):
                o, dvec = c[ri], n[ri]
                e1, e2 = v1[ti] - v0[ti], v2[ti] - v0[ti]
                pv = np.cross(dvec, e2)
                det = np.einsum("ij,ij->i", e1, pv)
                ok = np.abs(det) > 1e-14
                inv = np.where(ok, 1 / np.where(ok, det, 1), 0)
                s = o - v0[ti]
                uu = np.einsum("ij,ij->i", s, pv) * inv
                q = np.cross(s, e1)
                vv = np.einsum("ij,ij->i", dvec, q) * inv
                t = np.einsum("ij,ij->i", e2, q) * inv
                good = ok & (uu >= 0) & (vv >= 0) & (uu + vv <= 1) & (t > 0) & (t <= reach)
                hit[ri[good]] = True
            miss = np.nonzero(~hit)[0]
            if len(miss):
                out[name] = {"faces": int(len(miss)), "of": int(len(fs)), "by": hiders,
                             "centre": np.round(c[miss].mean(0), 3).tolist()}
                total += len(miss)
        return total, out


def run(args, groups):
    """groups: name -> list of set_clip commands. Prints per pose the tears and
    exposed faces; returns {group: (visible tear patches, exposed faces, small tear patches)}."""
    mesh = mesh_json(args.mesh_do, args.doc, args.out)
    clips = [c for g in groups.values() for c in g]
    posed, worn = pose_positions(args.mesh_do, args.doc, args.out, clips)
    s = Surface(mesh, worn)
    rest_exposed, rest_out = s.exposed(s.rest)
    print(f"surface: {len(s.kit_faces)} drawn kit faces, {len(s.edges)} edges; {s.hidden_faces} hidden faces in {len(s.regions)} regions; rest exposed {rest_exposed}")
    for name, x in rest_out.items():
        print(f"   rest {name}: {x['faces']} of {x['of']} faces not under {x['by']} near {x['centre']}")
    report, totals = {"rest_exposed": rest_out}, {}
    for g, cl in groups.items():
        tears = exposed = small = 0
        for c in cl:
            P = s.posed_array(posed[c["name"]])
            t = s.tears(P)
            e, eo = s.exposed(P)
            report[c["name"]] = {"tears": t, "exposed": eo}
            tears += t["visible"]
            small += t["small"]
            exposed += e
            flag = "FAIL" if t["visible"] or e else "ok"
            print(f"  {g:8s} {c['name']:28s} {flag:4s} tear patches {t['visible']:3d} (small {t['small']:3d}; edges {t['edges']}, flipped {t['flipped']}, stretch {t['min_ratio']:.2f}-{t['max_ratio']:.2f}) exposed {e}")
            for x in t["faults"][:args.list]:
                tag = "tear" if x["visible"] else "info"
                print(f"       {tag} {x['part']}: {x['edges']} edges, {x['flipped']} flipped, {x['area_cm2']} cm2, change {x['change_mm']} mm, span {x['span_mm']} mm at {x['centre']}")
            for name, x in sorted(eo.items(), key=lambda kv: -kv[1]["faces"])[:3]:
                print(f"       exposed {name}: {x['faces']} of {x['of']} faces not under {x['by']} near {x['centre']}")
        totals[g] = (tears, exposed, small)
    json.dump(report, open(os.path.join(args.out, "surface.json"), "w"), indent=1)
    return totals
