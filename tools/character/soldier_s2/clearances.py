"""Measure every row of SPEC "Layer order and clearances" on the dressed document
with layer_gaps.py's rule and print a table (min, 5th percentile, vertices under)."""
import argparse
import subprocess
import sys
import os

ROWS = [
    ("Hair over scalp", "body", "hair", 0.0015),
    ("Gloves over hand skin", "body", "gloves", 0.0025),
    ("Trousers over leg and hip skin", "body", "trousers", 0.006),
    ("Boots over trousers", "trousers", "boots", 0.004),
    ("Boot inside over ankle skin", "body", "boots", 0.010),
    ("Knee pads over trousers", "trousers", "knee_pads", 0.003),
    ("Coat over trousers", "trousers", "coat", 0.006),
    ("Coat over torso skin", "body", "coat", 0.012),
    ("Coat cuff over glove cuff", "gloves", "coat", 0.004),
    ("Belt over coat", "coat", "belt", 0.002),
    ("Armour inner over coat", "coat", "armour", 0.008),
    ("Pouches over armour (front centre)", "armour", "pouch_front_c", 0.0015),
    ("Pouches over armour (admin)", "armour", "pouch_admin", 0.0015),
    ("Pouches over armour (side l)", "armour", "pouch_side_l", 0.0015),
    ("Pouches over armour (side r)", "armour", "pouch_side_r", 0.0015),
    ("Pouches over armour (dump)", "armour", "pouch_dump", 0.0015),
    ("Hydration carrier over armour", "armour", "back", 0.002),
    ("Eyewear lens over face and eyes", "body", "eyewear_lens", 0.006),
    ("Eyewear temples over skin", "body", "temple_l", 0.0015),
    ("Eyewear temples over hair", "hair", "eyewear", 0.0015),
    ("Helmet shell over hair", "hair", "helmet_shell", 0.012),
    ("Helmet shell over skin", "body", "helmet_shell", 0.012),
    ("Chin strap over skin", "body", "chin_strap", 0.0015),
]


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("document", help="dressed document (JSON)")
    a = ap.parse_args()
    tool = os.path.join(os.path.dirname(__file__), "..", "layer_gaps.py")
    print("| Row | Minimum | Measured min | p5 | Vertices under |")
    print("|---|---:|---:|---:|---:|")
    for name, inner, outer, mn in ROWS:
        out = subprocess.run([sys.executable, "-I", tool, a.document, inner, outer, "--min", str(mn)], capture_output=True, text=True).stdout.splitlines()[0]
        f = dict(x.strip().rsplit(" ", 1) for x in out.split(":", 1)[1].replace(" mm", "").split(",") if x.strip()[0].isalpha())
        under = out.rsplit(":", 1)[1].strip()
        print(f"| {name} | {mn * 1000:.1f} mm | {f.get('min gap', '?')} mm | {f.get('p5', '?')} mm | {under} |")


if __name__ == "__main__":
    main()
