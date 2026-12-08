"""List the slot pairs the layer check called through before the own-surface
rule, and why each such vertex is self-occluded: along the ray behind it, the
inner part's own surface comes first (own) and the outer layer later (outer).
Prints per pair: count, own and outer distances (median, max own / min outer
gap), the share of those vertices with an inner-part hit, and a sample place."""
import argparse
import json
import os
import sys

import numpy as np

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
import layer_gaps as L  # noqa: E402


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("document", help="dressed document (JSON) with its slots")
    ap.add_argument("--reach", type=float, default=0.05, help="layer_check reach, metres (default 0.05)")
    a = ap.parse_args()
    d = json.load(open(a.document))
    ids, pos, index, faces, parts = L.load(a.document)
    layers = []
    for s in d["mesh"]["slots"]:
        active = s.get("default") or (None if s.get("optional") else s["options"][0]["name"])
        for o in s["options"]:
            if o["name"] == active:
                layers += [(s["order"], s["name"], p) for p in o["parts"]]
    layers = [p for _, _, p in sorted(layers)]
    old_pairs = 0
    print("| Inner | Outer | Old-rule vertices | Own surface behind (median mm) | Outer behind (median mm) | Own before outer | Sample vertex |")
    print("|---|---|---:|---:|---:|---:|---|")
    for i, inner in enumerate(layers):
        in_cs, in_vs = L.part_faces(index, faces, parts, inner)
        sel, nrm = L.vertex_normals(pos, in_cs, in_vs)
        in_t = pos[L.tris(in_cs)]
        for outer in layers[i + 1:]:
            out_cs, _ = L.part_faces(index, faces, parts, outer)
            fwd, back = L.ray_hits(pos[sel], nrm, pos[L.tris(out_cs)], a.reach)
            k = np.nonzero((back < fwd) & np.isfinite(back))[0]
            if not k.size:
                continue
            old_pairs += 1
            own, _ = L.ray_hits(pos[sel[k]] - nrm[k] * 1e-4, -nrm[k], in_t, a.reach)
            own = own + 1e-4
            first = own < back[k] - 1e-4
            j = k[np.argmax(back[k])]
            print(f"| {inner} | {outer} | {k.size} | {np.median(own[np.isfinite(own)]) * 1000:.1f} | {np.median(back[k]) * 1000:.1f} | "
                  f"{int(first.sum())} of {k.size} | {np.round(pos[sel[j]], 3).tolist()} |")
    print(f"\npairs failing under the old rule: {old_pairs} of {len(layers) * (len(layers) - 1) // 2}")


if __name__ == "__main__":
    main()
