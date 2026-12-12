"""The AK build's shared frame and helpers (the kit is the M4's wkit.Doc).

Frame (DIMENSIONS.md): metres, +z forward along the bore, +y up, +x the
rifle's left; z 0 is the receiver's rear face and y 0 the bore axis. The
outlines below are in millimetres from the primary photograph's landmarks
(references/landmarks.json) and the dimension sheet; `mm` converts them.
"""
import os
import sys

sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), "../../m4/build"))
from wkit import Doc  # noqa: E402

# Steel finishes and furniture.
BLUED, PAINT, MACH = "blued_steel", "painted_steel", "machined_steel"
LAM, PLAIN, BAKE, GLASS, RUB = "wood_laminate", "wood_plain", "bakelite", "glass_lens", "rubber"
INTERIOR, MARK = "receiver_interior", "stamped_marking"

# Receiver and bolt, mm.
REC_HALF = 15.5          # receiver outer half width
WALL = 1.2               # sheet thickness of the stamped receiver
IN_HALF = REC_HALF - WALL
REC_BOT, REC_TOP = -29.5, 15.0
REC_FRONT = 254.0
PORT = (170.0, 224.0, -9.5)  # ejection port: rear, front, bottom (top is the wall top)
MAGWELL = (145.8, 207.6)     # floor opening over the magazine
BOLT_FACE = 211.6            # at rest; the chamber mouth face is at 212
TRAVEL = 0.098               # bolt carrier stroke, m
SEAT = (146.7, -27.7)        # magazine socket: the back of the magazine body at the receiver's bottom line
MAG_PIVOT = (205.0, -25.0)   # the front lug the magazine rocks about
GRIP_R = (12.0, -100.0)
FOREGRIP_L = (42.0, -93.0, 300.0)  # x, y, z of the off hand's socket on the lower handguard (skel4: 3 cm back from 330, where the soldier's aim reaches it)
NOTCH = (227.6, 46.5)        # rear sight notch bottom (the iron sight line)
POST = (601.5, 46.0)         # front sight post tip


def mm(points):
    return [[round(z / 1000.0, 6), round(y / 1000.0, 6)] for z, y in points]


def m(v):
    return round(v / 1000.0, 6)


def xy(points):
    """A cross-section [[x, y]] in mm to metres."""
    return [[round(x / 1000.0, 6), round(y / 1000.0, 6)] for x, y in points]


def mirror_x(points):
    return [[-x, y] for x, y in reversed(points)]


def socket(d, name, pos_mm, bone="weapon", rotation=None):
    c = {"command": "set_socket", "name": name, "position": [m(v) for v in pos_mm]}
    if bone:
        c["bone"] = bone
    if rotation:
        c["rotation"] = rotation
    d.cmds.append(c)


def rivet(d, part, z, y, side, r=2.2, h=0.9):
    """A domed rivet head on a receiver side (side +1 left, -1 right)."""
    x = side * REC_HALF
    prof = [[0, 0], [m(r), 0], [m(r) * 0.85, m(h) * 0.6], [m(r) * 0.45, m(h)], [0, m(h)]]
    d.lathe(part, prof, [round(x / 1000.0, 6), m(y), m(z)], 24, 8, axis="x" if side > 0 else "-x")
