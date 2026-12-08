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


def rail_clamp(part, z0, z1, height=0.009, width=0.026):
    """A Picatinny clamp: a block over the rail with dovetail jaws below."""
    d.bbox(part, [-width / 2, 0.0035, z0], [width / 2, height, z1], 0.0008)
    d.prism_xy(part + "_jaw_l", [[0.0098, 0.0], [0.0132, 0.0], [0.0132, 0.0045], [0.0098, 0.0045]], z1 - z0, z0=z0, bevel=0.0004, seg=2)
    d.prism_xy(part + "_jaw_r", [[-0.0132, 0.0], [-0.0098, 0.0], [-0.0098, 0.0045], [-0.0132, 0.0045]], z1 - z0, z0=z0, bevel=0.0004, seg=2)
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
    mats = {"sup_body": PAINT, "sup_collar": PAINT, "sup_latch": PARK}

elif name == "foregrip_vertical":
    # 32 mm by 106 mm grip under a 43 mm clamp; finger grooves; a cap.
    rail_clamp_y = 0.0
    d.bbox("vg_clamp", [-0.013, -0.011, -0.0215], [0.013, -0.0035, 0.0215], 0.001)
    d.prism_xy("vg_jaw_l", [[0.0098, -0.0045], [0.0132, -0.0045], [0.0132, 0.0], [0.0098, 0.0]], 0.043, z0=-0.0215, bevel=0.0004, seg=2)
    d.prism_xy("vg_jaw_r", [[-0.0132, -0.0045], [-0.0098, -0.0045], [-0.0098, 0.0], [-0.0132, 0.0]], 0.043, z0=-0.0215, bevel=0.0004, seg=2)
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
    d.prism_xy("afg_jaw_l", [[0.0098, -0.0045], [0.0132, -0.0045], [0.0132, 0.0], [0.0098, 0.0]], 0.09, z0=-0.045, bevel=0.0004, seg=2)
    d.prism_xy("afg_jaw_r", [[-0.0132, -0.0045], [-0.0098, -0.0045], [-0.0098, 0.0], [-0.0132, 0.0]], 0.09, z0=-0.045, bevel=0.0004, seg=2)
    for k, zz in enumerate((-0.035, 0.035)):
        d.cyl("afg_screw_%d" % k, 0.0022, 0.0285, [-0.01425, -0.0048, zz], axis="x", seg_hi=24)
        d.screw_head("afg_screw_%d" % k, [0.0142, -0.0048, zz], "x")
    mats = {"afg_body": POLY, "afg_jaw_l": POLY, "afg_jaw_r": POLY, "afg_screw_0": PARK, "afg_screw_1": PARK}
    d.cmds.append({"command": "set_socket", "name": "foregrip_l", "position": [0, -0.022, -0.02]})

elif name == "rail_laser":
    # AN/PEQ-2A style: 163 x 50 x 30 mm, 30 mm out from the left rail.
    d.prism("peq_body", [[-0.08, -0.025], [0.072, -0.025], [0.083, -0.012], [0.083, 0.02], [0.074, 0.025], [-0.08, 0.025]], 0.026, x=0.017, bevel=0.003, seg=4)
    for k, (yy, r) in enumerate(((0.011, 0.0085), (-0.008, 0.0105))):
        d.lathe("peq_emitter_%d" % k, [[0, 0], [r, 0], [r, 0.012], [r - 0.0012, 0.013], [0, 0.013]], [0.017, yy, 0.072], 64, 12)
        lens("peq_lens_%d" % k, [0.017, yy, 0.0852], r - 0.0018)
    knob("peq_mode_switch", [0.017, 0.025, -0.02], "y", 0.009, 0.007)
    d.lathe("peq_battery_cap", [[0, 0], [0.0105, 0], [0.0105, 0.012], [0.009, 0.014], [0, 0.014]], [0.017, 0.0, -0.094], 64, 12)
    d.prism("peq_mount", [[-0.03, -0.012], [0.03, -0.012], [0.03, 0.012], [-0.03, 0.012]], 0.004, x=0.002, bevel=0.0008, seg=2)
    for k in range(6):
        d.bbox("peq_adjuster_%d" % k, [0.0295, 0.012 + 0.003 * (k % 2), -0.06 + k * 0.006], [0.0315, 0.016 + 0.003 * (k % 2), -0.056 + k * 0.006], 0.0003) if hi else None
    d.stamp("peq_body", "AN/PEQ-2A", 0.0302, 1, 0.0, -0.016, 0.004)
    mats = {"peq_body": POLY, "peq_emitter_0": POLY, "peq_emitter_1": POLY, "peq_lens_0": GLASS, "peq_lens_1": GLASS, "peq_mode_switch": RUB, "peq_battery_cap": POLY, "peq_mount": ANOD}

elif name == "rail_flashlight":
    # 32 mm bezel, 126 mm light, its axis 30 mm out from the rail; offset mount.
    ax = [0.030, 0.0, -0.02]
    prof = [[0, 0], [0.012, 0], [0.0125, 0.004], [0.0125, 0.08], [0.0145, 0.088], [0.016, 0.1], [0.016, 0.126], [0, 0.126]]
    d.lathe("light_body", prof, ax, 128, 16)
    if hi:
        for k in range(16):
            d.lathe("light_grip_ring_%d" % k, [[0.0124, 0], [0.0131, 0], [0.0131, 0.0018], [0.0124, 0.0018]], [ax[0], ax[1], ax[2] + 0.02 + k * 0.0035], 64, 10, closed=True)
            d.part("light_grip_ring_%d" % k, None, "light_body")
    d.lathe("light_tailcap", [[0, 0], [0.0122, 0], [0.0122, 0.008], [0.0095, 0.011], [0, 0.011]], [ax[0], ax[1], ax[2] - 0.011], 64, 12)
    lens("light_lens", [ax[0], ax[1], ax[2] + 0.1262], 0.0145)
    d.prism_xy("light_mount", [[0.0, -0.012], [0.004, -0.012], [0.02, -0.006], [0.02, 0.006], [0.004, 0.012], [0.0, 0.012]], 0.04, z0=-0.0, bevel=0.0012, seg=3)
    d.lathe("light_ring", [[0.0125, 0], [0.0145, 0], [0.0145, 0.012], [0.0125, 0.012]], [ax[0], ax[1], 0.014], 96, 14, closed=True)
    knob("light_mount_knob", [0.0, 0.017, 0.02], "y", 0.006, 0.006)
    mats = {"light_body": ANOD, "light_tailcap": RUB, "light_lens": GLASS, "light_mount": ANOD, "light_ring": ANOD}

elif name in ("mag_stanag_30", "mag_pmag_40"):
    # Side outline traced on the photograph (30-round), origin at the top of the well.
    ox, oy, oz = 0.0, 0.0129, 0.09
    trace = [(414, 220), (499, 220), (502, 262), (509, 302), (521, 346), (524, 364), (520, 370), (446, 372), (440, 368), (430, 322), (421, 278), (415, 240)]
    pts = [[round(Z(x) - oz, 5), round(Y(y) - oy, 5)] for x, y in trace]
    if name == "mag_pmag_40":
        # 54 mm longer with more curve: stretch the lower part and bend it forward.
        pts = [[z + (0.022 * ((-y) / 0.2) ** 2 if y < -0.03 else 0.0), y * (1.0 + 0.054 / 0.147) if y < -0.02 else y] for z, y in pts]
        pts = [[round(z, 5), round(y, 5)] for z, y in pts]
    wide = 0.0225 if name == "mag_stanag_30" else 0.0245
    body = "mag_body"
    d.prism(body, pts, wide, bevel=0.0012 if name == "mag_stanag_30" else 0.003, seg=3)
    if hi:
        # Two raised ribs down each side, following the front edge's curve.
        for side in (1, -1):
            for k, f in enumerate((0.35, 0.62)):
                rib = []
                top, bot = pts[0], pts[6]
                for t in [i / 10 for i in range(11)]:
                    zz = pts[0][0] + (pts[1][0] - pts[0][0]) * f + (bot[0] - top[0]) * t * 0.8
                    yy = top[1] + (bot[1] - top[1]) * t * 0.95 - 0.004
                    rib.append([round(zz, 5), round(yy, 5)])
                strip = rib + [[z + 0.0035, y] for z, y in reversed(rib)]
                d.prism("mag_rib_%d_%d" % (side, k), strip, 0.0012, x=side * (wide / 2 + 0.0004), bevel=0.0004, seg=2)
                d.part("mag_rib_%d_%d" % (side, k), None, body)
    # Floor plate.
    bz = [p for p in pts if p[1] <= min(q[1] for q in pts) + 0.004]
    z0f, z1f = min(p[0] for p in bz) - 0.003, max(p[0] for p in bz) + 0.003
    yb = min(p[1] for p in pts)
    d.bbox("mag_floorplate", [-wide / 2 - 0.001, yb - 0.0005, z0f], [wide / 2 + 0.001, yb + 0.005, z1f], 0.0008)
    d.bbox("mag_follower", [-0.008, -0.004, pts[0][0] + 0.004], [0.008, 0.0005, pts[1][0] - 0.004], 0.0006)
    if name == "mag_stanag_30":
        # USGI magazines are aluminium under a matte dry-film coat: paint, not bare anodising.
        mats = {body: PAINT, "mag_floorplate": PAINT, "mag_follower": "polymer_tan"}
    else:
        mats = {body: POLY, "mag_floorplate": POLY, "mag_follower": "polymer_tan"}
        d.stamp(body, "40 RND", wide / 2 + 0.0002, 1, pts[0][0] + 0.03, -0.09, 0.005)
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
