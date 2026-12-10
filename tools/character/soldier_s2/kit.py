"""Soldier v2 S2: write the mesh_do step list for one clothing or kit cage.

Each cage starts from the body faces it covers (offset shell) or from a
primitive (hard kit). The step list duplicates the faces, separates them into
a root part (never a child of `body`: a part name includes its children, and
layer_check refuses nested pairs), subdivides, and shrinkwraps the shell onto
the body at the SPEC clearance.

Run from genos-debug/s2:
    python3 -I ../../tools/character/soldier_s2/kit.py PART dressed.json steps/NN_PART.json
"""
import argparse
import json

# Offsets over the body skin in metres (SPEC "Layer order and clearances").
HAIR = 0.003
TROUSERS = 0.010
BOOTS = 0.016
COAT = 0.020
GLOVES = 0.0035
BELT_T = 0.004
ARMOUR_OUT = 0.042
ARMOUR_T = 0.012
HELMET_OUT = 0.028
HELMET_T = 0.008
BELT_OUT = 0.028
KNEE_OUT = 0.026
KNEE_T = 0.010
LENS = 0.012
ARMS = 0.0068


class Body:
    def __init__(self, path):
        m = json.load(open(path))["mesh"]
        self.v = {v[0]: v[1:] for v in m["vertices"]}
        self.f = {f[0]: f[1] for f in m["faces"]}
        self.parts = {p["name"]: set(p["vertices"]) for p in m["parts"]}
        self.parent = {p["name"]: p.get("parent") for p in m["parts"]}
        self.c = {i: [sum(self.v[v][k] for v in cs) / len(cs) for k in range(3)] for i, cs in self.f.items()}

    def tree(self, name):
        out = set(self.parts[name])
        for n, p in self.parent.items():
            if p == name:
                out |= self.tree(n)
        return out

    def faces_in(self, name):
        vs = self.tree(name)
        return {i for i, cs in self.f.items() if all(v in vs for v in cs)}


def shell(name, faces, offset, subdivide=1, relax=0, material=None, color=None, smooth=0):
    c = [
        {"command": "select", "mode": "face", "by": "ids", "faces": sorted(faces)},
        {"command": "select_duplicate"},
        {"command": "select_separate", "name": name},
        {"command": "select", "mode": "face", "by": "part", "name": name},
    ]
    for _ in range(subdivide):
        c.append({"command": "select_subdivide"})
    if relax:
        c.append({"command": "select_smooth", "mode": "relax", "repeat": relax})
    c.append({"command": "select_shrinkwrap", "target": "body", "offset": offset})
    if smooth:
        # cloth bridges over the muscle forms; layer_gaps.py --fix restores the clearance
        c.append({"command": "select_smooth", "mode": "taubin", "scale": smooth, "fade": 0.01})
    if material:
        c.append({"command": "set_part_material", "name": name, "material": material})
    if color:
        c.append({"command": "set_part_color", "name": name, "color": color})
    return c


def skin_faces(b):
    """Body faces that are skin: not eyes, not the clothing already added."""
    return b.faces_in("body") - b.faces_in("eyeball_l") - b.faces_in("eyeball_r")


def trousers(b):
    hands = b.faces_in("hand_l") | b.faces_in("hand_r")
    arms = b.faces_in("arm_l") | b.faces_in("arm_r")
    faces = {f for f in skin_faces(b) - hands - arms if 0.12 < b.c[f][1] < 1.08 and abs(b.c[f][0]) < 0.25}
    return shell("trousers", faces, TROUSERS, subdivide=1, relax=1, smooth=0.06, material="ocp_fabric", color=[0.42, 0.40, 0.30])


def limbs(b):
    return b.faces_in("hand_l") | b.faces_in("hand_r"), b.faces_in("arm_l") | b.faces_in("arm_r")


def touching(b, names):
    vs = set()
    for n in names:
        vs |= b.tree(n)
    return {i for i, cs in b.f.items() if any(v in vs for v in cs)}


def boots(b):
    faces = {f for f in skin_faces(b) if b.c[f][1] < 0.21 and abs(b.c[f][0]) < 0.25}
    c = shell("boots", faces, BOOTS, subdivide=1, relax=1, smooth=0.04, material="suede_coyote", color=[0.45, 0.36, 0.25])
    # a flat sole 25 mm under the foot
    c += [
        {"command": "select", "mode": "vertex", "by": "box", "min": [-0.3, -0.1, -0.2], "max": [0.3, 0.008, 0.4]},
        {"command": "select", "by": "part", "name": "boots", "op": "intersect"},
        {"command": "select_scale", "factor": [1, 0, 1], "pivot": [0, -0.025, 0]},
    ]
    return c


def coat(b):
    hand_touch = touching(b, ["hand_l", "hand_r"])
    head = b.faces_in("head")
    # the hem is tucked under the belt (faces from the 0.971 m row up; the belt
    # covers 0.97 to 1.06 m and coat_tuck.py lifts the hem to 0.986 m): a hem
    # at 0.89 m flared out under the carrier
    faces = {f for f in skin_faces(b) - hand_touch - head if 0.975 < b.c[f][1] < 1.515}
    return shell("coat", faces, COAT, subdivide=1, relax=1, smooth=0.06, material="ocp_fabric", color=[0.45, 0.43, 0.33])


def gloves(b):
    faces = touching(b, ["hand_l", "hand_r"])
    ring = {v for f in faces for v in b.f[f]}
    faces |= {i for i, cs in b.f.items() if any(v in ring for v in cs)}
    faces &= skin_faces(b)
    return [
        {"command": "select", "mode": "face", "by": "ids", "faces": sorted(faces)},
        {"command": "select_duplicate"},
        {"command": "select_separate", "name": "gloves"},
        {"command": "select", "mode": "face", "by": "part", "name": "gloves"},
        # glove_fit.py places the shell (a plain offset folds in the finger webs)
        {"command": "set_part_material", "name": "gloves", "material": "glove_fabric"},
        {"command": "set_part_color", "name": "gloves", "color": [0.40, 0.35, 0.27]},
    ]


def rim(name, repeat, scale):
    """Straighten an open border that follows the cage faces, then smooth the sheet."""
    return [
        {"command": "select", "mode": "edge", "by": "boundary"},
        {"command": "select", "by": "part", "name": name, "op": "intersect"},
        {"command": "select_smooth_curve", "boundary": True, "repeat": repeat, "factor": 0.5},
        {"command": "select", "mode": "face", "by": "part", "name": name},
        {"command": "select_smooth", "mode": "taubin", "scale": scale, "fade": 0.01},
    ]


def solid(name, thickness):
    return [{"command": "select", "mode": "face", "by": "part", "name": name}, {"command": "select_solidify", "thickness": thickness}]


def hair(b):
    scalp = b.faces_in("scalp")
    ring = {v for f in scalp for v in b.f[f]}
    faces = scalp | {i for i in b.faces_in("head") if any(v in ring for v in b.f[i]) and b.c[i][1] > 1.66}
    return shell("hair", faces, HAIR, subdivide=1, relax=1, material="hair_short", color=[0.12, 0.09, 0.07])


def helmet_cut(c):
    """The IHPS edge: brow at the front, above the ears, nape at the back."""
    x, y, z = c
    edge = 1.64 + (min(max(z, -0.03), 0.17) + 0.03) / 0.20 * 0.075
    if abs(x) > 0.07 and z < 0.06:
        edge = max(edge, 1.70)
    return y > edge


def helmet(b):
    faces = {f for f in b.faces_in("head") if helmet_cut(b.c[f])}
    c = shell("helmet", faces, HELMET_OUT, subdivide=1, relax=1, smooth=0.10, material="ocp_fabric", color=[0.42, 0.40, 0.31])
    return c + rim("helmet", 40, 0.10) + solid("helmet", HELMET_T)


def eyewear(b):
    head = b.faces_in("head")
    lens = {f for f in head if 1.645 < b.c[f][1] < 1.695 and abs(b.c[f][0]) < 0.07 and b.c[f][2] > 0.11}
    arms = {f for f in head if 1.666 < b.c[f][1] < 1.686 and abs(b.c[f][0]) > 0.062 and -0.005 < b.c[f][2] < 0.11}
    c = shell("eyewear", lens, LENS, subdivide=1, relax=1, smooth=0.05, material="lens_clear", color=[0.75, 0.80, 0.85])
    c += rim("eyewear", 30, 0.06) + solid("eyewear", 0.002)
    c += [
        {"command": "select", "mode": "face", "by": "ids", "faces": sorted(arms)},
        {"command": "select_duplicate"},
        {"command": "select_separate", "name": "eyewear_arms", "parent": "eyewear"},
        {"command": "select", "mode": "face", "by": "part", "name": "eyewear_arms"},
        {"command": "select_subdivide"},
        {"command": "select_shrinkwrap", "target": "body", "offset": ARMS},
        {"command": "select_solidify", "thickness": 0.002},
        {"command": "set_part_material", "name": "eyewear_arms", "material": "polymer_black"},
    ]
    return c


def torso_faces(b):
    hands, arms = limbs(b)
    return skin_faces(b) - hands - arms - b.faces_in("head")


def armour(b):
    faces = set()
    for f in torso_faces(b):
        x, y, z = b.c[f]
        ax = abs(x)
        if 1.05 < y < (1.32 if ax < 0.15 else 1.24) and ax < 0.21:
            faces.add(f)  # lower under the armpit: the arm hangs there
        elif 1.32 <= y < 1.40 and ax < 0.13:
            faces.add(f)
        elif 1.40 <= y < 1.47 and 0.05 < ax < 0.13:
            faces.add(f)
    c = shell("armour", faces, ARMOUR_OUT, subdivide=1, relax=1, smooth=0.10, material="ocp_cordura", color=[0.40, 0.38, 0.29])
    return c + rim("armour", 90, 0.12) + solid("armour", ARMOUR_T)


def belt(b):
    faces = {f for f in torso_faces(b) if 0.985 < b.c[f][1] < 1.045 and abs(b.c[f][0]) < 0.22}
    c = shell("belt", faces, BELT_OUT, subdivide=1, relax=1, smooth=0.06, material="nylon_webbing", color=[0.50, 0.42, 0.30])
    return c + rim("belt", 30, 0.06) + solid("belt", BELT_T)


def knee_pads(b):
    faces = set()
    for side in ("leg_l", "leg_r"):
        leg = b.faces_in(side)
        knee = [b.c[f] for f in leg if 0.44 < b.c[f][1] < 0.50]
        zc = sum(p[2] for p in knee) / len(knee)
        xc = sum(p[0] for p in knee) / len(knee)
        faces |= {f for f in leg if 0.41 < b.c[f][1] < 0.55 and b.c[f][2] > zc + 0.015 and abs(b.c[f][0] - xc) < 0.06}
    c = shell("knee_pads", faces, KNEE_OUT, subdivide=1, relax=1, smooth=0.05, material="polymer_black", color=[0.25, 0.22, 0.18])
    return c + rim("knee_pads", 20, 0.05) + solid("knee_pads", KNEE_T)


def child_shell(name, parent, faces, offset, thickness, material, smooth=0.08, edge=20):
    c = [
        {"command": "select", "mode": "face", "by": "ids", "faces": sorted(faces)},
        {"command": "select_duplicate"},
        {"command": "select_separate", "name": name, "parent": parent},
        {"command": "select", "mode": "face", "by": "part", "name": name},
        {"command": "select_subdivide"},
        {"command": "select_smooth", "mode": "relax", "repeat": 1},
        {"command": "select_shrinkwrap", "target": "body", "offset": offset},
        {"command": "select_smooth", "mode": "taubin", "scale": smooth, "fade": 0.01},
        {"command": "set_part_material", "name": name, "material": material},
    ]
    return c + rim(name, edge, smooth) + solid(name, thickness)


def armour_parts(b):
    """MSV plate pockets front and back, over the carrier."""
    t = torso_faces(b)
    front = {f for f in t if 1.12 < b.c[f][1] < 1.37 and abs(b.c[f][0]) < 0.12 and b.c[f][2] > 0.04}
    back = {f for f in t if 1.12 < b.c[f][1] < 1.40 and abs(b.c[f][0]) < 0.12 and b.c[f][2] < -0.02}
    c = child_shell("plate_front", "armour", front, ARMOUR_OUT + 0.012, 0.010, "ocp_cordura")
    c += child_shell("plate_back", "armour", back, ARMOUR_OUT + 0.012, 0.010, "ocp_cordura")
    return c  # shoulder pads and side panels: patches.py


def budget_fill(b):
    """Trouser cargo pockets (SPEC part notes). Sleeve pockets, shoulder pads,
    side panels and boot soles are surface patches (patches.py)."""
    c = []
    for side, sgn in (("l", 1), ("r", -1)):
        leg = b.faces_in("leg_" + side)
        xs = [b.c[f][0] for f in leg if 0.62 < b.c[f][1] < 0.70]
        xc = sum(xs) / len(xs)
        cargo = {f for f in leg if 0.56 < b.c[f][1] < 0.74 and sgn * (b.c[f][0] - xc) > 0.035}
        c += child_shell("cargo_pocket_" + side, "trousers", cargo, TROUSERS + 0.014, 0.004, "ocp_fabric", smooth=0.05, edge=10)
    return c


def knee_pads_redo(b):
    return [
        {"command": "select", "mode": "face", "by": "part", "name": "knee_pads"},
        {"command": "select_delete"},
        {"command": "remove_part", "name": "knee_pads"},
    ] + knee_pads(b)


def finish(name, scale):
    """Even the open borders (hem, cuffs, collar) and smooth the cloth again."""
    return [
        {"command": "select", "mode": "edge", "by": "boundary"},
        {"command": "select", "by": "part", "name": name, "op": "intersect"},
        {"command": "select_smooth_curve", "boundary": True, "repeat": 6, "factor": 0.5},
        {"command": "select", "mode": "face", "by": "part", "name": name},
        {"command": "select_smooth", "mode": "taubin", "scale": scale, "fade": 0.01},
    ]


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("part", help="cage to write: " + ", ".join(sorted(BUILDERS)))
    ap.add_argument("document", help="the dressed document (JSON) as it stands")
    ap.add_argument("out", help="step list to write (JSON)")
    ap.add_argument("--finish", type=float, metavar="SCALE", help="write the finishing pass for PART instead: border curve smoothing and a taubin pass of this wavelength")
    a = ap.parse_args()
    if a.finish:
        cmds = finish(a.part, a.finish)
    else:
        cmds = BUILDERS[a.part](Body(a.document))
    json.dump(cmds, open(a.out, "w"))
    print(f"{a.part}: {len(cmds)} commands")


BUILDERS = {"trousers": trousers, "boots": boots, "coat": coat, "gloves": gloves, "hair": hair, "helmet": helmet, "eyewear": eyewear, "armour": armour, "belt": belt, "knee_pads": knee_pads, "armour_parts": armour_parts, "budget_fill": budget_fill, "hair_rim": lambda b: rim("hair", 30, 0.05), "coat_rim": lambda b: rim("coat", 60, 0.03), "knee_pads_redo": knee_pads_redo}

if __name__ == "__main__":
    main()
