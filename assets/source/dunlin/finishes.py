"""Sample the matched portrait and paint prints in rest space across UV cuts."""

from pathlib import Path

import numpy as np
from PIL import Image
from scipy.ndimage import map_coordinates

portrait = np.array(
    Image.open(Path(__file__).with_name("portrait.png")).convert("RGB"), float
)
random_field = np.random.default_rng(89).standard_normal((61, 61, 61))

palette = {
    "tread": (90, 71, 51),
    "welt": (140, 108, 76),
    "suede": (178, 144, 105),
    "lace": (190, 162, 127),
    "web": (94, 87, 63),
    "olive": (104, 96, 69),
    "buckle": (61, 55, 43),
    "sand": (177, 152, 120),
    "rubber": (43, 41, 38),
    "rim": (60, 54, 46),
    "glass": (52, 49, 45),
    "leather": (50, 44, 41),
    "tape": (210, 191, 143),
    "skin": (159, 105, 80),
    "ear": (174, 111, 85),
}


def noise(p, scale):
    return map_coordinates(random_field, (p / scale).T, order=1, mode="grid-wrap")


def print_colour(p, desert):
    p = p * [1, 1.54, 1]
    broad = noise(p, 73) + 0.29 * noise(p, 27) + 0.07 * noise(p, 9)
    streaks = noise(p + 108, 44) + 0.36 * noise(p, 19) + 0.08 * noise(p, 6)
    if desert:
        colour = np.where((broad > 0.29)[:, None], [174, 146, 113], [205, 181, 148])
        return np.where(
            ((streaks > 0.58) & (broad > 0.08) & (broad < 0.64))[:, None],
            [113, 76, 58],
            colour,
        )
    colour = np.where((broad > 0)[:, None], [83, 83, 57], [107, 88, 66])
    colour[streaks > 0.65] = [136, 121, 83]
    colour[(streaks < -0.74) | (broad < -1.0)] = [43, 41, 34]
    return colour


def complexion(p):
    x, y, z = p.T
    front_x = 385 + 3.32 * x
    row = 393 + 3.32 * (1684 - y)
    side_x = 990 + 3.35 * z

    def sample(u, v):
        return np.stack(
            [
                map_coordinates(channel, [v, u], order=1, mode="nearest")
                for channel in portrait.transpose(2, 0, 1)
            ],
            axis=1,
        )

    front = sample(front_x.clip(160, 608), row)
    side = sample(side_x.clip(813, 1467), row - 7)
    blend = np.clip((z - 47) / 50, 0, 1)
    blend = (blend**2 * (3 - 2 * blend))[:, None]
    result = (front * blend + side * (1 - blend)) * 0.95
    hairline = np.clip((1620 - y + 0.59 * (z + 44)) / 19, 0, 1)[:, None]
    back = [43, 34, 30] * (1 - hairline) + [148, 102, 78] * hairline
    fade = np.clip((29 - z) / 58, 0, 1)[:, None]
    result = result * (1 - fade) + back * fade
    return result


def stitching(part, x, y, z):
    if part == "tape":
        edge = abs((y - 1128 + 28) % 56 - 28) - 9
        along = x
    elif part == "flap":
        u = (abs(x) - 109) / 53
        edge = y - 1138 - 9 * np.sign(x) - 4 - 8 * u * u
        along = x
    elif part == "pack_lid":
        edge = y - 1359 - 12 * (x / 69.5) ** 2
        along = x
    elif part == "pack":
        edge = abs(x - 3 * np.sin((y - 1274) / 28.75)) - 71
        along = y
    elif part == "coat":
        edge = y - 916
        along = x
    elif part.startswith("cargo_flap"):
        edge = y - 772 - 5 * np.sin(z / 40)
        along = z
    elif part.startswith("cuff_"):
        edge = abs(y - 931) - 16
        along = x + z
    elif part == "goggle_band":
        edge = abs(y - 1722 - 0.225 * (z - 15)) - 9
        along = x + z
    elif part.startswith("glove_"):
        edge = abs(y - 880) - 9
        along = x + z
    else:
        return 0, 0
    seam = np.exp(-((edge / 2.5) ** 2))
    stitch = np.exp(-(((edge - 2) / 0.95) ** 2)) * (np.sin(along * 1.22) > -0.52)
    return 43 * stitch - 31 * seam, 0.48 * stitch - 0.39 * seam


def shade(part, finish, p, rng):
    x, y, z = p.T
    grain = rng.normal(size=len(x))
    dust = noise(p, 29)
    micro = noise(p, 5)
    rough, metal = 211, 0
    variation = grain * 6 + micro * 6 + dust * 9
    relief = grain * 0.15 + micro * 0.15
    if finish in ("desert", "woodland"):
        rgb = print_colour(p, finish == "desert")
        variation += 3 * np.sin(2.45 * (y + x + z))
    elif finish in ("portrait", "eye"):
        rgb = complexion(p)
        rgb *= (1 - 0.15 * np.clip((y - 1680) / 36, 0, 1))[:, None]
        rough = 135
        variation = grain * 2
        relief = grain * 0.035
        if finish == "eye":
            rough = 68
    elif finish == "flag":
        u = np.clip((0.375 * (x + 282) + 0.927 * (z - 15)) / 74 + 0.5, 0, 1)
        v = np.clip((y - 1388) / 48 + 0.5, 0, 1)
        rgb = np.where(
            ((v * 13).astype(int) % 2 == 0)[:, None], [113, 74, 56], [208, 181, 141]
        )
        field = (u > 0.56) & (v > 0.46)
        rgb[field] = [65, 65, 63]
        rgb[field & (np.cos(2 * np.pi * u * 15) * np.cos(2 * np.pi * v * 9) > 0.53)] = [
            209,
            192,
            159,
        ]
        rgb[(u < 0.035) | (u > 0.965) | (v < 0.05) | (v > 0.95)] = [129, 105, 74]
    else:
        rgb = np.tile(palette[finish], (len(x), 1))
        if finish in ("olive", "web", "sand"):
            variation += 7 * np.sin(2 * (x + y + z)) + 3 * np.sin(0.9 * (x - y + z))
            relief += 0.09 * np.cos(2.5 * (x - y + z))
        if finish == "glass":
            rough = 68
            variation = grain * 2.4 + dust * 6 + 18 * np.clip((y - 1758) / 28, 0, 1)
            relief *= 0.04
        if finish in ("buckle", "rubber", "rim", "leather"):
            rough = 140
            relief *= 0.36
            variation *= 0.55
        if finish == "buckle":
            metal = 255
        if finish == "skin":
            variation *= 0.55
            relief *= 0.2
    thread, height = stitching(part, x, y, z)
    return rgb + (variation + thread)[:, None], rough, metal, relief + height
