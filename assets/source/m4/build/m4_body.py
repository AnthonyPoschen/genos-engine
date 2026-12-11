"""m4_body.py LOD OUT.json: the M4A1 body (receivers, barrel, RAS, front
sight, stock, small parts) as a mesh_do command list. LOD is hi or lo.

Outlines are traced on the primary photograph in its pixels and converted
by wkit.Z / wkit.Y (DIMENSIONS.md frame: +z forward, +y up, +x left, bore at
y 0.044). Widths come from the dimension sheet.
"""
import math
import sys

from wkit import Doc, Y, Z, zy, STOCK_SHIFT

lod, out = sys.argv[1], sys.argv[2]
# `photo`: the stock one position in, as on the primary photograph (for the silhouette score).
if len(sys.argv) > 3 and sys.argv[3] == "photo":
    STOCK_SHIFT = 0.0
d = Doc(lod)
hi = d.hi
BORE = 0.044

# ---- upper receiver (anodised) -----------------------------------------------
# A hollow receiver: a channel (x -9.5 to 9.5 mm, y 33.5 to 57.5 mm) runs the
# length of the upper for the bolt carrier group. The left wall carries the
# outline (and the M4 marking), slabs close the top and the floor, and the
# right wall is pieces round the ejection port (photograph px z 416 to 510,
# y 116 to 136). The floor is open over the magazine (z 47.9 to 122 mm), so
# the follower shows through the port with the bolt locked back.
UPPER = [(262, 101), (515, 101), (517, 104), (517, 150), (513, 153), (266, 153), (262, 149)]
CH_X = 0.0095
CH_TOP, CH_BOT = 115.3, 145.5  # photograph y of the channel's roof (57.5 mm) and floor (33.5 mm)
OPEN_Z = (Z(404), 0.122)        # the floor opening over the magazine, to the barrel extension


def px_z(z):
    return 1004.5 - (0.526 - z) * 1256.0


# The channel is lined with a 1 mm skin (upper_receiver_bore, receiver_interior):
# the inside reads as a dark grey space through the port, not a black face.
SKIN = 0.001
SKIN_PX = SKIN * 1256.0
IN = CH_X + SKIN  # the left wall's outer piece starts here
d.prism("upper_receiver", zy(UPPER), 0.0135 - IN, x=(0.0135 + IN) / 2, bevel=0.001, sink=0.0004)
# Top and floor slabs reach the outer piece (x -9.5 to 10.5 mm) and stop at the skin.
d.prism("upper_receiver", zy([(262, 101), (515, 101), (517, 104), (517, CH_TOP - SKIN_PX), (262, CH_TOP - SKIN_PX)]), IN + CH_X, x=(IN - CH_X) / 2)
zo0, zo1 = px_z(OPEN_Z[0]), px_z(OPEN_Z[1])
d.prism("upper_receiver", zy([(262, CH_BOT + SKIN_PX), (zo0, CH_BOT + SKIN_PX), (zo0, 153), (266, 153), (262, 149)]), IN + CH_X, x=(IN - CH_X) / 2)
d.prism("upper_receiver", zy([(zo1, CH_BOT + SKIN_PX), (517, CH_BOT + SKIN_PX), (517, 150), (513, 153), (zo1, 153)]), IN + CH_X, x=(IN - CH_X) / 2)
# Over the magazine opening the left wall's inner strip under the skin.
d.prism("upper_receiver", zy([(zo0, CH_BOT + SKIN_PX), (zo1, CH_BOT + SKIN_PX), (zo1, 153), (zo0, 153)]), SKIN, x=CH_X + SKIN / 2)
y_top, y_bot = Y(CH_TOP), Y(CH_BOT)
d.box("upper_receiver_bore", [CH_X, y_bot - SKIN, Z(262)], [IN, y_top + SKIN, Z(517)])
d.box("upper_receiver_bore", [-CH_X, y_top, Z(262)], [CH_X, y_top + SKIN, Z(517)])
d.box("upper_receiver_bore", [-CH_X, y_bot - SKIN, Z(262)], [CH_X, y_bot, OPEN_Z[0]])
d.box("upper_receiver_bore", [-CH_X, y_bot - SKIN, OPEN_Z[1]], [CH_X, y_bot, Z(517)])
PORT = (416, 510, 116, 136)
for name, outline in [
        ("upper_receiver_wall_top", [(262, 101), (515, 101), (517, 104), (517, PORT[2]), (262, PORT[2])]),
        ("upper_receiver_wall_bottom", [(262, PORT[3]), (517, PORT[3]), (517, 150), (513, 153), (266, 153), (262, 149)]),
        ("upper_receiver_wall_rear", [(262, PORT[2]), (PORT[0], PORT[2]), (PORT[0], PORT[3]), (262, PORT[3])]),
        ("upper_receiver_wall_front", [(PORT[1], PORT[2]), (517, PORT[2]), (517, PORT[3]), (PORT[1], PORT[3])])]:
    # No bevel: the seams between the pieces stay flush.
    d.prism(name, zy(outline), 0.004, x=-(CH_X + 0.002))
# The barrel extension in the front of the channel: its rear face holds the
# chamber mouth and eight locking lugs (the bolt's seven lugs and the
# extractor pass between them). The rear face is 7 mm behind the port's
# front edge, so the chamber shows through the port.
EXT_Z = 0.1255
d.lathe("barrel_extension", [[0, 0.009], [0.0047, 0.009], [0.0047, 0.0012], [0.0054, 0], [0.0093, 0], [0.0093, 0.0095], [0, 0.0095]], [0, BORE, EXT_Z], 64, 16)
for k in range(8):
    a = math.radians(22.5 + 45 * k)
    rc = 0.0074
    d._add("barrel_extension_lugs", {"kind": "cuboid", "size": [0.0032, 0.002, 0.0035]}, [rc * math.cos(a), BORE + rc * math.sin(a), EXT_Z - 0.00175], [0, 0, 22.5 + 45 * k])
d.part("barrel_extension_lugs", "machined_steel", "barrel_extension")
# The bolt carrier group (the weapon rig's bolt_carrier role): a round
# carrier (r 9.4 mm) with the gas key on top and a cam-pin window, the bolt
# out of its nose with the extractor on the right (-x), and the bolt face
# 0.2 mm behind the chamber mouth at rest. Locked back (64 mm) the bolt face
# is at the port's rear edge and the chamber and the follower show.
CAR_Z0, CAR_Z1 = 0.030, 0.104


def car(h):
    return [[0, 0], [0.0089, 0], [0.0094, 0.0005], [0.0094, h - 0.0005], [0.0089, h], [0, h]]


d.lathe("bolt_carrier", car(0.0885 - CAR_Z0), [0, BORE, CAR_Z0], 64, 16)
d.lathe("bolt_carrier", car(CAR_Z1 - 0.0975), [0, BORE, 0.0975], 64, 16)
d.bbox("gas_key", [-0.0032, BORE + 0.0086, 0.040], [0.0032, BORE + 0.0128, 0.080], 0.0006)
d.part("gas_key", None, "bolt_carrier")
d.cyl("bolt", 0.0057, 0.1250 - 0.086, [0, BORE, 0.086], seg_hi=48, seg_lo=12)
d.part("bolt", None, "bolt_carrier")
d.lathe("bolt_face", [[0, 0], [0.0057, 0], [0.0057, 0.0001], [0.0052, 0.0003], [0.0019, 0.0003], [0.0019, 0.0001], [0, 0.0001]], [0, BORE, 0.1250], 48, 12)
d.part("bolt_face", "machined_steel", "bolt_carrier")
d.cyl("cam_pin", 0.0024, 0.0100, [0, BORE, 0.0930], axis="y", seg_hi=24, seg_lo=8)
d.part("cam_pin", "machined_steel", "bolt_carrier")
d.box("extractor", [-0.0066, BORE - 0.001, 0.1040], [-0.0054, BORE + 0.001, 0.1236])
d.box("extractor", [-0.0066, BORE - 0.001, 0.1236], [-0.0049, BORE + 0.001, 0.1253])
d.part("extractor", "machined_steel", "bolt_carrier")
# The dust cover's hinge rod along the bottom of the port.
d.cyl("port_cover_hinge", 0.0009, Z(515) - Z(412), [-0.015, Y(139), Z(412)], seg_hi=16, seg_lo=6)
# The forward assist housing and the brass deflector bulge on the right (-x).
# Its axis is 15.5 mm right of the bore: the housing stays out of the carrier's channel.
d.lathe("forward_assist_housing", [[0, 0], [0.0056, 0], [0.006, 0.002], [0.006, 0.024], [0.0054, 0.027], [0, 0.027]], [-0.0155, Y(121), Z(368)], 64, 10)
d.prism("brass_deflector", zy([(372, 104), (398, 104), (404, 122), (398, 140), (372, 140)]), 0.006, x=-0.0158, bevel=0.0012)
# Forward assist plunger: a round button with a grooved rim.
d.lathe("forward_assist", [[0, 0], [0.0042, 0], [0.0045, 0.0008], [0.0045, 0.004], [0.004, 0.0045], [0.004, 0.0052], [0.0044, 0.0057], [0.0044, 0.0085], [0.0036, 0.0092], [0, 0.0094]],
        [-0.0155, Y(121), Z(368) - 0.0094], 64, 10)
# Ejection port cover: a thin plate on the right side with a ridge and a latch.
d.prism("ejection_port_cover", zy([(412, 113), (513, 113), (515, 116), (515, 139), (412, 139)]), 0.0012, x=-0.0141, bevel=0.0004, seg=2)
d.prism("port_cover_ridge", zy([(415, 118), (510, 118), (510, 121), (415, 121)]), 0.0008, x=-0.0151, bevel=0.0002, seg=2)
d.bbox("port_cover_latch", [-0.0162, Y(140), Z(452)], [-0.0146, Y(134), Z(474)], 0.0003)
# Top rail (MIL-STD-1913) on the receiver: core and 20 teeth at 10 mm pitch.
rail_y0 = 0.0703
d.prism_xy("top_rail", [[-0.0078, rail_y0], [0.0078, rail_y0], [0.0078, 0.0731], [-0.0078, 0.0731]], 0.202, z0=-0.066, bevel=0.0004, seg=2)
tooth = [[-0.0106, 0.0728], [-0.0078, 0.0728], [-0.0078, 0.0715], [0.0078, 0.0715], [0.0078, 0.0728], [0.0106, 0.0728], [0.0098, 0.0758], [-0.0098, 0.0758]]
d.prism_xy("top_rail_teeth", tooth, 0.00477, z0=-0.0649, bevel=0.0008, seg=2)
d.array_last(19, [0, 0, 0.01])
# Charging handle at the rear of the rail, with its latch. It rides over the
# end plate and the castle nut (bottom 0.3 mm over the end plate's top): the
# weapon rig's gate found the first one 3 mm inside the end plate.
d.bbox("charging_handle", [-0.021, 0.0635, -0.0748], [0.021, 0.0708, -0.0676], 0.0008)
d.bbox("charging_handle_latch", [0.004, 0.0635, -0.0752], [0.0215, 0.0717, -0.071], 0.0006)

# ---- lower receiver (anodised) -------------------------------------------------
lower = [(263, 152), (500, 152), (500, 160), (264, 160)]
d.prism("lower_receiver", zy([(263, 152), (412, 152), (412, 200), (335, 200), (290, 197), (282, 192), (270, 184), (264, 172)]), 0.025, bevel=0.001, sink=0.0004)
# The magwell is open at the top: a pocket (x +-12.5 mm, 9 mm deep) over the
# magazine, so its follower shows through the upper's floor and the port.
d.prism("magwell", zy([(412, 163), (502, 163), (502, 212), (505, 214), (500, 219), (412, 232)]), 0.031, bevel=0.0012, sink=0.0004)
for side in (1, -1):
    d.prism("magwell_wall_%d" % side, zy([(412, 152), (500, 152), (502, 158), (502, 163), (412, 163)]), 0.003, x=side * 0.014)
    d.part("magwell_wall_%d" % side, None, "magwell")
d.prism("magwell_wall_front", zy([(498, 152), (500, 152), (502, 158), (502, 163), (498, 163)]), 0.025)
d.part("magwell_wall_front", None, "magwell")
# Buffer-tube boss and the receiver's rear tang.
d.lathe("receiver_boss", [[0, 0], [0.0175, 0], [0.0175, 0.008], [0, 0.008]], [0, BORE, Z(262) - 0.002], 64, 12)
# Trigger guard: bottom bar, front and rear posts.
d.prism("trigger_guard", zy([(342, 198), (350, 198), (350, 226), (356, 228), (408, 228), (412, 224), (412, 198), (416, 198), (416, 230), (410, 234), (352, 234), (342, 228)]), 0.009, bevel=0.0012)
# Trigger: the blade hangs from the receiver and curves forward to its tip;
# the finger face (the front edge) is concave, the back convex.
d.prism("trigger", zy([(372, 198), (381, 198), (378, 205), (377, 212), (379, 218), (383, 222), (381, 225), (377, 223), (373, 217), (371, 210), (372, 203)]), 0.0042, bevel=0.0006, seg=3)
# Pins through the lower: takedown, pivot, hammer and trigger pins.
for name, px, py, r in [("takedown_pin", 298, 163, 0.0032), ("pivot_pin", 492, 162, 0.0032), ("hammer_pin", 362, 181, 0.002), ("trigger_pin", 390, 184, 0.002)]:
    d.lathe(name, [[0, 0], [r, 0], [r, 0.0278], [0, 0.0278]], [-0.0139, Y(py), Z(px)], 32, 8, axis="x")
    if hi:
        d.lathe(name + "_head", [[0, 0], [r * 1.45, 0], [r * 1.45, 0.0006], [r * 1.2, 0.0011], [0, 0.0012]], [0.0125, Y(py), Z(px)], 32, 8, axis="x")
# Selector (left side): a lever with a round hub, on SAFE (pointing forward).
SEL_Z, SEL_Y = Z(318), Y(173)
d.lathe("selector", [[0, 0], [0.0042, 0], [0.0042, 0.0016], [0.0035, 0.0022], [0, 0.0022]], [0.0125, SEL_Y, SEL_Z], 48, 10, axis="x")
d.prism("selector_lever", zy([(312, 170), (336, 168), (338, 172), (316, 176)]), 0.0018, x=0.0146, bevel=0.0004, seg=2)
# Bolt catch (left side, behind the magwell): a boss, the lever with its
# serrated paddle, and its roll pin.
d.prism("bolt_catch_boss", zy([(394, 150), (412, 150), (412, 188), (398, 188), (394, 182)]), 0.0026, x=0.0137, bevel=0.0006, seg=2)
d.prism("bolt_catch", zy([(400, 152), (416, 152), (418, 157), (413, 163), (413, 180), (401, 182), (398, 176), (401, 163)]), 0.0026, x=0.0157, bevel=0.0005, seg=2)
d.lathe("bolt_catch_pin", [[0, 0], [0.0014, 0], [0.0014, 0.0006], [0, 0.0007]], [0.017, Y(155.5), Z(409)], 24, 8, axis="x")
if hi:
    for k in range(6):
        yy = Y(166 + 2.6 * k)
        d.bbox("bolt_catch_serration_%d" % k, [0.0168, yy - 0.0005, Z(400.5)], [0.0173, yy + 0.0005, Z(412.5)], 0.0002, 1)
# Magazine release (right side): the button in the fence's pocket at the
# rear of the magwell, over the front of the trigger guard (photograph:
# button centre (407, 176), the fence round its top, front and bottom).
d.prism("mag_release_pocket", zy([(394, 156), (421, 156), (419, 191), (396, 191)]), 0.002, x=-0.0135, bevel=0.0004, seg=2)
d.prism("mag_release_fence_top", zy([(393, 148), (441, 148), (438, 156), (393, 156)]), 0.005, x=-0.015, bevel=0.0008, seg=2)
d.prism("mag_release_fence_front", zy([(420, 156), (431, 156), (427, 196), (418, 196)]), 0.005, x=-0.015, bevel=0.0008, seg=2)
d.prism("mag_release_fence_bottom", zy([(395, 191), (424, 191), (424, 198), (397, 198)]), 0.005, x=-0.015, bevel=0.0008, seg=2)
d.lathe("mag_release", [[0, 0], [0.0049, 0], [0.0049, 0.0036], [0.0043, 0.0042], [0, 0.0042]], [-0.0145, Y(176), Z(407)], 48, 10, axis="-x")
if hi:
    for k in range(7):
        d.bbox("mag_release_ridge_%d" % k, [-0.0190, Y(176) - 0.0036, Z(407) - 0.0035 + k * 0.0011], [-0.0186, Y(176) + 0.0036, Z(407) - 0.003 + k * 0.0011], 0.0001, 1)
# Markings: recessed engravings with a paint fill (wkit.engrave); the
# receiver faces under them are sunk 0.4 mm on the master (prism sink). The fire
# selector is M4A1 (SAFE / SEMI / AUTO, no BURST): SAFE forward of the hub,
# SEMI over it, AUTO behind it, each with a pointer tick toward the hub.
H_SEL = 0.0026
ticks = []
for ang in (0, 90, 180):
    c, s_ = round(math.cos(math.radians(ang)), 6), round(math.sin(math.radians(ang)), 6)
    r0, r1, w = 0.0058, 0.0084, H_SEL / 7.0
    za, zb = sorted([SEL_Z + c * r0, SEL_Z + c * r1])
    ya, yb = sorted([SEL_Y + s_ * r0, SEL_Y + s_ * r1])
    ticks.append((za - w / 2 if c == 0 else za, zb + w / 2 if c == 0 else zb, ya - w / 2 if s_ == 0 else ya, yb + w / 2 if s_ == 0 else yb))
d.engrave("lower_receiver", 0.0125, 1, H_SEL, [("SAFE", SEL_Z + 0.0215, SEL_Y - H_SEL / 2)], [ticks[0]])
d.engrave("lower_receiver", 0.0125, 1, H_SEL, [("SEMI", SEL_Z, SEL_Y + 0.0105 - H_SEL / 2)], [ticks[1]])
d.engrave("lower_receiver", 0.0125, 1, H_SEL, [("AUTO", SEL_Z - 0.0215, SEL_Y - H_SEL / 2)], [ticks[2]])
d.engrave("magwell", 0.0155, 1, 0.0022, [("PROPERTY OF U.S. GOVT", Z(456), Y(196))])
d.engrave("magwell", 0.0155, 1, 0.0028, [("M4A1 CARBINE", Z(456), Y(204)), ("CAL. 5.56 MM", Z(456), Y(212))])
d.engrave("upper_receiver", 0.0135, 1, 0.0035, [("M4", Z(470), Y(130))])

# ---- pistol grip (polymer) -----------------------------------------------------
grip = [(x - 4 if y > 205 else x, y) for x, y in [(290, 196), (336, 196), (336, 214), (331, 232), (334, 240), (329, 250), (323, 262), (318, 276), (302, 300), (296, 318), (288, 323), (252, 323), (238, 316), (236, 304), (248, 278), (262, 246), (274, 218), (283, 203)]]
d.prism("pistol_grip", zy(grip), 0.029, bevel=0.0045, seg=5)
if hi:
    # A2 checkering on both side panels, clipped to the panel inside the outline.
    import math
    ang = math.radians(-32)

    grip_zy = zy(grip)

    def inside_panel(z, y):
        # Inside the grip outline, 6 mm in from its edge, and below the frame.
        if y > Y(214):
            return False
        inside = False
        near = 1.0
        for (z0, y0), (z1, y1) in zip(grip_zy, grip_zy[1:] + grip_zy[:1]):
            if (y0 > y) != (y1 > y) and z < z0 + (y - y0) * (z1 - z0) / (y1 - y0):
                inside = not inside
            dz, dy = z1 - z0, y1 - y0
            s = max(0.0, min(1.0, ((z - z0) * dz + (y - y0) * dy) / (dz * dz + dy * dy)))
            near = min(near, math.hypot(z - z0 - s * dz, y - y0 - s * dy))
        return inside and near > 0.006

    for side in (1, -1):
        d.knurl_panel("pistol_grip_checkering", side * 0.0145, side, [Z(246), Y(318)], [Z(322), Y(232)], pitch=0.0016, height=0.00045, clip=inside_panel)

# ---- buffer tube, castle nut, end plate ------------------------------------------
d.lathe("buffer_tube", [[0, 0], [0.0146, 0], [0.0146, 0.1805], [0, 0.1805]], [0, BORE, -0.262], 96, 16)
d.bbox("buffer_tube_key", [-0.0045, BORE - 0.0172, -0.262], [0.0045, BORE - 0.012, -0.0835], 0.0006)
if hi:
    for k in range(6):
        d.cyl("buffer_tube_stop_%d" % k, 0.0021, 0.006, [0, BORE - 0.0185, -0.248 + k * 0.0272], axis="y", seg_hi=24)
d.lathe("castle_nut", [[0.0146, 0], [0.0178, 0], [0.0178, 0.011], [0.0146, 0.011]], [0, BORE, -0.0835], 96, 16, closed=False)
if hi:
    for k in range(8):
        a = k * 3.14159 / 4
        import math as _m
        cx, cy = 0.0172 * _m.cos(a), BORE + 0.0172 * _m.sin(a)
        d.box("castle_nut_lug_%d" % k, [cx - 0.0016, cy - 0.0016, -0.0835], [cx + 0.0016, cy + 0.0016, -0.0815])
d.lathe("end_plate", [[0.0146, 0], [0.0192, 0], [0.0192, 0.003], [0.0146, 0.003]], [0, BORE, -0.0725], 96, 16)
d.cyl("sling_loop", 0.0024, 0.03, [-0.015, BORE - 0.024, -0.0725], axis="x", seg_hi=24) if hi else None

# ---- stock (polymer) ------------------------------------------------------------
# The top front dips 5 mm for 2 cm: the charging handle pulled 80 mm clears it.
stock = [(29, 110), (34, 104), (212, 106), (219, 113), (240, 113), (240, 165), (200, 165), (200, 193), (145, 201), (100, 215), (98, 230), (52, 266), (42, 271), (33, 268), (30, 250)]
d.prism("stock", zy(stock, STOCK_SHIFT), 0.0290, bevel=0.003, seg=4)
# Side flutes: the outer skin is panels with real gaps where the slots are.
rows = [(133, 141), (143, 151)]
cols = [(40, 78), (78, 116), (116, 154), (154, 192), (192, 226)]
for side in (1, -1):
    xs = side * 0.0163
    d.prism("stock_skin_top_%d" % side, zy([(34, 106), (212, 107), (219, 114), (238, 114), (238, 133), (34, 133)], STOCK_SHIFT), 0.0034, x=xs, bevel=0.0012, seg=3)
    d.prism("stock_skin_low_%d" % side, zy([(34, 153), (238, 153), (238, 165), (200, 165), (200, 193), (145, 201), (100, 215), (98, 230), (52, 266), (42, 270), (34, 266)], STOCK_SHIFT), 0.0034, x=xs, bevel=0.0012, seg=3)
    d.prism("stock_skin_mid_%d" % side, zy([(34, 141), (238, 141), (238, 143), (34, 143)], STOCK_SHIFT), 0.0034, x=xs, bevel=0.0004, seg=2)
    for (c0, c1) in cols:
        d.prism("stock_skin_bar_%d_%d" % (side, c0), zy([(c0 - 2, 133), (c0 + 2, 133), (c0 + 2, 153), (c0 - 2, 153)], STOCK_SHIFT), 0.0034, x=xs, bevel=0.0006, seg=2)
    d.prism("stock_skin_end_%d" % side, zy([(224, 133), (238, 133), (238, 153), (224, 153)], STOCK_SHIFT), 0.0034, x=xs, bevel=0.0006, seg=2)
# Butt plate (rubber) and the sling slot bar, the adjustment latch.
d.prism("butt_pad", zy([(27, 108), (36, 106), (36, 270), (27, 268)], STOCK_SHIFT), 0.033, bevel=0.002, seg=3)
d.prism("stock_latch", zy([(140, 198), (152, 198), (152, 206), (140, 206)], STOCK_SHIFT), 0.012, bevel=0.0012, seg=3)

# ---- delta ring, handguard (RAS) ----------------------------------------------------
d.lathe("delta_ring", [[0.0098, 0], [0.0245, 0], [0.0245, 0.0045], [0.023, 0.006], [0.023, 0.0165], [0.0245, 0.018], [0.0245, 0.0225], [0.0098, 0.0225]], [0, BORE, 0.138], 96, 16, closed=False)
if hi:
    for k in range(36):
        import math as _m
        a = k * 2 * 3.14159 / 36
        cx, cy = 0.0236 * _m.cos(a), BORE + 0.0236 * _m.sin(a)
        d.box("delta_ring_rib_%d" % k, [cx - 0.0009, cy - 0.0009, 0.1442], [cx + 0.0009, cy + 0.0009, 0.1545])
ras_z0, ras_len = 0.1605, 0.165
c = 0.0125  # corner chamfer
oct_ = [[-0.0265, 0.0175 + c], [-0.0265 + c, 0.0175], [0.0265 - c, 0.0175], [0.0265, 0.0175 + c], [0.0265, 0.0705 - c], [0.0265 - c, 0.0705], [-0.0265 + c, 0.0705], [-0.0265, 0.0705 - c]]
def octagon(h, ch):
    return [[-h, BORE - h + ch], [-h + ch, BORE - h], [h - ch, BORE - h], [h, BORE - h + ch], [h, BORE + h - ch], [h - ch, BORE + h], [-h + ch, BORE + h], [-h, BORE + h - ch]]


def ccw(poly):
    area = sum(a[0] * b[1] - b[0] * a[1] for a, b in zip(poly, poly[1:] + poly[:1]))
    return poly if area > 0 else poly[::-1]


if True:  # both levels: the vents are real openings on the game mesh too
    # The diagonal faces are recessed 2.5 mm (the flats stay at full width);
    # strips and bars over each diagonal leave seven real vent openings.
    t = 0.0025
    d.prism_xy("handguard", octagon(0.0265, c + t * 1.41421), ras_len, z0=ras_z0, bevel=0.0006, seg=2)
    pitch, vent = 0.022, 0.015
    for qx, qy in ((1, 1), (-1, 1), (1, -1), (-1, -1)):
        A = (qx * 0.0265, BORE + qy * (0.0265 - c))
        B = (qx * (0.0265 - c), BORE + qy * 0.0265)
        n = (-qx * 0.70711 * t, -qy * 0.70711 * t)

        def strip(s0, s1):
            p0 = (A[0] + (B[0] - A[0]) * s0, A[1] + (B[1] - A[1]) * s0)
            p1 = (A[0] + (B[0] - A[0]) * s1, A[1] + (B[1] - A[1]) * s1)
            return ccw([[round(p0[0], 6), round(p0[1], 6)], [round(p1[0], 6), round(p1[1], 6)], [round(p1[0] + n[0], 6), round(p1[1] + n[1], 6)], [round(p0[0] + n[0], 6), round(p0[1] + n[1], 6)]])

        tag = "%d_%d" % (qx, qy)
        d.prism_xy("handguard_strip_a_" + tag, strip(0.0, 0.2), ras_len, z0=ras_z0, bevel=0.0005, seg=2)
        d.prism_xy("handguard_strip_b_" + tag, strip(0.8, 1.0), ras_len, z0=ras_z0, bevel=0.0005, seg=2)
        # Bars between the vents, and the solid ends.
        first = ras_z0 + (ras_len - (7 * pitch - (pitch - vent))) / 2.0
        edges = [ras_z0] + [first + k * pitch for k in range(7)] + [ras_z0 + ras_len]
        for k in range(len(edges) - 1):
            z_lo = edges[k] if k == 0 else edges[k] + vent
            z_hi = edges[k + 1]
            if z_hi - z_lo > 0.0005:
                d.prism_xy("handguard_bar_%s_%d" % (tag, k), strip(0.15, 0.85), z_hi - z_lo, z0=z_lo, bevel=0.0005, seg=2)
# Four rails, each a core and 16 teeth (top, bottom, left, right).
for name, (ax, sgn) in {"top": (1, 1), "bottom": (1, -1), "left": (0, 1), "right": (0, -1)}.items():
    reach = 0.0265 if ax == 0 else 0.0265
    base = (BORE if ax == 1 else 0.0) + sgn * reach
    if ax == 1:
        core = [[-0.0078, base], [0.0078, base], [0.0078, base + sgn * 0.0028], [-0.0078, base + sgn * 0.0028]]
        t = [[-0.0106, base + sgn * 0.0025], [0.0106, base + sgn * 0.0025], [0.0098, base + sgn * 0.0055], [-0.0098, base + sgn * 0.0055]]
    else:
        core = [[base, BORE - 0.0078], [base + sgn * 0.0028, BORE - 0.0078], [base + sgn * 0.0028, BORE + 0.0078], [base, BORE + 0.0078]]
        t = [[base + sgn * 0.0025, BORE - 0.0106], [base + sgn * 0.0055, BORE - 0.0098], [base + sgn * 0.0055, BORE + 0.0098], [base + sgn * 0.0025, BORE + 0.0106]]
    if sgn < 0:
        core, t = core[::-1], t[::-1]
    d.prism_xy("ras_rail_%s" % name, core, 0.162, z0=0.162, bevel=0.0004, seg=2)
    d.prism_xy("ras_rail_%s_teeth" % name, t, 0.00477, z0=0.1631, bevel=0.0008, seg=2)
    d.array_last(15 if hi else 15, [0, 0, 0.01])
# Rail numbers on the right rail's teeth faces (R14 to R28, even numbers).
if hi:
    for k, n in enumerate(range(14, 30, 2)):
        d.stamp("ras_rail_right", "R%d" % n, -0.0321, -1, 0.1631 + 2 * k * 0.01 + 0.0074, BORE - 0.0012, 0.0024)

# ---- barrel (parkerised) ------------------------------------------------------------------
barrel = [[0.0095, 0.135], [0.0095, 0.3253], [0.0083, 0.3253], [0.0083, Z(850) - 0.0], [0.0066, Z(852)], [0.0066, Z(876)], [0.0083, Z(878)], [0.0083, Z(945)], [0.0089, Z(946)], [0.0089, 0.4795]]
prof = [[0, 0]] + [[r, z - 0.135] for r, z in barrel] + [[0.0035, 0.4795 - 0.135], [0, 0.4795 - 0.135]]
d.lathe("barrel", prof, [0, BORE, 0.135], 96, 14)
# Gas tube above the barrel under the handguard.
d.cyl("gas_tube", 0.0024, 0.205, [0, BORE + 0.0135, 0.138], seg_hi=24, seg_lo=6)

# ---- front sight base (parkerised) ----------------------------------------------------------------
fsb = [(745, 100), (760, 92), (772, 80), (784, 64), (790, 54), (798, 50), (800, 60), (800, 106), (806, 112), (806, 140), (745, 140)]
d.prism("front_sight_base", zy([(745, 116), (806, 116), (806, 148), (800, 152), (751, 152), (745, 146)]), 0.020, bevel=0.0012)
# Each tower is a frame round an open triangular window: a rear strut, the
# top, and a front post (the photograph shows daylight through it).
for side, tag in ((1, "fsb_tower"), (-1, "fsb_tower_r")):
    d.prism(tag, zy([(748, 116), (760, 98), (774, 76), (786, 57), (792, 50), (800, 49), (803, 56), (803, 116), (796, 116), (796, 66), (791, 66), (780, 84), (768, 104), (760, 116)]), 0.0062, x=side * 0.0072, bevel=0.0009, seg=3)
d.prism("fsb_bridge", zy([(770, 104), (800, 104), (800, 116), (764, 116)]), 0.0175, bevel=0.0008, seg=2)
d.lathe("front_sight_post", [[0, 0], [0.0012, 0], [0.0012, 0.026], [0.0008, 0.028], [0, 0.028]], [0, 0.083, Z(785)], 24, 6, axis="y")
d.lathe("front_sight_detent", [[0, 0], [0.0022, 0], [0.0022, 0.003], [0, 0.003]], [0, 0.081, Z(785)], 24, 6, axis="y")
d.prism("bayonet_lug", zy([(780, 150), (800, 150), (800, 160), (786, 160)]), 0.008, bevel=0.0008, seg=2)
d.prism("sling_swivel", zy([(782, 152), (790, 152), (796, 168), (792, 172), (780, 168)]), 0.003, bevel=0.0005, seg=2)
for px in (758, 794):
    d.lathe("fsb_taper_pin_%d" % px, [[0, 0], [0.0013, 0], [0.0013, 0.021], [0, 0.021]], [-0.0105, Y(140), Z(px)], 24, 6, axis="x")

# ---- parts, materials, sockets ----------------------------------------------------------------------
anod = "anodized_aluminium"
park = "parkerized_steel"
poly = "polymer_black"
mats = {
    "markings": "stamped_marking",
    "upper_receiver": anod, "upper_receiver_bore": "receiver_interior", "upper_receiver_wall_top": anod, "upper_receiver_wall_bottom": anod, "upper_receiver_wall_rear": anod,
    "upper_receiver_wall_front": anod, "bolt_carrier": "phosphate_steel_worn", "barrel_extension": park, "port_cover_hinge": park, "forward_assist_housing": anod, "brass_deflector": anod, "top_rail": anod, "top_rail_teeth": anod,
    "lower_receiver": anod, "magwell": anod, "receiver_boss": anod, "trigger_guard": anod, "buffer_tube": anod, "buffer_tube_key": anod,
    "handguard": anod, "ras_rail_top": anod, "ras_rail_bottom": anod, "ras_rail_left": anod, "ras_rail_right": anod,
    "ras_rail_top_teeth": anod, "ras_rail_bottom_teeth": anod, "ras_rail_left_teeth": anod, "ras_rail_right_teeth": anod,
    "charging_handle": anod, "charging_handle_latch": anod, "end_plate": park, "castle_nut": park, "delta_ring": park,
    "pistol_grip": poly, "pistol_grip_checkering": poly, "stock": poly, "stock_latch": park, "butt_pad": "rubber",
    "barrel": park, "gas_tube": park, "front_sight_base": park, "fsb_tower": park, "fsb_tower_r": park, "fsb_bridge": park,
    "front_sight_post": park, "front_sight_detent": park, "bayonet_lug": park, "sling_swivel": park,
    "bolt_catch_boss": anod, "mag_release_pocket": anod, "mag_release_fence_top": anod, "mag_release_fence_front": anod, "mag_release_fence_bottom": anod,
}
for name in list(d.parts):
    if d.parts[name] is not None:
        continue  # set by its maker (engraving sheets and fills)
    m = mats.get(name)
    if m is None:
        if name.startswith(("stock_skin", "pistol_grip")):
            m = poly
        elif name.startswith(("handguard", "ras_rail")):
            m = anod
        else:
            m = park
    d.part(name, m)

d.cmds += [
    {"command": "add_bone", "name": "weapon", "position": [0, -0.03, -0.03], "tail": [0, -0.03, 0.1]},
]
for name, pos in [("optic", [0, 0.0758, 0.05]), ("muzzle", [0, BORE, 0.4795]), ("foregrip", [0, 0.0122, 0.255]), ("rail_side", [0.0318, BORE, 0.27]),
                  ("magazine", [0, 0.0129, 0.09]), ("optic_offset", [0, 0.076, 0.178]), ("grip_r", [0, -0.059, -0.042]), ("foregrip_l", [0.0423, -0.0488, 0.182])]:
    d.cmds.append({"command": "set_socket", "name": name, "bone": "weapon", "position": pos})
# Rail items author +x out from the rail face. The top rail turns them so +x
# is up (forward of every optic's footprint, under every sight line); the
# right rail turns them half round the bore.
d.cmds.append({"command": "set_socket", "name": "rail_top", "bone": "weapon", "position": [0, 0.0758, 0.232], "rotation": [0, 0, 90]})
d.cmds.append({"command": "set_socket", "name": "rail_side_r", "bone": "weapon", "position": [-0.0318, BORE, 0.27], "rotation": [0, 0, 180]})
n = d.write(out)
print(lod, n, "commands,", len(d.parts), "parts")
