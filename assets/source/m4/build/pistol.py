"""pistol.py LOD OUT.json: an M17-class 9 mm pistol (modular striker pistol,
coyote frame) as a mesh_do command list.

Frame: +z forward, +y up, +x left; the bore on y = 0; the muzzle at z 0.12
(the old pistol's sockets). Sizes (assets/source/pistol/DIMENSIONS.md):
overall length 203 mm, height 140 mm, width 35.5 mm, barrel 119 mm.
"""
import math
import sys

from wkit import Doc

lod, out = sys.argv[1], sys.argv[2]
d = Doc(lod)
hi = d.hi

ZB, ZF = -0.083, 0.120  # slide rear and front
SY0, SY1 = -0.0115, 0.0185  # slide bottom and top
SW = 0.0255  # slide width

# ---- slide (painted steel, coyote tint at build) -------------------------------
slide = [[ZB, SY0], [ZF - 0.004, SY0], [ZF, SY0 + 0.004], [ZF, SY1 - 0.006], [ZF - 0.006, SY1], [ZB + 0.004, SY1], [ZB, SY1 - 0.004]]
if hi:
    # The core is narrower where the cocking serrations are; slats make the grooves.
    d.prism("slide", slide, SW - 0.0016, bevel=0.0025, seg=5)
    for side in (1, -1):
        skin = [[ZB + 0.024, SY0 + 0.002], [ZF - 0.03, SY0 + 0.002], [ZF - 0.03, SY1 - 0.004], [ZB + 0.024, SY1 - 0.004]]
        d.prism("slide_skin_%d" % side, skin, 0.0010, x=side * (SW / 2 - 0.0005), bevel=0.0003, seg=2)
        for k in range(9):
            zz = ZB + 0.003 + k * 0.0024
            d.prism("slide_slat_r_%d_%d" % (side, k), [[zz, SY0 + 0.003], [zz + 0.0013, SY0 + 0.003], [zz + 0.0016, SY1 - 0.005], [zz + 0.0003, SY1 - 0.005]], 0.0010, x=side * (SW / 2 - 0.0005), bevel=0.0002, seg=1)
        for k in range(8):
            zz = ZF - 0.028 + k * 0.0024
            d.prism("slide_slat_f_%d_%d" % (side, k), [[zz, SY0 + 0.004], [zz + 0.0013, SY0 + 0.004], [zz + 0.0016, SY1 - 0.006], [zz + 0.0003, SY1 - 0.006]], 0.0010, x=side * (SW / 2 - 0.0005), bevel=0.0002, seg=1)
else:
    d.prism("slide", slide, SW, bevel=0.0)
# Ejection port with the barrel hood showing on the right.
d.bbox("barrel_hood", [-0.0105, 0.004, -0.018], [0.0105, SY1 + 0.0003, 0.026], 0.0008)
# The barrel runs from the hood to the crown: hidden in the slide at rest, it
# shows when the slide runs back (weapon rig).
BL = ZF + 0.0015 - 0.025
d.lathe("barrel", [[0, 0], [0.0068, 0], [0.0068, BL - 0.002], [0.0045, BL - 0.0012], [0.0045, BL], [0, BL]], [0, 0, 0.025], 64, 12)
# Sights: a notch rear sight and a post front sight, dovetailed.
d.prism("rear_sight", [[-0.081, SY1], [-0.068, SY1], [-0.069, SY1 + 0.0072], [-0.079, SY1 + 0.0072]], 0.022, bevel=0.0008, seg=2)
d.prism("front_sight", [[0.108, SY1], [0.116, SY1], [0.115, SY1 + 0.0055], [0.109, SY1 + 0.0055]], 0.0045, bevel=0.0006, seg=2)
if hi:
    for zz in (-0.074, 0.1124):
        d.cyl("sight_dot_%d" % int(zz * 1000), 0.0011, 0.0004, [0, SY1 + (0.0045 if zz < 0 else 0.0035), zz - 0.0002 if zz > 0 else -0.0682], seg_hi=24)
# Slide markings on the left.
d.stamp("slide", "M17 9MM", SW / 2 + 0.0003, 1, 0.045, 0.004, 0.0035)
d.stamp("slide", "U.S.", SW / 2 + 0.0003, 1, -0.020, 0.0045, 0.0030)

# ---- frame (coyote polymer) ------------------------------------------------------------
FW = 0.031
frame = [[-0.078, SY0], [0.112, SY0], [0.112, -0.026], [0.05, -0.026], [0.046, -0.030], [-0.004, -0.030], [-0.012, -0.024],
         [-0.022, -0.02], [-0.03, -0.034], [-0.044, -0.118], [-0.046, -0.124], [-0.088, -0.124], [-0.09, -0.118], [-0.078, -0.045], [-0.084, -0.02], [-0.086, SY0 - 0.002]]
d.prism("frame", frame, FW, bevel=0.003, seg=4)
# Accessory rail with three slots under the dust cover.
for k in range(3):
    d.bbox("frame_rail_lug_%d" % k, [-0.0105, -0.0295, 0.072 + k * 0.012], [0.0105, -0.026, 0.078 + k * 0.012], 0.0005)
# Trigger guard (its own loop) and trigger.
d.prism("trigger_guard", [[0.046, -0.030], [0.05, -0.030], [0.044, -0.05], [0.034, -0.056], [-0.006, -0.056], [-0.012, -0.05], [-0.01, -0.046], [-0.004, -0.05], [0.032, -0.05], [0.04, -0.046], [0.044, -0.030]], 0.012, bevel=0.002, seg=3)
d.prism("trigger", [[0.012, -0.024], [0.018, -0.024], [0.02, -0.034], [0.016, -0.044], [0.012, -0.046], [0.012, -0.040], [0.014, -0.033]], 0.006, bevel=0.0008, seg=3)
# Controls on the left: slide catch, takedown lever, thumb safety (ambi), magazine release.
d.prism("slide_catch", [[0.004, -0.0135], [0.026, -0.0135], [0.028, -0.0105], [0.006, -0.0095]], 0.0025, x=FW / 2 + 0.0011, bevel=0.0004, seg=2)
d.prism("takedown_lever", [[0.034, -0.0185], [0.044, -0.0185], [0.044, -0.0125], [0.034, -0.0125]], 0.0022, x=FW / 2 + 0.001, bevel=0.0005, seg=2)
for side in (1, -1):
    d.prism("thumb_safety_%d" % side, [[-0.062, -0.017], [-0.042, -0.017], [-0.036, -0.012], [-0.06, -0.011]], 0.003, x=side * (FW / 2 + 0.0012), bevel=0.0005, seg=2)
d.lathe("mag_release", [[0, 0], [0.0042, 0], [0.0042, 0.0022], [0.0036, 0.0028], [0, 0.0028]], [FW / 2, -0.035, -0.022], 48, 10, axis="x")
# Grip stippling (raised texture) on both sides, inside the grip outline.
if hi:
    grip_poly = [[-0.030, -0.036], [-0.044, -0.116], [-0.088, -0.116], [-0.076, -0.046]]

    def inside(z, y):
        inside_ = False
        for (z0, y0), (z1, y1) in zip(grip_poly, grip_poly[1:] + grip_poly[:1]):
            if (y0 > y) != (y1 > y) and z < z0 + (y - y0) * (z1 - z0) / (y1 - y0):
                inside_ = not inside_
        return inside_

    for side in (1, -1):
        d.knurl_panel("grip_stipple", side * (FW / 2 - 0.0002), side, [-0.088, -0.116], [-0.03, -0.036], pitch=0.0012, height=0.0003, clip=inside)
# Magazine base plate in the grip.
d.prism("mag_baseplate", [[-0.044, -0.124], [-0.088, -0.124], [-0.09, -0.131], [-0.042, -0.131]][::-1], 0.029, bevel=0.0015, seg=3)
# Pins through the frame.
for zz, yy in ((0.024, -0.0195), (-0.010, -0.017)):
    d.lathe("frame_pin_%d" % int(zz * 1000), [[0, 0], [0.0016, 0], [0.0016, FW + 0.0004], [0, FW + 0.0004]], [-FW / 2 - 0.0002, yy, zz], 24, 8, axis="x")

mats = {"slide": "painted_steel", "barrel_hood": "parkerized_steel", "barrel": "parkerized_steel", "rear_sight": "parkerized_steel", "front_sight": "parkerized_steel",
        "frame": "polymer_tan", "trigger_guard": "polymer_tan", "trigger": "polymer_black", "slide_catch": "parkerized_steel", "takedown_lever": "parkerized_steel",
        "mag_release": "polymer_tan", "mag_baseplate": "polymer_black", "grip_stipple": "polymer_tan", "markings": "stamped_marking"}
for part in list(d.parts):
    if part in mats:
        d.part(part, mats[part])
    elif part.startswith("slide_"):
        d.part(part, None, "slide") if part != "slide_catch" else None
    elif part.startswith("frame_rail"):
        d.part(part, None, "frame")
    elif part.startswith("thumb_safety"):
        d.part(part, "polymer_tan")
    elif part.startswith("sight_dot"):
        d.part(part, "brass")
    else:
        d.part(part, "parkerized_steel")
# grip_r's turn keeps the firing wrist straight (upper.py --fit-pistol-grip).
SOCKET_TURN = {"grip_r": [-31.51, 53.91, -17.56]}
for name, pos in (("grip_r", [0, -0.05, -0.035]), ("foregrip_l", [0.055, -0.095, -0.045]), ("muzzle", [0, 0, 0.12]), ("sight", [0, 0.026, -0.062])):
    c = {"command": "set_socket", "name": name, "position": pos}
    if name in SOCKET_TURN:
        c["rotation"] = SOCKET_TURN[name]
    d.cmds.append(c)
n = d.write(out)
print("pistol", lod, n, "commands,", len(d.parts), "parts")
