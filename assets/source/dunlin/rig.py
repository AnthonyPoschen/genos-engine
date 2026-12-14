"""Dunlin's bind pose. Author in millimetres, publish metres to Genos."""

import numpy as np
from forms import smooth
from hands import FINGERS, STATIONS, THUMB
from wardrobe import groups

SIDES = {"l": 1, "r": -1}


def skeleton(loops):
    bones = []
    joints = {}

    def chain(parent, names, pivots):
        for name, start, end in zip(names, pivots[:-1], pivots[1:], strict=True):
            joints[name] = np.array(start, dtype=float)
            bones.append(
                {
                    "name": name,
                    "parent": parent,
                    "position": (joints[name] / 1000).tolist(),
                    "tail": (np.array(end) / 1000).tolist(),
                    "dqs_blend": 0,
                }
            )
            parent = name

    chain(
        None,
        ["root", "pelvis", "spine_1", "spine_2", "chest", "neck_1", "neck_2", "head"],
        [
            (0, 0, 0),
            (0, 950, -17),
            (0, 1030, -14),
            (0, 1130, -18),
            (0, 1290, -22),
            (0, 1480, -9),
            (0, 1532, -3),
            (0, 1594, 8),
            (0, 1758, 20),
        ],
    )
    for side, s in SIDES.items():

        def pair(names, side=side):
            return [n + "_" + side for n in names.split()]

        chain(
            "pelvis",
            pair("thigh shin foot toes"),
            [
                (s * 104, 904, -17),
                (s * 132, 532, -6),
                (s * 161, 91, -59),
                (s * 181, 28, 64),
                (s * 190, 23, 128),
            ],
        )
        elbow, wrist = np.array([s * 280, 1153, 10]), np.array([s * 309, 913, 82])
        chain(
            "chest",
            pair("clavicle upper_arm forearm hand"),
            [(s * 36, 1439, 38), (s * 210, 1396, -6), elbow, wrist, (s * 310, 835, 86)],
        )
        chain("forearm_" + side, pair("forearm_twist"), [(elbow + wrist) / 2, wrist])
        for digit, rings in loops["glove_" + side].items():
            # Midway between skin and leather. The thumb turns across
            # the web and has a much shorter first segment.
            other = loops["hand_" + side][digit]
            stations = [0, 3, 7, -1] if digit == "thumb" else [0, 5, 11, -1]
            centers = [(rings[k].mean(0) + other[k].mean(0)) / 2 for k in stations]
            if digit in FINGERS:
                # The web reaches past the pivot, particularly on the palm.
                x, y, z = FINGERS[digit][:3]
                centers[0] = np.array([s * x, y, z])
            chain("hand_" + side, [f"{digit}_{i}_{side}" for i in (1, 2, 3)], centers)
    return bones, joints


def digit_weights(loops, weights):
    for part, digits in loops.items():
        side = part[-1]
        roots = {}
        for digit, rows in digits.items():
            # One continuous coordinate along each digit.
            if digit == "thumb":
                t, base, middle, tip = THUMB, smooth(THUMB / 0.48), 0.30, 0.61
            else:
                t, middle, tip = STATIONS, 0.40, 0.70
                # The first three rings gradually leave the palm.
                base = np.ones_like(t)
                base[:3] = [0.55, 0.75, 0.92]
            values = np.r_[
                base
                + smooth((t - middle + 0.095) / 0.19)
                + smooth((t - tip + 0.085) / 0.17),
                3,
            ]
            chain = ["hand_" + side] + [f"{digit}_{i}_{side}" for i in (1, 2, 3)]
            for row, t in zip(rows, values, strict=True):
                a = int(t)
                blend = [[chain[a], round(float(1 - (t - a)), 8)]]
                if t > a:
                    blend.append([chain[a + 1], round(float(t - a), 8)])
                for i in row:
                    weights[i] = blend
            if digit in FINGERS:
                for i in rows[0]:
                    roots.setdefault(i, []).append(chain[1])
        # Each shared vertex follows both neighbours as they move apart.
        for i, neighbours in roots.items():
            if len(neighbours) > 1:
                palm, (_, w) = weights[i]
                weights[i] = [palm] + [
                    [bone, w / len(neighbours)] for bone in neighbours
                ]


def field(part, xyz):
    """Return weight fields on each piece, including the hidden alternatives."""
    x, y, z = xyz.T
    w = np.abs(x)
    if part in {"face", "ear_l", "ear_r", "eye_l", "eye_r", "shades"}:
        # All of the jaw and both sides of the ear weld move with the skull.
        neck = smooth((y - 1429) / 88)
        upper = smooth((y - 1462) / 93)
        skull = smooth((y - 1468) / 105)
        return {
            "chest": 1 - neck,
            "neck_1": neck - upper,
            "neck_2": upper - skull,
            "head": skull,
        }
    if part in ("belt keepers buckle " + groups["utility"]).split():
        return {"pelvis": 1}
    if (
        part
        in (
            groups["covered_helmet"]
            + " "
            + groups["dust_goggles"]
            + " "
            + groups["patrol_cap"]
        ).split()
    ):
        return {"head": 1}
    if (
        part
        in " ".join(
            groups[key]
            for key in ("woodland_vest", "left_pouch", "right_pouch", "water_pack")
        ).split()
    ):
        return {"chest": 1}

    def bilateral(fields):
        return {
            name + "_" + side: amount * ((x >= 0) if s == 1 else (x < 0))
            for side, s in SIDES.items()
            for name, amount in fields.items()
        }

    if part in [
        "shorts",
        "trousers",
        "cargo_l",
        "cargo_r",
        "cargo_flap",
        "gusset",
        "leg_l",
        "leg_r",
        "boot_l",
        "boot_r",
        "sock_l",
        "sock_r",
    ]:
        thigh = smooth((945 - y) / 236) * (
            1 - smooth((y - 613) / 180) * (1 - smooth(w / 150))
        )
        shin = smooth((622 - y) / 176)
        foot = smooth((166 - y) / 103)
        toes = smooth((z - 34) / 60) * smooth((104 - y) / 50)
        return {
            "pelvis": 1 - thigh,
            **bilateral(
                {
                    "thigh": thigh - shin,
                    "shin": shin - foot,
                    "foot": foot - toes,
                    "toes": toes,
                }
            ),
        }
    if part in [
        "coat",
        "tee",
        "tee_collar",
        "placket",
        "breast_pockets",
        "shirt_collar",
    ]:
        # Sleeves and torso are one surface. Open the underarm blend
        # towards the acromion, without grabbing the sides of the waist.
        rise = smooth((y - 1304) / 120)
        arm = (
            smooth((w - 150 + 25 * rise) / (69 + 75 * rise))
            * smooth((1504 - y) / 112)
            * smooth((y - 1234) / 30)
        )
        clav = smooth((w - 76) / 111) * smooth((y - 1300) / 120) * (1 - arm)
        spine = smooth((y - 995) / 45)
        upper = smooth((y - 1040) / 32)
        chest = smooth((y - 1072) / 32)
        return {
            "pelvis": 1 - spine,
            "spine_1": spine - upper,
            "spine_2": upper - chest,
            "chest": chest - arm - clav,
            **bilateral({"clavicle": clav, "upper_arm": arm}),
        }
    if (
        part
        in (
            "hand_l hand_r glove_l glove_r short_sleeves " + groups["long_sleeves"]
        ).split()
    ):
        # The inside of the elbow closes over a longer region than
        # the point of the elbow at the back.
        width = 75 if part.startswith("sleeve_") else 51
        span = 84 + width * smooth((z + 18) / 64)
        elbow = smooth(0.5 + (1153 - y) / (2 * span))
        twist = np.minimum(elbow, smooth((1019 - y) / 71))
        hand = smooth((948 - y) / 70)
        return bilateral(
            {
                "upper_arm": 1 - elbow,
                "forearm": elbow - twist,
                "forearm_twist": twist - hand,
                "hand": hand,
            }
        )
    raise ValueError(f"No bind for {part}")


def bind(mesh, parts, hands):
    points = np.array([[0, 0, 0]] + [v[1:] for v in mesh["vertices"]]) * 1000
    loops = {
        part: {
            digit: [np.asarray(parts[part]["vertices"])[row] for row in rows]
            for digit, rows in digits.items()
        }
        for part, (digits, _) in hands.items()
    }
    mesh["bones"], joints = skeleton(
        {
            part: {
                digit: [points[row] for row in rows] for digit, rows in digits.items()
            }
            for part, digits in loops.items()
        }
    )
    weights = {}
    for part, p in parts.items():
        ids = p["vertices"]
        values = field(part, points[ids])
        fields = np.stack(
            [np.broadcast_to(a, (len(ids),)) for a in values.values()], axis=1
        )
        if fields.min() < -1e-7 or not np.allclose(fields.sum(1), 1):
            raise ValueError(f"Invalid blend for {part}: {fields.min()}")
        for i, row in zip(ids, fields, strict=True):
            weights[i] = [
                [name, round(float(w), 8)] for name, w in zip(values, row) if w > 1e-8
            ]
    digit_weights(loops, weights)
    for part, (_, edges) in hands.items():
        ids = np.array(parts[part]["vertices"])
        for i, (a, b) in zip(ids[-len(edges) :], ids[edges], strict=True):
            mix = {}
            for bone, w in weights[a] + weights[b]:
                mix[bone] = mix.get(bone, 0) + w / 2
            weights[i] = [[bone, w] for bone, w in mix.items()]
    mesh["weights"] = [[i, weights[i]] for i in range(1, len(points))]
    if any(len(row) > 4 for row in weights.values()):
        raise ValueError("Too many influences")
    return joints
