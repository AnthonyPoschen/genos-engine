"""Print the face count of each clothing and kit part of the dressed document
against its LOW budget (assets/source/soldier/SPEC.md), with the ±10 % gate."""
import argparse
import json

BUDGET = {
    "hair": 1200, "coat": 7500, "trousers": 6000, "boots": 4400, "gloves": 2800,
    "armour": 6000, "pouches": 4500, "helmet": 4000, "eyewear": 600, "knee_pads": 800,
    "belt_holster": 1500, "hydration": 1000,
}
GROUP = {"belt": "belt_holster", "holster": "belt_holster", "back": "hydration"}


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("document", help="dressed document (JSON)")
    a = ap.parse_args()
    m = json.load(open(a.document))["mesh"]
    parts = {p["name"]: p for p in m["parts"]}

    def tree(n):
        out = set(parts[n]["vertices"])
        for k, p in parts.items():
            if p.get("parent") == n:
                out |= tree(k)
        return out

    count = {}
    for n, p in parts.items():
        if p.get("parent") is not None or n == "body":
            continue
        vs = tree(n)
        key = "pouches" if n.startswith("pouch_") else GROUP.get(n, n)
        count[key] = count.get(key, 0) + sum(1 for f in m["faces"] if all(v in vs for v in f[1]))
    total = 0
    for k, n in sorted(count.items()):
        bud = BUDGET.get(k)
        total += n
        verdict = "" if bud is None else ("ok" if abs(n - bud) <= 0.1 * bud else "OUT")
        print(f"{k:14s} {n:6d} / {bud if bud else '-':>6} {verdict}")
    print(f"{'kit total':14s} {total:6d}")


if __name__ == "__main__":
    main()
