"""Render each slot's part alone (3/4 view, framed on the part) into one contact sheet."""
import argparse
import json
import subprocess

from PIL import Image, ImageDraw


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("document", help="dressed document (JSON)")
    ap.add_argument("out", help="contact sheet PNG")
    ap.add_argument("--mesh-do", default="../../target/release/examples/mesh_do", help="mesh_do binary")
    a = ap.parse_args()
    d = json.load(open(a.document))
    m = d["mesh"]
    pos = {v[0]: v[1:] for v in m["vertices"]}
    parts = {p["name"]: p for p in m["parts"]}

    def tree(n):
        out = set(parts[n]["vertices"])
        for k, p in parts.items():
            if p.get("parent") == n:
                out |= tree(k)
        return out

    names = []
    for s in sorted(m["slots"], key=lambda s: (s["order"], s["name"])):
        for o in s["options"]:
            names += [(s["name"], p) for p in o["parts"]]
    cmds, tiles = [], []
    for k, (slot, part) in enumerate(names):
        ps = [pos[v] for v in tree(part)]
        lo = [min(p[i] for p in ps) for i in range(3)]
        hi = [max(p[i] for p in ps) for i in range(3)]
        c = [(lo[i] + hi[i]) / 2 for i in range(3)]
        ext = max(hi[i] - lo[i] for i in range(3)) * 0.6 + 0.01
        f = f"slot_{k:02d}.png"
        cmds.append({"command": "render_view", "part": part, "yaw": 35, "size": 500, "center": c, "extent": ext, "png": f})
        tiles.append((f, f"{slot}: {part}"))
    subprocess.run([a.mesh_do, a.document, json.dumps(cmds), "--no-save"], check=True, capture_output=True)
    cols = 5
    rows = (len(tiles) + cols - 1) // cols
    W = Image.new("RGB", (cols * 300, rows * 300))
    for k, (f, label) in enumerate(tiles):
        im = Image.open(f).convert("RGB").resize((300, 300))
        ImageDraw.Draw(im).text((6, 6), label, fill=(255, 220, 120))
        W.paste(im, ((k % cols) * 300, (k // cols) * 300))
    W.save(a.out)
    print(f"{len(tiles)} slot parts")


if __name__ == "__main__":
    main()
