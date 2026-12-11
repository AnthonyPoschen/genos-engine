"""ak_attach.py NAME LOD OUT.json: one AK attachment as a mesh_do command list.

Stocks, handguards, the rear sight leaf and the optic are authored in the
body's frame (their slot sockets are at the body's origin). A magazine's
origin is the body's `magazine` socket (the back of its body at the
receiver's bottom line); a muzzle device's is the brake's rear face (z
611.5 mm). Names:

  stock_laminated, stock_plain   fixed buttstock (laminated or plain wood)
  stock_underfolder              AKMS underfolding stock (stamped arms, butt plate)
  handguard_laminated, handguard_plain   lower and upper handguards
  rear_sight                     the tangent leaf with its slider and notch
  mag_steel_30, mag_bakelite_30, mag_rpk_40
  muzzle_brake, muzzle_thread_protector
  optic_pso1                     a generic PSO-1-type 4x24 sight on its side-rail mount
"""
import math
import sys

from akkit import BAKE, BLUED, Doc, FOREGRIP_L, GLASS, LAM, MACH, NOTCH, PAINT, PLAIN, REC_HALF, RUB, SEAT, m, mm, socket, xy

name, lod, out = sys.argv[1], sys.argv[2], sys.argv[3]
d = Doc(lod)
d.marking_part = name + "_markings"
hi = d.hi
mats = {}


def wood_of(n):
    return PLAIN if n.endswith("_plain") else LAM


# ---- fixed stock --------------------------------------------------------------------------------------
def stock_fixed(wood):
    # Side outline from the landmarks: comb from the receiver (y 5.9) down to
    # the heel (-4.1 at z -230), toe at -95, bottom line up to the tang.
    outline = [(0.0, 5.9), (-60.0, 4.6), (-150.0, 1.0), (-229.0, -3.5), (-232.0, -6.0), (-234.0, -40.0), (-236.0, -88.0), (-235.0, -94.0),
               (-229.0, -95.4), (-150.0, -66.0), (-60.0, -45.0), (-10.0, -38.0), (0.0, -37.3)]
    d.prism("stock", mm(outline[:]), m(40.0), bevel=0.006, seg=5)
    # The steel butt plate with its trap door, and the tang into the receiver.
    plate = [(-229.0, -2.5), (-236.5, -4.6), (-238.5, -40.0), (-238.5, -88.0), (-237.0, -96.5), (-229.5, -96.8), (-233.5, -88.0), (-233.6, -40.0), (-232.0, -6.0)]
    d.prism("butt_plate", mm(plate), m(41.0), bevel=0.001)
    d.bbox("butt_trap", [-m(9.0), m(-62.0), m(-239.2)], [m(9.0), m(-34.0), m(-237.6)], 0.0006)
    d.part("butt_trap", None, "butt_plate")
    d.prism("stock_tang", mm([(-28.0, -24.0), (0.0, -24.0), (0.0, -37.0), (-28.0, -34.0)]), m(14.0), bevel=0.0008)
    # The sling swivel plate under the stock with its loop.
    d.prism("stock_swivel", mm([(-195.0, -79.5), (-159.5, -71.0), (-159.5, -73.0), (-195.0, -81.5)]), m(14.0), bevel=0.0005)
    d.lathe("stock_swivel", [[0.004, 0.0], [0.0065, 0.0], [0.0065, 0.0024], [0.004, 0.0024]], [-m(1.2), m(-86.0), m(-176.0)], 24, 8, axis="x", closed=True)
    mats.update({"stock": wood, "butt_plate": BLUED, "stock_tang": BLUED, "stock_swivel": BLUED})


# ---- underfolder ------------------------------------------------------------------------------------------
def stock_underfolder():
    # Two stamped arms from the trunnion block under the receiver's rear,
    # each with its lightening slots, and the butt plate across their ends.
    d.prism("underfolder_block", mm([(-14.0, -38.0), (0.0, -38.0), (0.0, 5.0), (-14.0, 5.0)]), m(30.0), bevel=0.0012)
    for s in (1, -1):
        arm = [(-14.0, -6.0), (-215.0, -16.0), (-232.0, -22.0), (-232.0, -88.0), (-224.0, -90.0), (-215.0, -66.0), (-150.0, -48.0), (-14.0, -30.0)]
        d.prism("underfolder_arm_%d" % (1 if s > 0 else 2), mm(arm), m(2.5), x=s * m(14.0), bevel=0.0006)
        d.part("underfolder_arm_%d" % (1 if s > 0 else 2), None, "underfolder_block")
    for z0 in (-60.0, -110.0, -160.0):
        d.box("underfolder_strut", [-m(12.8), m(-30.0 + (z0 + 14) * 0.08), m(z0 - 8)], [m(12.8), m(-25.0 + (z0 + 14) * 0.08), m(z0)])
    d.part("underfolder_strut", None, "underfolder_block")
    d.prism("underfolder_butt", mm([(-238.0, -18.0), (-232.0, -18.0), (-232.0, -92.0), (-238.0, -92.0)]), m(30.0), bevel=0.0012)
    d.part("underfolder_butt", None, "underfolder_block")
    d.cyl("underfolder_pivot", m(4.0), m(32.0), [-m(16.0), m(-31.0), m(-7.0)], axis="x", seg_hi=32, seg_lo=10)
    d.part("underfolder_pivot", None, "underfolder_block")
    mats.update({"underfolder_block": BLUED})


# ---- handguards ---------------------------------------------------------------------------------------------
def handguard(wood):
    lower = [(254.0, 15.0), (405.5, 15.0), (405.5, -20.4), (395.0, -24.5), (330.0, -31.0), (282.1, -32.7), (262.0, -31.5), (254.0, -29.5)]
    d.prism("lower_handguard", mm(lower), m(44.0), bevel=0.0055, seg=4)
    # Finger grooves on its sides: shallow flats pressed in on the master.
    upper = [[-15.0, 15.4], [15.0, 15.4], [15.0, 27.0], [12.5, 33.6], [6.5, 37.4], [0.0, 38.2], [-6.5, 37.4], [-12.5, 33.6], [-15.0, 27.0]]
    d.prism_xy("upper_handguard", xy(list(reversed(upper))), m(404.8 - 301.0), z0=m(301.0), bevel=0.002)
    # Its steel rear ring in the rear sight block.
    ring = [[-15.6, 15.4], [15.6, 15.4], [15.6, 27.6], [13.0, 34.3], [6.8, 38.0], [0.0, 38.9], [-6.8, 38.0], [-13.0, 34.3], [-15.6, 27.6]]
    d.prism_xy("upper_handguard_ring", xy(list(reversed(ring))), m(4.0), z0=m(299.4), bevel=0.0005)
    if hi:
        # Four long flutes along each side of the upper handguard.
        for s in (1, -1):
            for k in range(2):
                y0 = 22.0 + 6.0 * k
                d.prism("upper_handguard_flutes", mm([(310.0, y0), (396.0, y0), (396.0, y0 + 2.2), (310.0, y0 + 2.2)]), m(0.8), x=s * m(14.7 if k == 0 else 13.6))
        d.part("upper_handguard_flutes", None, "upper_handguard")
    mats.update({"lower_handguard": wood, "upper_handguard": wood, "upper_handguard_ring": BLUED})
    socket(d, "foregrip_l", list(FOREGRIP_L), bone=None)


# ---- rear sight -------------------------------------------------------------------------------------------------
def rear_sight():
    z_h, y_h = 289.9, 40.0
    z_n, y_n = NOTCH[0], NOTCH[1] - 0.8
    d.prism("rear_sight_leaf", mm([(z_n, y_n - 2.0), (z_h, y_h - 2.0), (z_h + 3.0, y_h - 0.5), (z_h, y_h + 1.2), (z_n, y_n)]), m(12.0), bevel=0.0004)
    # The notch ears at the leaf's rear: two posts round a square notch.
    for s in (1, -1):
        lo_x, hi_x = sorted([s * 1.1, s * 6.0])
        d.bbox("rear_sight_notch", [m(lo_x), m(y_n - 1.0), m(z_n)], [m(hi_x), m(48.6), m(z_n + 3.2)], 0.0003)
    d.box("rear_sight_notch", [-m(1.2), m(y_n - 1.0), m(z_n)], [m(1.2), m(NOTCH[1]), m(z_n + 3.2)])
    d.part("rear_sight_notch", None, "rear_sight_leaf")
    # The slider with its catch, round the leaf.
    zs = 277.1
    slope = (y_h - y_n) / (z_h - z_n)
    ys = y_n + (zs - z_n) * slope
    d.bbox("rear_sight_slider", [-m(7.5), m(ys - 3.2), m(zs - 4.0)], [m(7.5), m(ys + 1.6), m(zs + 4.0)], 0.0005)
    d.bbox("rear_sight_slider", [m(7.5), m(ys - 2.6), m(zs - 2.5)], [m(10.0), m(ys + 1.0), m(zs + 2.5)], 0.0004)
    d.part("rear_sight_slider", None, "rear_sight_leaf")
    # Range marks on the leaf's top: engraved ticks (master only).
    mats.update({"rear_sight_leaf": BLUED})
    # The iron sight's line: the notch bottom, along +z.
    socket(d, "sight_line", [0.0, NOTCH[1], NOTCH[0]], bone=None)


# ---- magazines --------------------------------------------------------------------------------------------------
# Side outline points down the magazine from the landmarks (mm, body frame):
# back and front curves, top to floor plate.
BACK = [(146.7, -27.7), (150.4, -38.6), (155.8, -61.3), (160.4, -84.0), (169.5, -106.8), (182.2, -129.5), (195.8, -152.2), (209.4, -170.4), (227.6, -186.3), (251.2, -195.4)]
FRONT = [(207.2, -27.7), (207.0, -38.6), (214.0, -61.3), (225.3, -84.0), (241.2, -106.8), (257.1, -124.9), (273.0, -138.6), (286.7, -147.7)]


def extend(points, n_extra, step_deg, length):
    """Carry a curve on past its end: each step turns `step_deg` more."""
    out = list(points)
    (z0, y0), (z1, y1) = out[-2], out[-1]
    a = math.atan2(y1 - y0, z1 - z0)
    for _ in range(n_extra):
        a += math.radians(step_deg)
        z1, y1 = z1 + length * math.cos(a), y1 + length * math.sin(a)
        out.append((z1, y1))
    return out


def magazine(kind):
    sz, sy = SEAT
    rpk = kind == "rpk"
    back, front = BACK[:], FRONT[:]
    if rpk:
        # The 40-round body is longer on the same curve (DIMENSIONS.md: chords 190 and 250 mm).
        back = extend(back, 3, 4.0, 22.0)
        front = extend(front, 2, 3.0, 26.0)
    floor_back = back[-1]
    floor_front = front[-1]
    # Outline in the magazine's frame (origin at the seat).
    body = front + [floor_front, floor_back] + list(reversed(back))
    loc = [(z - sz, y - sy) for z, y in body]
    width = 26.0
    material = {"steel": BLUED, "bakelite": BAKE, "rpk": BLUED}[kind]
    d.prism("mag_body", mm(loc), m(width), bevel=0.0012 if kind != "bakelite" else 0.0022, seg=3, sink=0.001 if kind != "bakelite" else 0.0)
    # Pressed ribs on the steel bodies (raised on the master and the game
    # mesh): a long rib down each side's middle and short ribs at the top.
    if kind != "bakelite":
        rib = []
        for (bz, by), (fz, fy) in zip(back, front):
            rib.append((bz + 0.45 * (fz - bz) - sz, by + 0.45 * (fy - by) - sy))
        rib = rib[1:]
        for s in (1, -1):
            pts = [(z - 3.0, y) for z, y in rib] + [(z + 3.0, y) for z, y in reversed(rib)]
            d.prism("mag_ribs", mm(pts), m(1.6), x=s * m(width / 2.0 - 0.5), bevel=0.0006)
        d.part("mag_ribs", None, "mag_body")
    # Floor plate (it slides on the body's rails) and its tab.
    fb, ff = floor_back, floor_front
    ang = math.atan2(ff[1] - fb[1], ff[0] - fb[0])
    nz, ny = math.sin(ang), -math.cos(ang)
    plate = [(fb[0] - sz - 2, fb[1] - sy), (ff[0] - sz + 2, ff[1] - sy), (ff[0] - sz + 2 + 3.5 * nz, ff[1] - sy + 3.5 * ny), (fb[0] - sz - 2 + 3.5 * nz, fb[1] - sy + 3.5 * ny)]
    d.prism("mag_floorplate", mm(plate), m(width + 2.0), bevel=0.0008)
    d.part("mag_floorplate", None, "mag_body")
    # The front lug that hooks into the receiver and the rear lug the catch holds.
    d.bbox("mag_front_lug", [-m(5.0), m(-1.0), m(207.2 - sz - 1.0)], [m(5.0), m(4.0), m(207.2 - sz + 3.5)], 0.0005)
    d.bbox("mag_rear_lug", [-m(6.0), m(-6.5), m(-2.5)], [m(6.0), m(-2.0), m(0.2)], 0.0005)
    d.part("mag_front_lug", None, "mag_body")
    d.part("mag_rear_lug", None, "mag_body")
    # Inside the receiver: the feed lips over the top and the follower at
    # their top, as on an empty magazine (seen through the port).
    lip_top = -11.0 - sy
    zr, zf = 1.5, 207.2 - sz - 3.0
    for s in (1, -1):
        lo_x, hi_x = sorted([s * 5.2, s * 9.0])
        d.box("mag_feed_lips", [m(lo_x), 0.0, m(zr)], [m(hi_x), m(lip_top), m(zf)])
        lo_x, hi_x = sorted([s * 3.6, s * 9.0])
        d.box("mag_feed_lips", [m(lo_x), m(lip_top - 1.2), m(zr + 8.0)], [m(hi_x), m(lip_top), m(zr + 30.0)])
    d.box("mag_feed_lips", [-m(9.0), 0.0, m(zr)], [m(9.0), m(3.0), m(zr + 1.2)])
    d.box("mag_feed_lips", [-m(9.0), 0.0, m(zf - 1.2)], [m(9.0), m(3.0), m(zf)])
    d.part("mag_feed_lips", None, "mag_body")
    d.bbox("mag_follower", [-m(5.0), m(lip_top - 6.0), m(zr + 1.4)], [m(5.0), m(lip_top - 1.3), m(zf - 1.4)], 0.0005)
    mats.update({"mag_body": material, "mag_floorplate": material, "mag_follower": BLUED if kind != "bakelite" else BAKE, "mag_feed_lips": material})


# ---- muzzle devices ------------------------------------------------------------------------------------------------
def muzzle_brake():
    # A tube on the barrel's thread, its front cut on a slant: the lower lip
    # runs 15 mm past the upper one, so the gas pushes the muzzle down and left.
    # Threaded on the barrel (r 6.8 mm to the crown, 13.5 mm in), then the bore.
    d.lathe("muzzle_brake", [[0.0069, 0.0], [0.0083, 0.0], [0.0083, m(17.3)], [0.0044, m(17.3)], [0.0044, m(13.6)], [0.0069, m(13.6)]], [0, 0, 0.0], 64, 16, closed=True)
    lip = []
    for k in range(13):
        a = math.radians(200 + 140 * k / 12.0)
        lip.append([round(8.3 * math.cos(a), 3), round(8.3 * math.sin(a), 3)])
    for k in range(13):
        a = math.radians(340 - 140 * k / 12.0)
        lip.append([round(4.4 * math.cos(a), 3), round(4.4 * math.sin(a), 3)])
    d.prism_xy("muzzle_brake_lip", xy(lip), m(15.0), z0=m(17.3), bevel=0.0004)
    d.part("muzzle_brake_lip", None, "muzzle_brake")
    # The detent pin's hole collar on the right and the bore's dark face.
    d.cyl("muzzle_brake_detent", m(1.6), m(1.2), [-m(8.0), 0.0, m(4.0)], axis="-x", seg_hi=16, seg_lo=6)
    d.part("muzzle_brake_detent", None, "muzzle_brake")
    mats.update({"muzzle_brake": BLUED})


def muzzle_thread_protector():
    d.lathe("thread_protector", [[0.0069, 0.0], [0.0084, 0.0], [0.0084, m(13.6)], [0.0069, m(13.6)]], [0, 0, 0.0], 64, 16, closed=True)
    d.lathe("thread_protector", [[0.0, m(13.6)], [0.0084, m(13.6)], [0.0084, m(15.0)], [0.0076, m(16.0)], [0.0, m(16.0)]], [0, 0, 0.0], 64, 16)
    mats.update({"thread_protector": BLUED})


# ---- PSO-1-type optic ---------------------------------------------------------------------------------------------------
SCOPE_X, SCOPE_Y = 12.0, 72.0


def optic_pso1():
    ax = [m(SCOPE_X), m(SCOPE_Y)]
    # Side-rail clamp on the left rail (z 99 to 195), a throw lever, and an
    # arm up and over to the scope's body.
    xr = REC_HALF + 5.2
    d.prism("pso_mount", mm([(112.0, -14.0), (184.0, -14.0), (184.0, 9.0), (112.0, 9.0)]), m(7.0), x=m(xr + 3.5), bevel=0.0012)
    d.prism_xy("pso_mount_jaw", xy([[xr - 2.9, -12.4], [xr, -12.4], [xr, -9.0], [xr - 1.6, -10.6]]), m(72.0), z0=m(112.0))
    d.prism_xy("pso_mount_jaw", xy([[xr - 1.6, 4.6], [xr, 3.0], [xr, 6.4], [xr - 2.9, 6.4]]), m(72.0), z0=m(112.0))
    d.part("pso_mount_jaw", None, "pso_mount")
    d.prism_xy("pso_mount_arm", xy([[xr, 9.0], [xr + 7.0, 9.0], [SCOPE_X + 14.0, SCOPE_Y - 22.0], [SCOPE_X + 6.0, SCOPE_Y - 22.0], [xr - 1.0, 16.0]]), m(50.0), z0=m(124.0), bevel=0.0015)
    d.part("pso_mount_arm", None, "pso_mount")
    d.lathe("pso_mount_lever", [[0, 0], [0.004, 0], [0.004, 0.012], [0, 0.012]], [m(xr + 7.0), m(-2.0), m(150.0)], 24, 8, axis="x")
    d.bbox("pso_mount_lever", [m(xr + 17.0), m(-9.0), m(130.0)], [m(xr + 21.0), m(5.0), m(172.0)], 0.0008)
    d.part("pso_mount_lever", None, "pso_mount")
    # The scope: eyecup, ocular, tube, a square central body with the
    # elevation turret on top and the windage turret on the left, the
    # illumination switch's housing, and the objective with its sunshade.
    zc = 150.0
    body_lo, body_hi = zc - 40.0, zc + 40.0
    d.lathe("pso_eyecup", [[0.0, 0.0], [0.0175, 0.0], [0.0195, m(14.0)], [0.0205, m(42.0)], [0.0, m(42.0)]], [ax[0], ax[1], m(-40.0)], 64, 16)
    d.lathe("pso_ocular", [[0.0, 0.0], [0.0175, 0.0], [0.0175, m(30.0)], [0.0145, m(36.0)], [0.0, m(36.0)]], [ax[0], ax[1], m(2.0)], 64, 16)
    d.lathe("pso_tube", [[0.0, 0.0], [0.0135, 0.0], [0.0135, m(body_lo - 38.0)], [0.0, m(body_lo - 38.0)]], [ax[0], ax[1], m(38.0)], 64, 16)
    d.lathe("pso_tube", [[0.0, 0.0], [0.0135, 0.0], [0.0135, m(214.0 - body_hi)], [0.0, m(214.0 - body_hi)]], [ax[0], ax[1], m(body_hi)], 64, 16)
    d.bbox("pso_body", [ax[0] - 0.0175, ax[1] - 0.019, m(body_lo)], [ax[0] + 0.0175, ax[1] + 0.019, m(body_hi)], 0.003)
    d.lathe("pso_turret_elev", [[0.0, 0.0], [0.0125, 0.0], [0.0125, m(14.0)], [0.011, m(16.0)], [0.0, m(16.0)]], [ax[0], ax[1] + 0.019, m(zc)], 48, 12, axis="y")
    d.lathe("pso_turret_wind", [[0.0, 0.0], [0.0115, 0.0], [0.0115, m(12.0)], [0.010, m(14.0)], [0.0, m(14.0)]], [ax[0] + 0.0175, ax[1], m(zc)], 48, 12, axis="x")
    d.bbox("pso_battery", [ax[0] + 0.0175, ax[1] - 0.012, m(body_lo - 32.0)], [ax[0] + 0.030, ax[1] + 0.008, m(body_lo - 6.0)], 0.0015)
    d.lathe("pso_objective", [[0.0, 0.0], [0.0135, 0.0], [0.0175, m(20.0)], [0.0175, m(55.0)], [0.0, m(55.0)]], [ax[0], ax[1], m(214.0)], 64, 16)
    d.lathe("pso_sunshade", [[0.0160, 0.0], [0.0180, 0.0], [0.0180, m(66.0)], [0.0160, m(66.0)]], [ax[0], ax[1], m(269.0)], 64, 16, closed=True)
    d.lathe("pso_lens", [[0.0, 0.0], [0.0145, 0.0], [0.0145, 0.0006], [0.0, 0.0006]], [ax[0], ax[1], m(37.4)], 48, 12)
    d.lathe("pso_lens_front", [[0.0, 0.0], [0.016, 0.0], [0.016, 0.0006], [0.0, 0.0006]], [ax[0], ax[1], m(268.6)], 48, 12)
    for p in ("pso_eyecup", "pso_ocular", "pso_tube", "pso_turret_elev", "pso_turret_wind", "pso_battery", "pso_objective", "pso_sunshade", "pso_lens", "pso_lens_front"):
        d.part(p, None, "pso_body")
    mats.update({"pso_mount": BLUED, "pso_body": PAINT, "pso_eyecup": RUB, "pso_lens": GLASS, "pso_lens_front": GLASS})
    # The aim line: the ocular lens centre, along +z.
    socket(d, "sight_line", [SCOPE_X, SCOPE_Y, -2.0], bone=None)


BUILD = {
    "stock_laminated": lambda: stock_fixed(LAM), "stock_plain": lambda: stock_fixed(PLAIN), "stock_underfolder": stock_underfolder,
    "handguard_laminated": lambda: handguard(LAM), "handguard_plain": lambda: handguard(PLAIN), "rear_sight": rear_sight,
    "mag_steel_30": lambda: magazine("steel"), "mag_bakelite_30": lambda: magazine("bakelite"), "mag_rpk_40": lambda: magazine("rpk"),
    "muzzle_brake": muzzle_brake, "muzzle_thread_protector": muzzle_thread_protector, "optic_pso1": optic_pso1,
}
BUILD[name]()
for n in list(d.parts):
    if d.parts[n] is None:
        d.part(n, mats.get(n))
n_cmds = d.write(out)
print(name, lod, n_cmds, "commands,", len(d.parts), "parts")
