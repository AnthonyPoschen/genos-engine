"""ak_body.py LOD OUT.json: the AKM-pattern rifle body as a mesh_do command
list (LOD hi or lo). The body holds the stamped receiver with its dust
cover, the front and rear trunnions, the barrel, gas block and gas tube, the
front sight, the rear sight base, the bolt carrier with its charging handle,
the safety lever, the trigger group parts that show, the magazine catch, the
pistol grip, the cleaning rod, the left side rail and the sling swivel.
The stock, the handguards, the rear sight leaf, the magazine, the muzzle
device and the optic are attachments (ak_attach.py).

Outlines come from the primary photograph's landmarks (mm, akkit frame).
"""
import sys

from akkit import (BAKE, BLUED, BOLT_FACE, Doc, FOREGRIP_L, GRIP_R, INTERIOR, IN_HALF, MACH, MAGWELL, PAINT, PORT, REC_BOT, REC_FRONT,
                   REC_HALF, REC_TOP, SEAT, WALL, m, mirror_x, mm, rivet, socket, xy)

lod, out = sys.argv[1], sys.argv[2]
# The receiver, the cover and the guard are blued black like the barrel (the
# lead review: painted grey read flat).
PAINT = BLUED
d = Doc(lod)
hi = d.hi
mats = {}

# ---- receiver: a hollow stamped box -------------------------------------------------------------
# Left wall: the full side outline, 1.2 mm sheet. Its face is sunk on the
# master so the selector marks and rivets bake (wkit prism sink).
left = [(0, REC_BOT), (REC_FRONT, REC_BOT), (REC_FRONT, REC_TOP), (0, REC_TOP)]
d.prism("receiver", mm(left), m(WALL), x=m(REC_HALF - WALL / 2), bevel=0.0004, seg=2)
# Right wall in pieces round the ejection port; the charging handle runs in
# the slot over the wall's top edge (y 15 to 23, under the cover's skirt).
p0, p1, pb = PORT
for name, outline in [("receiver_wall_low", [(0, REC_BOT), (REC_FRONT, REC_BOT), (REC_FRONT, pb), (0, pb)]),
                      ("receiver_wall_rear", [(0, pb), (p0, pb), (p0, REC_TOP), (0, REC_TOP)]),
                      ("receiver_wall_front", [(p1, pb), (REC_FRONT, pb), (REC_FRONT, REC_TOP), (p1, REC_TOP)])]:
    # The lower piece carries the selector marks: sunk on the master (wkit prism sink).
    d.prism(name, mm(outline), m(WALL), x=-m(REC_HALF - WALL / 2), sink=0.0004 if name in ("receiver_wall_low", "receiver_wall_rear") else 0.0)
    mats[name] = PAINT
# Floor: a sheet under the bolt, open over the magazine.
for z0, z1 in [(12.0, MAGWELL[0]), (MAGWELL[1], 212.0)]:
    d.box("receiver_floor", [-m(IN_HALF), m(REC_BOT), m(z0)], [m(IN_HALF), m(REC_BOT + WALL), m(z1)])
# The inside is lined with a dark grey skin (receiver_interior), so it reads
# as a space through the port, not a black face (the M4 lesson).
SK = 0.6
d.box("receiver_bore", [m(IN_HALF - SK), m(REC_BOT + WALL), m(12)], [m(IN_HALF), m(REC_TOP), m(212)])
d.box("receiver_bore", [-m(IN_HALF), m(REC_BOT + WALL), m(12)], [-m(IN_HALF - SK), m(pb), m(212)])
mats["receiver_bore"] = INTERIOR
# Rear trunnion (the stock's tang screws into it) and the lower tang under the grip.
d.bbox("rear_trunnion", [-m(IN_HALF), m(REC_BOT + WALL), 0.0], [m(IN_HALF), m(REC_TOP), m(12)], 0.0006)
d.prism("rear_trunnion", mm([(0, REC_BOT), (20, REC_BOT), (12, -39.5), (0, -38)]), m(14), bevel=0.0008)
# Front trunnion: a lower block round the chamber and two cheeks; the bolt
# carrier's top runs between the cheeks to the gas piston.
d.bbox("front_trunnion", [-m(IN_HALF), m(REC_BOT + WALL), m(213)], [m(IN_HALF), m(9.0), m(REC_FRONT)], 0.0006)
for s in (1, -1):
    lo_x, hi_x = sorted([s * 6.8, s * IN_HALF])
    d.box("front_trunnion", [m(lo_x), m(9.0), m(213)], [m(hi_x), m(REC_TOP), m(REC_FRONT)])
# The chamber face (the gate's chamber part): the trunnion's rear face with
# the chamber mouth, 0.2 mm in front of the bolt face.
d.lathe("barrel_extension", [[0.0058, 0.0], [0.0090, 0.0], [0.0090, 0.0010], [0.0058, 0.0010]], [0, 0, m(212.0)], 64, 16, closed=True)
d.lathe("barrel_extension", [[0.0, 0.0002], [0.0058, 0.0002], [0.0058, 0.0006], [0.0, 0.0006]], [0, 0, m(212.0)], 48, 12)
mats["barrel_extension"] = MACH
# Rivets: the trunnion and trigger group rivets on both sides.
for s in (1, -1):
    for z, y in [(5, -8), (5, -20), (225, -4), (240, -4), (225, -20), (240, -20), (70, -14), (110, -14), (136, -14)]:
        rivet(d, "receiver_rivets", z, y, s)
mats["receiver_rivets"] = PAINT
# The dovetail side rail on the left (holds the optic mount).
d.prism("side_rail", mm([(98, -14), (196, -14), (196, 8), (98, 8)]), m(2.2), x=m(REC_HALF + 1.1), bevel=0.0006)
d.prism_xy("side_rail", xy([[REC_HALF + 2.2, -12.5], [REC_HALF + 5.2, -11.0], [REC_HALF + 5.2, 5.0], [REC_HALF + 2.2, 6.5]]), m(96), z0=m(99), bevel=0.0004)
mats["side_rail"] = BLUED

# ---- dust cover ---------------------------------------------------------------------------------------
# A solid cover over the receiver top with a recess over the carrier; the
# right skirt stops at y 23 (the handle slot), the left comes down to 11.
cover = [[16.6, 20.0], [16.6, 25.0], [14.2, 30.8], [8.0, 33.6], [0.0, 34.1], [-8.0, 33.6], [-14.2, 30.8], [-16.6, 25.0], [-16.6, 20.0]]
# Convex pieces (a concave cap fans across the recess): the top over the
# carrier, and the long skirt on the left down over the receiver wall.
d.prism_xy("dust_cover", xy(cover), m(225.3 - 16.0), z0=m(16.0), bevel=0.0008)
d.prism_xy("dust_cover", xy([[16.6, 11.0], [16.6, 20.0], [REC_HALF, 20.0], [REC_HALF, 11.0]]), m(225.3 - 16.0), z0=m(16.0))
# The rear end turns down over the rear trunnion, with the recoil spring
# guide's button through it.
d.prism("dust_cover_rear", mm([(5.0, 20.0), (15.5, 20.0), (15.5, 33.8), (12.0, 31.5), (7.5, 26.0)]), m(31.0), bevel=0.0012)
d.cyl("recoil_spring_button", m(4.2), m(4.0), [0, m(19.0), m(1.5)], seg_hi=32, seg_lo=10, chamfer=0.0008)
mats["recoil_spring_button"] = BLUED
# Three stiffening ribs pressed across the cover.
for z in (75.0, 125.0, 175.0):
    rib = [[x * 1.02, y + 0.7] for x, y in [[-14.0, 30.8], [-8.0, 33.6], [0.0, 34.1], [8.0, 33.6], [14.0, 30.8]]]
    rib = rib + [[x, y - 1.4] for x, y in reversed(rib)]
    d.prism_xy("dust_cover_ribs", xy(rib), m(5.0), z0=m(z), bevel=0.0006)
mats.update({"dust_cover": PAINT, "dust_cover_rear": PAINT, "dust_cover_ribs": PAINT, "receiver": PAINT, "receiver_floor": PAINT, "rear_trunnion": PAINT, "front_trunnion": BLUED})

# ---- barrel, rear sight base, gas system --------------------------------------------------------------
bar = [[0.0, 0.0], [0.0112, 0.0], [0.0112, m(300 - 250)], [0.0098, m(318 - 250)], [0.0085, m(340 - 250)], [0.0085, m(470 - 250)],
       [0.0073, m(520 - 250)], [0.0073, m(611.5 - 250)], [0.0068, m(613 - 250)], [0.0068, m(625 - 250)], [0.0, m(625 - 250)]]
d.lathe("barrel", bar, [0, 0, m(250)], 64, 16)
d.lathe("barrel_bore", [[0.0, 0.0], [0.0039, 0.0], [0.0039, 0.0004], [0.0, 0.0004]], [0, 0, m(625.0)], 32, 8)
mats.update({"barrel": BLUED, "barrel_bore": INTERIOR})
# The rear sight block over the barrel's breech: a hollow for the gas
# piston (the carrier's top runs through it), the leaf's base on top and the
# ring that holds the upper handguard's rear.
# Over the trunnion its bottom is at y 20 (the charging handle runs under
# it); in front of the receiver at 19 with cheeks either side of the piston.
d.prism("rear_sight_block", mm([(225.3, 20.0), (255.0, 20.0), (255.0, 19.0), (299.4, 19.0), (299.4, 30.0), (293.0, 38.2), (285.0, 38.2), (280.0, 37.5), (262.0, 36.5), (232.0, 35.5), (225.3, 34.1)]), m(22.0), bevel=0.001)
for s in (1, -1):
    d.prism("rear_sight_block", mm([(255.0, 9.0), (299.4, 9.0), (299.4, 19.0), (255.0, 19.0)]), m(4.2), x=s * m(8.9))
d.prism("rear_sight_block", mm([(255.0, -12.0), (299.4, -12.0), (299.4, 9.0), (255.0, 9.0)]), m(26.0), bevel=0.001)
mats["rear_sight_block"] = BLUED
# Gas tube (the upper handguard covers its rear) and gas block with its 45 degree port.
d.lathe("gas_tube", [[0.0056, 0.0], [0.0082, 0.0], [0.0082, m(466 - 299)], [0.0056, m(466 - 299)]], [0, m(22.5), m(299.4)], 48, 12, closed=True)
d.prism("gas_block", mm([(464.3, 31.0), (487.9, 31.0), (515.6, 8.2), (515.6, -16.4), (488.8, -16.4), (472.0, -12.0), (464.3, 10.0)]), m(19.0), bevel=0.0015)
d.lathe("gas_block_collar", [[0.0, 0.0], [0.0098, 0.0], [0.0098, m(9.0)], [0.0, m(9.0)]], [0, m(22.5), m(461.0)], 48, 12)
mats.update({"gas_tube": BLUED, "gas_block": BLUED, "gas_block_collar": BLUED})
# The upper handguard's front retainer ring on the gas tube.
d.lathe("handguard_retainer", [[0.0, 0.0], [0.0095, 0.0], [0.0095, m(6.0)], [0.0, m(6.0)]], [0, m(22.5), m(405.0)], 48, 12)
d.prism("lower_handguard_retainer", mm([(405.5, -24.0), (414.0, -24.0), (414.0, 12.0), (405.5, 12.0)]), m(30.0), bevel=0.0008)
mats.update({"handguard_retainer": BLUED, "lower_handguard_retainer": BLUED})

# ---- front sight ------------------------------------------------------------------------------------------
d.prism("front_sight_base", mm([(587.4, -12.5), (611.5, -12.5), (611.5, 9.0), (606.0, 12.0), (592.0, 12.0), (587.4, 9.0)]), m(19.0), bevel=0.0012)
d.prism("front_sight_tower", mm([(593.0, 11.0), (609.5, 11.0), (609.5, 30.0), (606.0, 32.0), (597.0, 32.0), (593.0, 30.0)]), m(11.0), bevel=0.0008)
# The hood: a ring round the post, open at the top for the sight tool.
hood = [[0.0096, 0.0], [0.0108, 0.0], [0.0108, m(13.2)], [0.0096, m(13.2)]]
d.lathe("front_sight_hood", hood, [0, m(38.5), m(595.6)], 48, 16, closed=True)
d.box("front_sight_post", [-m(1.0), m(30.0), m(600.0)], [m(1.0), m(46.0), m(603.0)])
d.cyl("front_sight_drum", m(4.5), m(14.0), [-m(7.0), m(24.0), m(601.5)], axis="x", seg_hi=32, seg_lo=10)
d.box("bayonet_lug", [-m(3.0), m(-21.0), m(588.0)], [m(3.0), m(-12.0), m(608.0)])
mats.update({"front_sight_base": BLUED, "front_sight_tower": BLUED, "front_sight_hood": BLUED, "front_sight_post": BLUED, "front_sight_drum": BLUED, "bayonet_lug": BLUED})
# Cleaning rod under the barrel, its head held in the front sight base.
d.cyl("cleaning_rod", m(3.0), m(607.0 - 262.0), [0, m(-13.6), m(262.0)], seg_hi=24, seg_lo=8)
d.cyl("cleaning_rod", m(3.6), m(6.0), [0, m(-13.6), m(601.0)], seg_hi=24, seg_lo=8)
mats["cleaning_rod"] = BLUED

# ---- bolt carrier group (role bolt_carrier) -----------------------------------------------------------
# A carrier body round the bolt, its top running forward between the
# trunnion's cheeks to the piston, and the charging handle on its right.
d.bbox("bolt_carrier", [-m(12.0), m(-8.0), m(114.0)], [m(12.0), m(18.5), m(206.0)], 0.0012)
d.bbox("bolt_carrier", [-m(6.2), m(9.6), m(206.0)], [m(6.2), m(18.5), m(299.0)], 0.0008)

d.cyl("bolt", m(8.8), m(BOLT_FACE - 186.0), [0, 0, m(186.0)], seg_hi=48, seg_lo=14)
d.lathe("bolt_face", [[0, 0], [0.0088, 0], [0.0088, 0.0001], [0.0082, 0.0003], [0.0021, 0.0003], [0.0021, 0.0001], [0, 0.0001]], [0, 0, m(BOLT_FACE)], 48, 12)
d.box("extractor", [-m(10.0), m(-1.5), m(190.0)], [-m(8.4), m(2.5), m(BOLT_FACE)])
# The handle: a stem out through the slot and a round knob.
d.bbox("charging_handle", [-m(25.0), m(15.6), m(226.0)], [-m(6.0), m(19.4), m(236.0)], 0.0008)
d.lathe("charging_handle", [[0, 0], [0.0042, 0], [0.0052, 0.0015], [0.0052, 0.009], [0.0042, 0.0108], [0, 0.0108]], [-m(24.0), m(17.5), m(231.0)], 32, 10, axis="-x")
for name in ("bolt", "bolt_face", "extractor", "charging_handle"):
    d.part(name, None, "bolt_carrier")
mats.update({"bolt_carrier": MACH, "bolt": MACH, "bolt_face": MACH, "extractor": MACH, "charging_handle": MACH})

# ---- fire controls ------------------------------------------------------------------------------------------
# Safety lever on the right: a sheet lever from its hub to a finger tab;
# at safe (up) its top edge closes the handle slot.
lever = [(51.0, -3.2), (53.5, -9.0), (60.4, -11.0), (150.0, 4.0), (160.0, 6.5), (163.0, 10.5), (161.0, 14.8), (150.0, 14.8), (60.4, 4.6), (53.5, 2.6)]
d.prism("selector_lever", mm(lever), m(2.2), x=-m(REC_HALF + 1.2), bevel=0.0005, seg=2)
d.bbox("selector_tab", [-m(REC_HALF + 7.5), m(7.0), m(152.0)], [-m(REC_HALF + 2.2), m(14.8), m(161.0)], 0.0008)
d.cyl("selector_hub", m(6.0), m(2.6), [-m(REC_HALF), m(-3.2), m(60.4)], axis="-x", seg_hi=32, seg_lo=10, chamfer=0.0005)
for name in ("selector_tab", "selector_hub"):
    d.part(name, None, "selector_lever")
mats["selector_lever"] = BLUED
# Selector marks on the receiver's right side in front of the lever's tab:
# engraved ticks at its auto and semi detents (generic, no letters; safe is
# the lever up, over the port's edge).
if hi:
    import math
    ticks = []
    for deg in (8.0, 16.0):
        a = math.radians(-deg)
        # the tab's front corner (163, 11) about the pivot (60.4, -3.2)
        dz, dy = 163.0 - 60.4, 11.0 + 3.2
        z = 60.4 + dz * math.cos(a) - dy * math.sin(a)
        y = -3.2 + dz * math.sin(a) + dy * math.cos(a)
        ticks.append((m(z + 2.0), m(z + 7.0), m(y - 0.6), m(y + 0.6)))
    # The auto tick is on the wall behind the port, the semi tick under it.
    d.engrave("receiver_wall_rear", -m(REC_HALF), -1, 0.003, rects=ticks[:1])
    d.engrave("receiver_wall_low", -m(REC_HALF), -1, 0.003, rects=ticks[1:])
# Trigger guard (stamped strip), trigger, hammer pin heads and the magazine catch.
d.prism("trigger_guard", mm([(66.0, REC_BOT), (71.5, REC_BOT), (80.5, -62.8), (119.0, -62.8), (120.8, REC_BOT), (126.5, REC_BOT), (124.5, -66.5),
                              (120.8, -68.6), (77.7, -68.6), (74.0, -66.8)]), m(9.0), bevel=0.0008)
d.prism("trigger", mm([(86.0, REC_BOT), (93.0, REC_BOT), (93.5, -40.0), (98.0, -50.0), (99.2, -57.5), (96.5, -58.8), (92.0, -52.5),
                        (88.0, -46.0), (85.6, -38.0)]), m(6.0), bevel=0.0007)
d.prism("mag_catch", mm([(126.8, REC_BOT), (141.0, REC_BOT), (140.0, -36.0), (137.6, -50.0), (136.5, -66.0), (133.5, -70.5), (129.5, -69.0),
                          (130.4, -52.0), (128.0, -36.0)]), m(12.0), bevel=0.0008)
mats.update({"trigger_guard": PAINT, "trigger": BLUED, "mag_catch": BLUED})

# ---- pistol grip ------------------------------------------------------------------------------------------------
grip = [(13.0, REC_BOT), (66.0, REC_BOT), (64.5, -42.0), (61.0, -56.0), (58.5, -70.0), (53.0, -86.0), (48.0, -100.0), (41.5, -122.0), (39.1, -131.8), (30.0, -134.5),
        (15.0, -131.5), (2.5, -123.0), (2.7, -104.5), (6.0, -80.0), (10.0, -52.0)]
d.prism("pistol_grip", mm(grip), m(28.0), bevel=0.0065, seg=5)
d.lathe("pistol_grip_screw", [[0, 0], [0.0036, 0], [0.0036, 0.0012], [0, 0.0016]], [0, m(-133.5), m(25.0)], 24, 8, axis="y")
d.part("pistol_grip_screw", None, "pistol_grip")
mats.update({"pistol_grip": BAKE, "pistol_grip_screw": BLUED})
# The rear sling loop on the left of the receiver's front (the stock carries the other).
d.lathe("sling_loop", [[0.0035, 0.0], [0.0055, 0.0], [0.0055, 0.002], [0.0035, 0.002]], [m(REC_HALF + 2.0), m(-20.0), m(248.0)], 24, 8, axis="x", closed=True)
mats["sling_loop"] = BLUED

# ---- parts, materials, sockets -------------------------------------------------------------------------------
for name in list(d.parts):
    if d.parts[name] is not None:
        continue
    d.part(name, mats.get(name, BLUED))
d.cmds.append({"command": "add_bone", "name": "weapon", "position": [0, -0.03, -0.03], "tail": [0, -0.03, 0.1]})
# Attachments authored in the body's frame hang on sockets at the origin;
# the magazine's socket is its seat, the muzzle's the brake's rear face.
for name in ("stock", "handguard", "rear_sight", "optic"):
    socket(d, name, [0, 0, 0])
socket(d, "muzzle", [0, 0, 611.5])
socket(d, "magazine", [0, SEAT[1], SEAT[0]])
socket(d, "grip_r", [0, GRIP_R[1], GRIP_R[0]])
socket(d, "foregrip_l", list(FOREGRIP_L))
n = d.write(out)
print(lod, n, "commands,", len(d.parts), "parts")
