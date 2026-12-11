"""m4_attach.py NAME LOD OUT.json: one M4 attachment as a mesh_do command list.

Each attachment is its own document with its origin at the rifle socket of
its slot (DIMENSIONS.md): optic +y up from the rail top, muzzle +z forward from
the crown shoulder, foregrip -y down from the bottom rail, rail_side +x out
from the left rail, magazine -y down from the top of the well. A foregrip
carries its own foregrip_l socket (where the off hand holds it).
"""
import math
import sys

from wkit import Doc, Y, Z

name, lod, out = sys.argv[1], sys.argv[2], sys.argv[3]
d = Doc(lod)
d.marking_part = name + "_markings"
hi = d.hi
ANOD, PARK, PAINT, POLY, GLASS, RUB = "anodized_aluminium", "parkerized_steel", "painted_steel", "polymer_black", "glass_lens", "rubber"


def mirror_x(outline):
    return [[-x, y] for x, y in reversed(outline)]


def mirror_y(outline):
    return [[x, -y] for x, y in reversed(outline)]


# A clamp jaw's cross-section [[x, y], ...] on a rail under it (y up from the
# teeth tops): it closes on the dovetail face from its foot (x 10.6 mm, 3 mm
# down) to the tooth top (x 9.8 mm).
JAW_UP = [[0.0106, -0.003], [0.0132, -0.003], [0.0132, 0.0045], [0.0098, 0.0045], [0.0098, 0.0]]
# The same on a rail item (+x out from the rail face, y along the rail's width).
JAW_SIDE = [[-0.0028, 0.0106], [0.0, 0.0098], [0.0015, 0.0098], [0.0015, 0.0132], [-0.0028, 0.0132]]


def side_clamp(part, z0, z1):
    """A rail item's mount: a 1 mm plate on the rail face and two jaws on the dovetail."""
    d.prism("%s" % part, [[z0, -0.0132], [z1, -0.0132], [z1, 0.0132], [z0, 0.0132]], 0.0015, x=0.00075, bevel=0.0004, seg=2)
    d.prism_xy(part + "_jaw_a", JAW_SIDE, z1 - z0, z0=z0, bevel=0.0003, seg=2)
    d.prism_xy(part + "_jaw_b", mirror_y(JAW_SIDE), z1 - z0, z0=z0, bevel=0.0003, seg=2)
    d.part(part + "_jaw_a", None, part)
    d.part(part + "_jaw_b", None, part)


def rail_clamp(part, z0, z1, height=0.009, width=0.026):
    """A Picatinny clamp: a block over the rail with dovetail jaws below."""
    d.bbox(part, [-width / 2, 0.0035, z0], [width / 2, height, z1], 0.0008)
    # The jaws reach 3 mm under the teeth tops and close on the dovetail's
    # faces (21.2 mm across at its foot, 19.6 mm at the tops).
    d.prism_xy(part + "_jaw_l", JAW_UP, z1 - z0, z0=z0, bevel=0.0004, seg=2)
    d.prism_xy(part + "_jaw_r", mirror_x(JAW_UP), z1 - z0, z0=z0, bevel=0.0004, seg=2)
    d.part(part + "_jaw_l", None, part)
    d.part(part + "_jaw_r", None, part)


def knob(part, centre, axis, r, length, ribs=24):
    """A knurled thumb knob: a short drum with ribs round it."""
    d.lathe(part, [[0, 0], [r * 0.9, 0], [r, length * 0.15], [r, length * 0.85], [r * 0.9, length], [0, length]], centre, 48, 10, axis)
    if hi:
        ax = {"x": 0, "-x": 0, "y": 1, "z": 2}[axis.strip("-")]
        sgn = -1 if axis.startswith("-") else 1
        for k in range(ribs):
            a = 2 * math.pi * k / ribs
            p = list(centre)
            o = [i for i in range(3) if i != ax]
            p[o[0]] += r * math.cos(a)
            p[o[1]] += r * math.sin(a)
            lo = list(p)
            hi_ = list(p)
            lo[ax] += sgn * length * 0.2
            hi_[ax] += sgn * length * 0.8
            for j in o:
                lo[j] -= 0.0005
                hi_[j] += 0.0005
            d.box(part + "_rib", [min(a_, b_) for a_, b_ in zip(lo, hi_)], [max(a_, b_) for a_, b_ in zip(lo, hi_)])
        d.part(part + "_rib", None, part)


def arc(r_in, r_out, a0, a1, steps=8):
    """A ring sector cross-section [[x, y], ...] about the origin (counter-clockwise)."""
    outer = [[r_out * math.cos(a0 + (a1 - a0) * i / steps), r_out * math.sin(a0 + (a1 - a0) * i / steps)] for i in range(steps + 1)]
    inner = [[r_in * math.cos(a1 - (a1 - a0) * i / steps), r_in * math.sin(a1 - (a1 - a0) * i / steps)] for i in range(steps + 1)]
    return [[round(x, 6), round(y, 6)] for x, y in outer + inner]


def lens(part, centre, r, axis="z"):
    d.cyl(part, r, 0.0012, centre, axis=axis, seg_hi=64, seg_lo=12)


mats = {}

if name == "optic_acog":
    # TA31 (M150 RCO): 148 mm body, 49 mm bell, axis 34 mm over the rail.
    ay = 0.034
    prof = [[0, -0.074], [0.0175, -0.074], [0.019, -0.071], [0.019, -0.052], [0.0165, -0.046], [0.0165, 0.02], [0.021, 0.034], [0.0245, 0.05], [0.0245, 0.072], [0.023, 0.074], [0, 0.074]]
    d.lathe("acog_body", [[r, z + 0.074] for r, z in prof], [0, ay, -0.074], 128, 16)
    d.lathe("acog_eyepiece_ring", [[0.0195, 0], [0.0205, 0.001], [0.0205, 0.012], [0.0195, 0.013]], [0, ay, -0.074], 96, 12)
    d.lathe("acog_turret_top", [[0, 0], [0.011, 0], [0.011, 0.007], [0.0095, 0.009], [0, 0.009]], [0, ay + 0.0155, -0.006], 64, 10, axis="y")
    d.lathe("acog_turret_right", [[0, 0], [0.011, 0], [0.011, 0.007], [0.0095, 0.009], [0, 0.009]], [-0.0155, ay, -0.006], 64, 10, axis="-x")
    d.bbox("acog_fiber_housing", [-0.006, ay + 0.016, -0.03], [0.006, ay + 0.024, 0.045], 0.001)
    d.cyl("acog_fiber", 0.0022, 0.07, [0, ay + 0.026, -0.028], seg_hi=24)
    # Flat-top mount with two thumb nuts on the left.
    d.prism("acog_mount", [[-0.03, 0.0035], [0.032, 0.0035], [0.032, 0.012], [0.02, 0.021], [-0.02, 0.021], [-0.03, 0.012]], 0.024, bevel=0.0012)
    rail_clamp("acog_clamp", -0.03, 0.032)
    for zz in (-0.016, 0.018):
        knob("acog_thumb_nut_%d" % int(zz * 1000), [0.012, 0.0075, zz], "x", 0.0075, 0.007)
    lens("acog_lens_front", [0, ay, 0.0738], 0.0215)
    lens("acog_lens_rear", [0, ay, -0.0752], 0.0155)
    mats = {"acog_body": ANOD, "acog_eyepiece_ring": RUB, "acog_mount": ANOD, "acog_clamp": ANOD, "acog_lens_front": GLASS, "acog_lens_rear": GLASS, "acog_fiber": "polymer_tan"}
    d.stamp("acog_body", "RCO", -0.0168, -1, 0.002, ay - 0.003, 0.0022)
    d.stamp("acog_body", "4X32", -0.0168, -1, 0.002, ay - 0.007, 0.0022)

elif name == "optic_red_dot":
    # Aimpoint CompM2 (M68 CCO): 30 mm tube, 38 mm bells, 129 mm, axis 29 mm over the rail.
    ay = 0.029
    prof = [[0, 0], [0.0175, 0], [0.019, 0.003], [0.019, 0.028], [0.015, 0.034], [0.015, 0.095], [0.019, 0.101], [0.019, 0.126], [0.0175, 0.129], [0, 0.129]]
    d.lathe("red_dot_body", prof, [0, ay, -0.042], 128, 16)
    d.lathe("red_dot_turret_top", [[0, 0], [0.0105, 0], [0.0105, 0.014], [0.0095, 0.016], [0, 0.016]], [0, ay + 0.0145, 0.022], 64, 10, axis="y")
    d.bbox("red_dot_top_housing", [-0.009, ay + 0.012, 0.0], [0.009, ay + 0.024, 0.042], 0.002)
    d.lathe("red_dot_turret_right", [[0, 0], [0.0095, 0], [0.0095, 0.009], [0, 0.009]], [-0.0145, ay, 0.022], 64, 10, axis="-x")
    knob("red_dot_dial", [0.0145, ay, 0.022], "x", 0.0105, 0.012)
    # Ring mount (one wide ring) and a spacer base to the rail.
    d.lathe("red_dot_ring", [[0.0152, 0], [0.019, 0], [0.019, 0.022], [0.0152, 0.022]], [0, ay, 0.01], 96, 14, closed=False)
    d.bbox("red_dot_ring_base", [-0.011, 0.0035, 0.01], [0.011, ay - 0.012, 0.032], 0.001)
    d.bbox("red_dot_ring_cap", [-0.004, ay + 0.017, 0.012], [0.004, ay + 0.021, 0.03], 0.0006)
    rail_clamp("red_dot_clamp", 0.0, 0.042)
    knob("red_dot_thumb_screw", [0.013, 0.007, 0.021], "x", 0.0065, 0.008)
    lens("red_dot_lens_front", [0, ay, 0.0868], 0.0172)
    lens("red_dot_lens_rear", [0, ay, -0.0432], 0.0172)
    mats = {"red_dot_body": ANOD, "red_dot_top_housing": ANOD, "red_dot_ring": ANOD, "red_dot_ring_base": ANOD, "red_dot_ring_cap": ANOD, "red_dot_clamp": ANOD, "red_dot_lens_front": GLASS, "red_dot_lens_rear": GLASS}

elif name == "optic_holographic":
    # EOTech 553 style: 124 x 49 x 71 mm, window 33 x 26 mm, hood at the rear.
    d.prism("holo_base", [[-0.062, 0.0035], [0.062, 0.0035], [0.062, 0.022], [0.05, 0.028], [-0.062, 0.028]], 0.04, bevel=0.002)
    d.prism("holo_battery", [[0.015, 0.022], [0.062, 0.022], [0.062, 0.04], [0.05, 0.046], [0.015, 0.046]], 0.034, bevel=0.003)
    # The hood: two side walls and a top bar around the window.
    for side in (1, -1):
        d.prism("holo_hood_%d" % side, [[-0.062, 0.022], [-0.008, 0.022], [-0.008, 0.06], [-0.03, 0.071], [-0.062, 0.071]], 0.007, x=side * 0.0205, bevel=0.0015)
    d.prism("holo_hood_top", [[-0.062, 0.062], [-0.02, 0.064], [-0.03, 0.071], [-0.062, 0.071]], 0.048, bevel=0.0015)
    d.bbox("holo_window_frame", [-0.0175, 0.027, -0.045], [0.0175, 0.058, -0.04], 0.0008)
    d.box("holo_window", [-0.0165, 0.029, -0.0425], [0.0165, 0.056, -0.0415])
    for k, zz in enumerate((0.0, 0.009, 0.018)):
        d.cyl("holo_button_%d" % k, 0.003, 0.002, [-0.0172, 0.016, zz], axis="-x", seg_hi=24)
    rail_clamp("holo_clamp", -0.05, 0.05)
    d.prism("holo_lever", [[-0.01, 0.004], [0.03, 0.006], [0.03, 0.011], [-0.01, 0.01]], 0.003, x=0.0215, bevel=0.0006, seg=2)
    mats = {"holo_base": ANOD, "holo_battery": ANOD, "holo_hood_1": ANOD, "holo_hood_-1": ANOD, "holo_hood_top": ANOD, "holo_window_frame": ANOD, "holo_window": GLASS, "holo_clamp": ANOD, "holo_lever": PARK}

elif name == "optic_mini_reflex":
    # A generic open-emitter micro reflex sight (no maker's shape): a low box
    # body 45 x 26 x 30 mm on a flat Picatinny clamp with one cross-bolt, a
    # thin rectangular hood round one window that leans 12 degrees forward,
    # open at the back, the emitter at the rear of the base, and two
    # brightness buttons on the right side. Amber-coated window, red dot.
    rail_clamp("mrs_clamp", -0.0225, 0.0225, height=0.006, width=0.026)
    # The cross-bolt lies in the rail slot under the socket (slots at 2.5 mm
    # + 10 mm k on the M4's rails and on the offset mount's rail).
    d.cyl("mrs_cross_bolt", 0.0013, 0.031, [-0.0155, -0.0012, 0.0025], axis="x", seg_hi=24, seg_lo=8)
    for side in (1, -1):
        d.cyl("mrs_cross_bolt_head_%d" % side, 0.0028, 0.0014, [side * 0.0132, -0.0012, 0.0025], axis="x" if side > 0 else "-x", seg_hi=24, seg_lo=8)
    d.bbox("mrs_body", [-0.0125, 0.006, -0.0225], [0.0125, 0.0155, 0.0225], 0.002)
    LENS_Y, LENS_Z, TILT = 0.0228, 0.008, 12.0
    t = math.radians(TILT)

    def tilted(part, size, v, w):
        """A box in the window's frame (v up the window, w along its normal), tilted forward."""
        c = [0.0, LENS_Y + v * math.cos(t) - w * math.sin(t), LENS_Z + v * math.sin(t) + w * math.cos(t)]
        d._add(part, {"kind": "cuboid", "size": size}, c, [TILT, 0, 0])

    # The hood: two posts and a top bar round a 20 x 13 mm window, on the body.
    for side in (1, -1):
        d._add("mrs_hood", {"kind": "cuboid", "size": [0.0025, 0.0165, 0.0055]}, [side * 0.01125, LENS_Y - 0.0002, LENS_Z + 0.0003], [TILT, 0, 0])
    tilted("mrs_hood", [0.025, 0.0025, 0.0055], 0.0080, 0.0)
    tilted("mrs_lens", [0.0201, 0.0150, 0.0010], 0.0, 0.0)
    # The red dot on the back of the window, where the emitter puts it.
    tilted("mrs_dot", [0.0011, 0.0011, 0.0003], 0.0, -0.00065)
    d.bbox("mrs_emitter", [-0.0035, 0.0155, -0.0200], [0.0035, 0.0185, -0.0130], 0.0006)
    for k, zz in enumerate((-0.0100, 0.0040)):
        d.cyl("mrs_button_%d" % k, 0.0024, 0.0013, [-0.0125, 0.0108, zz], axis="-x", seg_hi=24, seg_lo=8)
    mats = {"mrs_clamp": ANOD, "mrs_body": ANOD, "mrs_hood": ANOD, "mrs_lens": "lens_amber", "mrs_dot": "reticle_red", "mrs_emitter": GLASS,
            "mrs_button_0": RUB, "mrs_button_1": RUB, "mrs_cross_bolt": PARK, "mrs_cross_bolt_head_1": PARK, "mrs_cross_bolt_head_-1": PARK}

elif name == "offset_mount":
    # A 45 degree offset mount: a clamp on the rifle's top rail (one
    # cross-bolt in a slot) and an arm that holds a short Picatinny section
    # turned 45 degrees about the bore to the right (-x). Its socket
    # `offset_optic` is on the canted rail's teeth top, +y out of the rail
    # (rotation [0, 0, 45]); an optic sits on it as on the top rail.
    rail_clamp("om_clamp", -0.014, 0.030, height=0.008, width=0.026)
    d.cyl("om_cross_bolt", 0.0013, 0.031, [-0.0155, -0.0012, 0.0025], axis="x", seg_hi=24, seg_lo=8)
    for side in (1, -1):
        d.cyl("om_cross_bolt_head_%d" % side, 0.0028, 0.0014, [side * 0.0132, -0.0012, 0.0025], axis="x" if side > 0 else "-x", seg_hi=24, seg_lo=8)
    P = (-0.0355, 0.0235)
    c45 = math.sqrt(0.5)

    def cant(u, v):
        """The canted rail's frame (u across, v out of the rail) to the mount's x, y."""
        return [round(P[0] + u * c45 - v * c45, 6), round(P[1] + u * c45 + v * c45, 6)]

    def ccw(poly):
        area = sum(a[0] * b[1] - b[0] * a[1] for a, b in zip(poly, poly[1:] + poly[:1]))
        return poly if area > 0 else poly[::-1]

    # The arm: from the clamp's top to under the canted rail, kept out of the
    # top optic's view (21.5 mm about its axis, 34 mm over the rail).
    arm = [[0.010, 0.0035], [-0.013, 0.0035], cant(-0.012, -0.012), cant(-0.012, -0.0055), cant(0.012, -0.0055), [-0.013, 0.014], [0.010, 0.009]]
    d.prism_xy("om_arm", ccw(arm), 0.044, z0=-0.014, bevel=0.0008, seg=2)
    core = [cant(u, v) for u, v in [[-0.0078, -0.0055], [0.0078, -0.0055], [0.0078, -0.0027], [-0.0078, -0.0027]]]
    d.prism_xy("om_rail", ccw(core), 0.0665, z0=-0.0235, bevel=0.0004, seg=2)
    tooth = [[-0.0106, -0.003], [-0.0078, -0.003], [-0.0078, -0.0043], [0.0078, -0.0043], [0.0078, -0.003], [0.0106, -0.003], [0.0098, 0.0], [-0.0098, 0.0]]
    d.prism_xy("om_rail_teeth", ccw([cant(u, v) for u, v in tooth]), 0.00477, z0=-0.014885, bevel=0.0008, seg=2)
    d.array_last(5, [0, 0, 0.01])
    d.cmds.append({"command": "set_socket", "name": "offset_optic", "position": [P[0], P[1], 0.0], "rotation": [0, 0, 45]})
    mats = {"om_clamp": ANOD, "om_arm": ANOD, "om_rail": ANOD, "om_rail_teeth": ANOD, "om_cross_bolt": PARK}

elif name == "riser_mount":
    # A low riser for a micro reflex on the top rail: a clamp, a block and a
    # Picatinny section 14.5 mm over the rifle's rail (teeth top). Its socket
    # `riser_optic` is on the teeth top. It lifts the dot's line clear of a
    # light or laser on the handguard's top rail.
    H = 0.0145
    rail_clamp("rm_clamp", -0.022, 0.022, height=0.006, width=0.026)
    d.cyl("rm_cross_bolt", 0.0013, 0.031, [-0.0155, -0.0012, 0.0025], axis="x", seg_hi=24, seg_lo=8)
    for side in (1, -1):
        d.cyl("rm_cross_bolt_head_%d" % side, 0.0028, 0.0014, [side * 0.0132, -0.0012, 0.0025], axis="x" if side > 0 else "-x", seg_hi=24, seg_lo=8)
    d.bbox("rm_block", [-0.012, 0.0055, -0.022], [0.012, H - 0.0054, 0.022], 0.0012)
    d.prism_xy("rm_rail", [[-0.0078, H - 0.0055], [0.0078, H - 0.0055], [0.0078, H - 0.0027], [-0.0078, H - 0.0027]], 0.044, z0=-0.022, bevel=0.0004, seg=2)
    tooth = [[-0.0106, H - 0.003], [-0.0078, H - 0.003], [-0.0078, H - 0.0043], [0.0078, H - 0.0043], [0.0078, H - 0.003], [0.0106, H - 0.003], [0.0098, H], [-0.0098, H]]
    d.prism_xy("rm_rail_teeth", tooth, 0.00477, z0=-0.014885, bevel=0.0008, seg=2)
    d.array_last(3, [0, 0, 0.01])
    d.cmds.append({"command": "set_socket", "name": "riser_optic", "position": [0.0, H, 0.0]})
    mats = {"rm_clamp": ANOD, "rm_block": ANOD, "rm_rail": ANOD, "rm_rail_teeth": ANOD, "rm_cross_bolt": PARK}

elif name == "optic_iron":
    # Rear BUIS, raised: base 32 mm long, aperture 34 mm over the rail, at rifle z -0.05.
    z0 = -0.10
    rail_clamp("buis_clamp", z0 - 0.016, z0 + 0.016, height=0.008, width=0.024)
    d.prism("buis_leaf", [[z0 - 0.006, 0.008], [z0 + 0.006, 0.008], [z0 + 0.004, 0.042], [z0 - 0.004, 0.042]], 0.024, bevel=0.0008)
    for side in (1, -1):
        d.prism("buis_ear_%d" % side, [[z0 - 0.005, 0.03], [z0 + 0.005, 0.03], [z0 + 0.004, 0.046], [z0 - 0.004, 0.046]], 0.004, x=side * 0.009, bevel=0.0006, seg=2)
    d.lathe("buis_aperture", [[0.0012, 0], [0.0045, 0], [0.0045, 0.004], [0.0012, 0.004]], [0, 0.034, z0 - 0.002], 48, 10, closed=False)
    knob("buis_windage", [-0.012, 0.024, z0], "-x", 0.006, 0.006)
    mats = {"buis_clamp": ANOD, "buis_leaf": ANOD, "buis_ear_1": ANOD, "buis_ear_-1": ANOD, "buis_aperture": PARK}

elif name == "muzzle_flash_hider":
    # A2 birdcage: 22.4 mm, 46.5 mm long, five slots over the top, bottom closed.
    d.lathe("fh_collar", [[0.0035, 0], [0.0098, 0], [0.0112, 0.002], [0.0112, 0.012], [0.0035, 0.012]], [0, 0, 0], 96, 14, closed=False)
    d.lathe("fh_crown", [[0.0035, 0.0395], [0.0112, 0.0395], [0.0112, 0.0445], [0.0102, 0.0465], [0.0035, 0.0465]], [0, 0, 0], 96, 14, closed=False)
    d.lathe("fh_bore", [[0.0035, 0.012], [0.0048, 0.012], [0.0048, 0.0395], [0.0035, 0.0395]], [0, 0, 0], 48, 10, closed=False)
    if True:  # both levels: the five slots are real openings on the game mesh too
        # Bars between five top slots, and the closed bottom.
        slot = math.radians(14)
        centres = [math.radians(90 + k * 36) for k in (-2, -1, 0, 1, 2)]
        edges = []
        for c in centres:
            edges += [c - slot / 2, c + slot / 2]
        a = math.radians(90 - 72 - 7) - slot / 2 + slot  # end of the first bar below the slots
        bars = [(edges[i * 2 + 1], edges[i * 2 + 2]) for i in range(4)]
        bars.append((edges[-1], edges[0] + 2 * math.pi))
        for k, (a0, a1) in enumerate(bars):
            d.prism_xy("fh_bar_%d" % k, arc(0.0088, 0.0112, a0, a1, 10 if k == 4 else 3), 0.0275, z0=0.012, bevel=0.0004, seg=2)
    else:
        d.lathe("fh_cage", [[0.0035, 0.012], [0.0112, 0.012], [0.0112, 0.0395], [0.0035, 0.0395]], [0, 0, 0], 12, 12, closed=False)
    mats = {n: PARK for n in ("fh_collar", "fh_crown", "fh_bore", "fh_cage")}

elif name == "muzzle_suppressor":
    # QDSS-NT4 style: 38.1 mm, 165 mm, starts 10 mm behind the crown shoulder.
    prof = [[0.0115, -0.010], [0.0175, -0.010], [0.019, -0.007], [0.019, 0.152], [0.0182, 0.155], [0.0055, 0.155], [0.0055, 0.150], [0.0115, 0.150]]
    d.lathe("sup_body", prof, [0, 0, 0], 128, 16, closed=True)
    d.lathe("sup_collar", [[0.0185, -0.012], [0.0198, -0.012], [0.0198, 0.022], [0.0185, 0.022]], [0, 0, 0], 128, 16, closed=True)
    if hi:
        for k in range(40):
            a = 2 * math.pi * k / 40
            cx, cy = 0.0199 * math.cos(a), 0.0199 * math.sin(a)
            d.box("sup_collar_rib", [cx - 0.0005, cy - 0.0005, -0.008], [cx + 0.0005, cy + 0.0005, 0.018])
        d.part("sup_collar_rib", None, "sup_collar")
        d.lathe("sup_latch", [[0, 0], [0.003, 0], [0.003, 0.012], [0, 0.012]], [0, -0.0205, 0.0], 24, 6, axis="z")
        for r in (0.009, 0.0135):
            d.lathe("sup_cap_ring_%d" % int(r * 1e4), [[r - 0.0006, 0.1555], [r + 0.0006, 0.1555], [r + 0.0006, 0.1562], [r - 0.0006, 0.1562]], [0, 0, 0], 96, 12, closed=True)
        d.stamp("sup_body", "5.56 NATO", -0.0188, -1, 0.07, -0.0015, 0.004)
    # The rear bushing closes the gap between the bore and the barrel (r 8.3 mm behind the crown).
    d.lathe("sup_bushing", [[0.0083, -0.0115], [0.0116, -0.0115], [0.0116, -0.004], [0.0083, -0.004]], [0, 0, 0], 96, 16, closed=True)
    mats = {"sup_body": PAINT, "sup_collar": PAINT, "sup_latch": PARK, "sup_bushing": PARK}

elif name == "foregrip_vertical":
    # 32 mm by 106 mm grip under a 43 mm clamp; finger grooves; a cap.
    rail_clamp_y = 0.0
    d.bbox("vg_clamp", [-0.013, -0.011, -0.0215], [0.013, -0.0035, 0.0215], 0.001)
    d.prism_xy("vg_jaw_l", mirror_y(JAW_UP), 0.043, z0=-0.0215, bevel=0.0004, seg=2)
    d.prism_xy("vg_jaw_r", mirror_x(mirror_y(JAW_UP)), 0.043, z0=-0.0215, bevel=0.0004, seg=2)
    prof = [[0, 0]]
    for k in range(25):
        h = 0.106 * k / 24
        r = 0.0155 + (0.0012 * math.sin(h / 0.106 * 4 * math.pi) if hi else 0.0) - 0.001 * (h / 0.106)
        prof.append([round(r, 6), round(h, 6)])
    prof.append([0, 0.106])
    # The grip hangs down: a lathe along -y from the clamp.
    d.lathe("vg_body", [[r, h] for r, h in prof], [0, -0.117, 0], 64, 12, axis="y")
    d.lathe("vg_cap", [[0, 0], [0.0158, 0], [0.0158, 0.005], [0.014, 0.007], [0, 0.007]], [0, -0.124, 0], 64, 12, axis="y")
    knob("vg_clamp_knob", [0.013, -0.007, 0.0], "x", 0.0065, 0.008)
    if hi:
        for k in range(12):
            a = 2 * math.pi * k / 12
            d.box("vg_rib", [0.0153 * math.cos(a) - 0.0007, -0.09, 0.0153 * math.sin(a) - 0.0007], [0.0153 * math.cos(a) + 0.0007, -0.03, 0.0153 * math.sin(a) + 0.0007])
        d.part("vg_rib", None, "vg_body")
    mats = {"vg_clamp": POLY, "vg_jaw_l": POLY, "vg_jaw_r": POLY, "vg_body": POLY, "vg_cap": RUB}
    d.cmds.append({"command": "set_socket", "name": "foregrip_l", "position": [0, -0.065, 0]})

elif name == "foregrip_angled":
    # AFG style: 104 mm long, 32 mm deep at the rear, clamps the bottom rail.
    out_ = [[-0.052, 0.0], [0.052, 0.0], [0.052, -0.006], [0.02, -0.012], [-0.03, -0.026], [-0.05, -0.032], [-0.056, -0.028], [-0.056, -0.004]]
    d.prism("afg_body", out_, 0.028, bevel=0.005, seg=5)
    d.prism_xy("afg_jaw_l", mirror_y(JAW_UP), 0.09, z0=-0.045, bevel=0.0004, seg=2)
    d.prism_xy("afg_jaw_r", mirror_x(mirror_y(JAW_UP)), 0.09, z0=-0.045, bevel=0.0004, seg=2)
    for k, zz in enumerate((-0.035, 0.035)):
        d.cyl("afg_screw_%d" % k, 0.0022, 0.0285, [-0.01425, -0.0048, zz], axis="x", seg_hi=24)
        d.screw_head("afg_screw_%d" % k, [0.0142, -0.0048, zz], "x")
    mats = {"afg_body": POLY, "afg_jaw_l": POLY, "afg_jaw_r": POLY, "afg_screw_0": PARK, "afg_screw_1": PARK}
    d.cmds.append({"command": "set_socket", "name": "foregrip_l", "position": [0, -0.022, -0.02]})

elif name == "rail_laser":
    # AN/PEQ-2A style: 165 x 50 x 26.5 mm with its clamp, +x out from the rail.
    # The same document serves rail_side and rail_side_r. It is too long for
    # rail_top next to the offset mount: rail_top uses rail_laser_compact.
    cx = 0.0135
    d.prism("peq_body", [[-0.074, -0.025], [0.063, -0.025], [0.074, -0.012], [0.074, 0.02], [0.065, 0.025], [-0.074, 0.025]], 0.025, x=cx, bevel=0.003, seg=4)
    for k, (yy, r) in enumerate(((0.011, 0.0085), (-0.008, 0.0105))):
        d.lathe("peq_emitter_%d" % k, [[0, 0], [r, 0], [r, 0.011], [r - 0.0012, 0.012], [0, 0.012]], [cx, yy, 0.066], 64, 12)
        lens("peq_lens_%d" % k, [cx, yy, 0.0782], r - 0.0018)
    knob("peq_mode_switch", [cx, 0.025, -0.02], "y", 0.009, 0.007)
    d.lathe("peq_battery_cap", [[0, 0], [0.0105, 0], [0.0105, 0.011], [0.009, 0.0125], [0, 0.0125]], [cx, 0.0, -0.0865], 64, 12)
    side_clamp("peq_mount", -0.03, 0.03)
    for k in range(6):
        d.bbox("peq_adjuster_%d" % k, [0.0255, 0.012 + 0.003 * (k % 2), -0.06 + k * 0.006], [0.0272, 0.016 + 0.003 * (k % 2), -0.056 + k * 0.006], 0.0003) if hi else None
    d.stamp("peq_body", "AN/PEQ-2A", 0.026, 1, 0.0, -0.016, 0.004)
    mats = {"peq_body": POLY, "peq_emitter_0": POLY, "peq_emitter_1": POLY, "peq_lens_0": GLASS, "peq_lens_1": GLASS, "peq_mode_switch": RUB, "peq_battery_cap": POLY, "peq_mount": ANOD}

elif name == "rail_laser_compact":
    # A generic compact aiming laser for the handguard's top rail (slot
    # rail_top): 85 x 42 x 22 mm, +x out from the rail, the body all forward
    # of the origin. On the top rail socket it holds rail slots 8 to 11 and
    # its body runs from 0 to 85 mm ahead of the socket: clear of the 45
    # degree offset mount on rail slots 0 to 4 and 5 mm behind the front
    # sight base. The full size laser (rail_laser, 165 mm) needs the whole
    # top rail; it stays on the side rails.
    cx = 0.012
    d.prism("cl_body", [[0.0, -0.021], [0.073, -0.021], [0.082, -0.012], [0.082, 0.017], [0.078, 0.021], [0.0, 0.021]], 0.022, x=cx, bevel=0.0025, seg=4)
    for k, (yy, r) in enumerate(((0.009, 0.0065), (-0.008, 0.0075))):
        d.lathe("cl_emitter_%d" % k, [[0, 0], [r, 0], [r, 0.007], [r - 0.001, 0.008], [0, 0.008]], [cx, yy, 0.076], 64, 12)
        lens("cl_lens_%d" % k, [cx, yy, 0.0842], r - 0.0015)
    knob("cl_mode_switch", [cx, 0.021, 0.012], "y", 0.0075, 0.006)
    d.lathe("cl_battery_cap", [[0, 0], [0.0085, 0], [0.0085, 0.005], [0.0072, 0.006], [0, 0.006]], [cx, -0.027, 0.034], 64, 12, axis="y")
    side_clamp("cl_mount", 0.020, 0.050)
    for k in range(4):
        d.bbox("cl_adjuster_%d" % k, [0.0225, 0.010 + 0.003 * (k % 2), 0.056 + k * 0.005], [0.0238, 0.013 + 0.003 * (k % 2), 0.059 + k * 0.005], 0.0003) if hi else None
    mats = {"cl_body": POLY, "cl_emitter_0": POLY, "cl_emitter_1": POLY, "cl_lens_0": GLASS, "cl_lens_1": GLASS, "cl_mode_switch": RUB, "cl_battery_cap": POLY, "cl_mount": ANOD}

elif name == "rail_flashlight":
    # 32 mm bezel, 126 mm light on an offset mount: the light's axis 20 mm out
    # from the rail face and 32 mm to its side, so on the top rail it sits
    # beside the sight lines, and on a side rail it hangs below the rail.
    ax = [0.020, -0.032, -0.02]
    prof = [[0, 0], [0.012, 0], [0.0125, 0.004], [0.0125, 0.08], [0.0145, 0.088], [0.016, 0.1], [0.016, 0.126], [0, 0.126]]
    d.lathe("light_body", prof, ax, 128, 16)
    if hi:
        for k in range(16):
            d.lathe("light_grip_ring_%d" % k, [[0.0124, 0], [0.0131, 0], [0.0131, 0.0018], [0.0124, 0.0018]], [ax[0], ax[1], ax[2] + 0.02 + k * 0.0035], 64, 10, closed=True)
            d.part("light_grip_ring_%d" % k, None, "light_body")
    d.lathe("light_tailcap", [[0, 0], [0.0122, 0], [0.0122, 0.008], [0.0095, 0.011], [0, 0.011]], [ax[0], ax[1], ax[2] - 0.011], 64, 12)
    lens("light_lens", [ax[0], ax[1], ax[2] + 0.1262], 0.0145)
    side_clamp("light_mount", 0.0, 0.04)
    # The arm from the clamp plate down to the ring round the light.
    d.prism_xy("light_arm", [[0.0, 0.0132], [0.006, 0.0132], [0.006, -0.008], [0.0215, -0.0185], [0.0185, -0.0225], [0.0, -0.0125]], 0.03, z0=0.005, bevel=0.0012, seg=3)
    d.lathe("light_ring", [[0.0125, 0], [0.0145, 0], [0.0145, 0.012], [0.0125, 0.012]], [ax[0], ax[1], 0.014], 96, 14, closed=True)
    knob("light_mount_knob", [0.0042, 0.0132, 0.02], "y", 0.0055, 0.006)
    mats = {"light_body": ANOD, "light_tailcap": RUB, "light_lens": GLASS, "light_mount": ANOD, "light_arm": ANOD, "light_ring": ANOD}

elif name == "sight_front":
    # Folding front back-up iron sight, folded: it serves rail_top (+x up from
    # the rail), at the front of the top rail just behind the front sight base.
    # Folded it stands 12 mm over the rail, under every sight line; the fixed
    # front sight base is the deployed front sight.
    z0, z1 = 0.052, 0.084
    side_clamp("fbuis_clamp", z0, z1)
    d.bbox("fbuis_base", [0.0012, -0.0105, z0], [0.0075, 0.0105, z1], 0.0008)
    d.cyl("fbuis_hinge", 0.0024, 0.021, [0.0085, -0.0105, 0.079], axis="y", seg_hi=32, seg_lo=10)
    d.bbox("fbuis_leaf", [0.0075, -0.0075, 0.03], [0.0105, 0.0075, 0.079], 0.0006)
    for side in (1, -1):
        d.bbox("fbuis_ear_%d" % side, [0.0075, side * 0.0052 - 0.0012, 0.026], [0.0122, side * 0.0052 + 0.0012, 0.044], 0.0004)
    d.bbox("fbuis_post", [0.0098, -0.0009, 0.029], [0.0115, 0.0009, 0.043], 0.0002)
    d.cyl("fbuis_button", 0.003, 0.002, [0.0045, 0.0105, 0.068], axis="y", seg_hi=24)
    mats = {"fbuis_clamp": ANOD, "fbuis_base": ANOD, "fbuis_hinge": PARK, "fbuis_leaf": ANOD, "fbuis_ear_1": ANOD, "fbuis_ear_-1": ANOD, "fbuis_post": PARK, "fbuis_button": PARK}

elif name in ("mag_stanag_30", "mag_pmag_40"):
    # Side outline on the photograph (30-round), origin at the magazine socket.
    # The top runs up inside the magwell to the seat, 3 mm under the magwell's
    # top (photograph y 156), for every magazine: the same depth, the catch
    # notch on the left side round the mag catch's axis (the button centre,
    # photograph (407, 176)). Hidden inside the well; the visible outline
    # below the well is the photograph's.
    ox, oy, oz = 0.0, 0.0129, 0.09
    trace = [(403, 156), (497, 156), (499, 220), (502, 262), (509, 302), (521, 346), (524, 364), (520, 370), (446, 372), (440, 368), (430, 322), (421, 278), (415, 240), (413, 226), (412.5, 210), (410, 198), (405, 176), (403.5, 162)]
    FRONT = list(range(1, 7))            # top front .. bottom front corner
    REAR = [0, 17, 16, 15, 14, 13, 12, 11, 10, 9]   # rear top (in the well) .. rear bottom
    pts = [[round(Z(x) - oz, 5), round(Y(y) - oy, 5)] for x, y in trace]
    y0 = Y(236) - oy  # under the magwell's mouth: only the magazine below it changes
    if name == "mag_pmag_40":
        # 54 mm longer (Magpul MAG233: 2-1/8 in) and more curve: stretch below the mouth and bend forward.
        span = y0 - (Y(372) - oy)
        stretch = (span + 0.054) / span
        pts = [[z + (0.020 * ((y0 - y) / (span * stretch)) ** 2 if y < y0 else 0.0), y0 + (y - y0) * stretch if y < y0 else y] for z, y in pts]
        pts = [[round(z, 5), round(y, 5)] for z, y in pts]
    wide = 0.0225 if name == "mag_stanag_30" else 0.0245
    body = "mag_body"
    # The master's side faces sink 1 mm (wkit prism sink) so the ribs,
    # panels and bars standing on them are the surface the bake finds.
    SINK = 0.001
    d.prism(body, pts, wide, bevel=0.0012 if name == "mag_stanag_30" else 0.003, seg=3, sink=SINK)
    face = wide / 2 - SINK  # the master's side face

    def edge(idx, y):
        """z of the outline chain idx (top to bottom) at height y."""
        chain = [pts[i] for i in idx]
        for (za, ya), (zb, yb) in zip(chain, chain[1:]):
            if yb <= y <= ya:
                return za + (zb - za) * (ya - y) / (ya - yb) if ya != yb else za
        return chain[0][0] if y > chain[0][1] else chain[-1][0]

    yb = min(p[1] for p in pts)
    vis_top, vis_bot = Y(222) - oy, yb + 0.006  # the visible side panel, mouth to floorplate

    def strip(f0, f1, w, ya, yb_, n=14):
        """A band down the side panel that follows the curve: its centre at
        fraction f (from the front) of the panel's width at each height, f
        going from f0 at the top to f1 at the bottom, w wide."""
        left, right = [], []
        for i in range(n + 1):
            t = i / n
            yy = ya + (yb_ - ya) * t
            f = f0 + (f1 - f0) * (yy - vis_top) / (vis_bot - vis_top)
            zf, zr = edge(FRONT, yy), edge(REAR, yy)
            zc = zf + (zr - zf) * f
            left.append([round(zc + w / 2, 5), round(yy, 5)])
            right.append([round(zc - w / 2, 5), round(yy, 5)])
        return left + right[::-1]

    def panel_width(yy):
        return edge(FRONT, yy) - edge(REAR, yy)

    if name == "mag_stanag_30":
        # USGI aluminium magazine (references/usgi_30rd_*): two ribs pressed
        # out of each side panel, the length of the body, following its curve;
        # centres at 0.33 and 0.61 of the panel's width from the front at the
        # top, 0.37 and 0.67 at the bottom; 6.5 mm wide, 0.9 mm proud.
        if hi:
            for side in (1, -1):
                for k, (f0, f1) in enumerate(((0.33, 0.37), (0.61, 0.67))):
                    rib = "mag_rib_%d_%d" % (side, k)
                    d.prism(rib, strip(f0, f1, 0.0065, Y(205) - oy, vis_bot), 0.0009, x=side * (face + 0.00045), bevel=0.0004, seg=3)
                    d.part(rib, None, body)
    else:
        # PMAG-style polymer magazine (references/pmag_cereghino_2000.jpg): a
        # round-count window near the rear (centre 0.83 of the width from the
        # front), square panels down the middle (centre 0.52, 0.40 of the
        # width), and a row of grip bars along the front (centre 0.13).
        L = vis_top - vis_bot
        if hi:
            for side in (1, -1):
                xo = side * (face + 0.0002)
                w_win = 0.13 * panel_width(vis_top - 0.25 * L)
                d.prism("mag_window_%d" % side, strip(0.83, 0.83, w_win, vis_top - 0.08 * L, vis_top - 0.62 * L), 0.0004, x=xo, bevel=0.00015, seg=2)
                for k in range(4):
                    ya = vis_top - (0.10 + 0.21 * k) * L
                    size = 0.40 * panel_width(ya)
                    d.prism("mag_panel_%d_%d" % (side, k), strip(0.52, 0.52, size, ya, ya - min(size, 0.19 * L), 4), 0.0005, x=side * (face + 0.00025), bevel=0.0002, seg=2)
                    d.part("mag_panel_%d_%d" % (side, k), None, body)
                for k in range(8):
                    ya = vis_top - (0.04 + 0.12 * k) * L
                    bar = "mag_bar_%d_%d" % (side, k)
                    d.prism(bar, strip(0.13, 0.13, 0.12 * panel_width(ya), ya, ya - 0.095 * L, 3), 0.0008, x=side * (face + 0.0004), bevel=0.0003, seg=2)
                    d.part(bar, None, body)
        mats["mag_window_1"] = GLASS
        mats["mag_window_-1"] = GLASS
    # Floor plate, the catch notch, and (master only, inside the well) the feed lips and the follower.
    bz = [p for p in pts if p[1] <= yb + 0.004]
    z0f, z1f = min(p[0] for p in bz) - 0.003, max(p[0] for p in bz) + 0.003
    d.bbox("mag_floorplate", [-wide / 2 - 0.001, yb - 0.0005, z0f], [wide / 2 + 0.001, yb + 0.005, z1f], 0.0008)
    ytop = pts[0][1]
    d.box("mag_catch_notch", [wide / 2 - 0.0012, Y(178.5) - oy, Z(405.5) - oz], [wide / 2 + 0.0002, Y(173.5) - oy, Z(415) - oz])
    # The feed lips (both levels: they show through the rifle's ejection
    # port with the bolt locked back): a narrow open box 17 mm wide on the
    # body's top (the seat) that rises 6.9 mm into the upper's floor opening,
    # to 2.6 mm under the bolt carrier, the lips turned in over its rear half,
    # and the follower at the top as on an empty magazine. A separate part:
    # the seat is the body's top.
    lip_top = ytop + 0.0069
    hw, wall = 0.0085, 0.001
    zr, zf = Z(406) - oz, Z(494) - oz
    for side in (1, -1):
        d.box("mag_feed_lips", [min(side * (hw - wall), side * hw), ytop, zr], [max(side * (hw - wall), side * hw), lip_top, zf])
        d.box("mag_feed_lips", [min(side * 0.0052, side * (hw - wall)), lip_top - 0.001, zr], [max(side * 0.0052, side * (hw - wall)), lip_top, Z(452) - oz])
    for z0w, z1w in ((zr, zr + wall), (zf - wall, zf)):
        d.box("mag_feed_lips", [-(hw - wall), ytop, z0w], [hw - wall, lip_top, z1w])
    # The follower: a tan moulding with a raised step on its left half, up under the lips.
    fw = hw - wall - 0.0003
    fy = lip_top - 0.0022
    d.box("mag_follower", [-fw, ytop, zr + wall + 0.0003], [fw, fy, zf - wall - 0.0003])
    d.box("mag_follower", [0.0005, fy, zr + wall + 0.0003], [fw, fy + 0.001, Z(440) - oz])
    mats["mag_feed_lips"] = PAINT if name == "mag_stanag_30" else POLY
    if name == "mag_stanag_30":
        # USGI magazines are aluminium under a matte dry-film coat: paint, not bare anodising.
        mats.update({body: PAINT, "mag_floorplate": PAINT, "mag_follower": "polymer_tan", "mag_catch_notch": PAINT})
    else:
        mats.update({body: POLY, "mag_floorplate": POLY, "mag_follower": "polymer_tan", "mag_catch_notch": POLY})
        d.stamp(body, "40 RND", face + 0.0002, 1, edge(FRONT, Y(300) - oy) - 0.012, Y(330) - oy, 0.005)
else:
    raise SystemExit("unknown attachment " + name)

mats.setdefault(d.marking_part, "stamped_marking")
for part in list(d.parts):
    if part in mats:
        d.part(part, mats[part])
    elif d.parts.get(part) is None:
        # Pieces named for their owner take its material through the parent.
        owner = next((m for m in mats if part.startswith(m) and part != m), None)
        if owner:
            d.part(part, None, owner)
        else:
            # Otherwise the material of a listed part with the same prefix (fh_bar_2 -> fh_collar).
            kin = next((m for k, m in mats.items() if k.split("_")[0] == part.split("_")[0]), None)
            d.part(part, PARK if "screw" in part or "knob" in part or "nut" in part else (kin or POLY))
n = d.write(out)
print(name, lod, n, "commands,", len(d.parts), "parts")
