"""Sample the matched portrait and paint prints in rest space across UV cuts."""

from pathlib import Path

import numpy as np
from forms import smooth
from hands import FINGERS
from PIL import Image
from scipy.ndimage import gaussian_filter, map_coordinates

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
    "skin": (172, 116, 89),
    "knit": (154, 137, 104),
    "rib": (115, 104, 76),
    "pt": (47, 48, 44),
    "lens": (30, 38, 40),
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


def sample(u, v):
    return np.stack(
        [
            map_coordinates(c, [v, u], order=1, mode="nearest")
            for c in portrait.transpose(2, 0, 1)
        ],
        axis=1,
    )


def blend(a, b, amount):
    return a + (b - a) * amount[:, None]


def swatch(patch):
    # Remove illumination from the source. Taper only the high frequencies
    # at its edges so wrapped samples don't copy a boundary into the skin.
    a = patch - gaussian_filter(patch, (5, 5, 0))
    y, x = np.indices(patch.shape[:2])
    margin = np.minimum.reduce([x, y, x.max() - x, y.max() - y])
    return a * smooth(margin / 5)[:, :, None]


pores = swatch(portrait[620:772, 885:1024])
crop = swatch(portrait[145:320, 826:1031])


def detail(texture, u, v):
    return np.stack(
        [
            map_coordinates(c, [v, u], order=1, mode="grid-wrap")
            for c in texture.transpose(2, 0, 1)
        ],
        axis=1,
    )


def complexion(p, finish):
    x, y, z = p.T
    row = 393 + 3.32 * (1684 - y)
    # Keep the photographed nostril openings on the underside of the
    # alae. Straight projection leaves a dark dot on the side of the tip.
    underside = np.exp(-(((y - 1640) / 10) ** 2) - ((abs(x) - 9) / 9) ** 2)
    front = sample(
        (385 + 3.32 * x).clip(163, 607), (row - 11 * underside).clip(49, 847)
    )
    if finish == "eye":
        return front * 0.95, 0
    # Blend projections around the neck to avoid a longitude seam and
    # keep follicles visible where either axis runs along the surface.
    v = 3.2 * (y - 1550)
    side_weight = smooth((abs(x) - 28) / 30)
    texture = blend(
        detail(pores, 3.1 * x, v - 0.51 * x),
        detail(pores, 3 * z, v - 0.2 * z),
        side_weight,
    )
    skin = (
        [174, 119, 90] + texture * 0.84 + (6 * noise(p, 16) + 5 * noise(p, 3))[:, None]
    )
    if finish == "ear":
        # Use the same skin and pore coordinates as the temple. The side
        # portrait supplies subtler colour and the shadows in the folds.
        # Align the portrait shadow with the recess behind the tragus.
        # Direct projection painted it onto the protruding flap.
        opening = np.exp(-(((z - 14) / 7) ** 2) - ((y - 1656) / 10) ** 2)
        ear = (
            sample(
                (979 + 3.22 * z + 9 * opening).clip(931, 1064),
                (478 - 3.13 * (y - 1659)).clip(380, 577),
            )
            * 0.95
        )
        delta = ear - [179, 122, 95]
        light = delta.mean(axis=1, keepdims=True)
        # The pinna already gets light and occlusion from its geometry.
        # Retain more of the dark bowl than the photographed highlights.
        folds = 0.67 * np.minimum(light, 0) + 0.32 * np.maximum(light, 0)
        tint = 0.32 * (delta - light) + [3, -1, 0]
        exposed = smooth((abs(x) - 69) / 7) * smooth((y - 1633) / 13)
        exposed = np.maximum(exposed, opening)
        pinna = skin + (folds + tint) * exposed[:, None]
    # Wrap a close clipper fade from the occiput, behind each ear and
    # around the temple. Break the hairline up with individual short hairs.
    fine = noise(p * [1.7, 0.7, 1.7], 1.1)
    hairline = (
        1598
        + 42 * smooth((z + 66) / 66)
        + 36 * smooth((z + 16) / 38)
        + 28 * smooth((z - 30) / 25)
        + 35 * smooth((z - 56) / 28)
    )
    hairline += 6 * noise(p, 14) + 3 * fine
    strength = smooth((y - hairline + 18) / 65)
    hairs = blend(
        detail(crop, 3 * x + 0.45 * v, v - z * 1.45),
        detail(crop, 3 * z - 0.36 * v, v + x * 0.41),
        side_weight,
    )
    hair = [47, 37, 31] + hairs * 0.85 + (8 * fine + 6 * noise(p, 7))[:, None]
    rear = blend(skin, hair, strength)
    # Keep sideburns, stubble and brow placement from the matched views.
    side = sample((990 + 3.35 * z).clip(870, 1467), (row - 7).clip(80, 821))
    face = blend(side, front, smooth((z - 47) / 50)) * 0.95
    # Fade to the neck along the rising jaw. A horizontal blend smears
    # the last row of the projected beard across the sides of the throat.
    jaw = 1558 + 29 * smooth((abs(x) - 10) / 57)
    mask = smooth((z - 11) / 27) * smooth((y - jaw + 12) / 32)
    mask *= 1 - smooth((y - 1747) / 28)
    mask *= 1 - smooth((y - 1720) / 32) * smooth((abs(x) - 48) / 19)
    head = blend(rear, face, mask)
    hair_amount = strength * (1 - mask)
    if finish == "ear":
        # Keep the cheek projection and the hairline across the root.
        # The skull widens from 70 mm at the lobe to 74 at the temple.
        clearance = abs(x) - (70.3 + 0.07 * (y - 1630))
        lift = np.maximum(smooth(clearance / 3.5), opening)
        return blend(head, pinna, lift), hair_amount * (1 - lift)
    return head, hair_amount


def stitching(part, x, y, z):
    if part == "tape":
        edge = abs((y - 1128 + 28) % 56 - 28) - 9
        along = x
    elif part.startswith("flap_"):
        u = (abs(x) - 114) / 53
        edge = y - 1142 - 6 * np.sign(x) - 4 - 8 * u * u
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


def shade(part, finish, p, rng, coords=None):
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
    elif finish in ("portrait", "eye", "ear"):
        rgb, hair = complexion(p, finish)
        rough = 79 if finish == "eye" else 149 + 55 * hair
        variation = grain * (2.7 + hair * 6)
        relief = grain * (0.034 + hair * 0.075)
    elif finish == "flag":
        u = np.clip((z - 10) / 74 + 0.5, 0, 1)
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
        if finish == "lens":
            rough = 45
            variation = 17 * np.clip((y - 1672) / 36, 0, 1) + grain * 0.6
            relief *= 0.02
        if finish == "rib":
            variation += 6 * np.sin(2.1 * x + z)
            relief += 0.13 * np.sin(2.1 * x + z)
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
    if coords is not None:
        rgb, rough, folds = hand_finish(p, coords, finish == "leather")
        relief += folds
    thread, height = stitching(part, x, y, z)
    return rgb + (variation + thread)[:, None], rough, metal, relief + height


def hand_finish(p, coords, gloved):
    """Short nails under a narrow rim of skin. Wrinkles follow each joint."""
    t, dorsal, across, thumb = coords.T
    x, y, z = p.T
    x = np.abs(x)
    back = smooth((dorsal + 0.22) / 0.54)
    pad = smooth((t - 0.04) / 0.07)
    mid = t - (0.4 - 0.1 * thumb) + 0.026 * across**2
    end = t - (0.70 - 0.09 * thumb) + 0.016 * across**2
    crease = np.minimum(abs(mid), abs(end))
    fold = np.exp(-((crease / 0.015) ** 2)) + 0.55 * np.exp(
        -(((crease - 0.044) / 0.009) ** 2)
    )
    fold *= pad * np.clip(1 - across**2, 0, 1)
    # Follow the staggered metacarpal heads on both surfaces. Leave
    # the sides of the web clear where the pads merge.
    heads = np.zeros_like(t)
    creases = np.zeros_like(t)
    for _, h, center, _, size, *_ in FINGERS.values():
        u = (z - center) / (9 * size)
        v = y - h
        heads += np.exp(-(((v - 3) / 9) ** 2) - u**2)
        creases += np.exp(-(((v + 12 - 3.5 * u**2) / 1.25) ** 2) - u**4)
    heads *= smooth((x - 308) / 10)
    if gloved:
        # A side gusset catches light next to the darker stitch channel.
        seam = abs(dorsal - 0.14)
        channel = np.exp(-((seam / 0.11) ** 2)) * pad
        ridge = np.exp(-(((seam - 0.18) / 0.1) ** 2)) * pad
        stitch = ridge * (np.sin(150 * t) > -0.48)
        stress = (
            8
            * back
            * pad
            * (np.exp(-((crease / 0.076) ** 2)) + smooth((t - 0.75) / 0.21))
        )
        insert = (1 - smooth((dorsal + 0.22) / 0.38)) * pad
        value = (
            stress + 7 * insert - 17 * channel + 12 * stitch - 12 * fold + 15 * heads
        )
        height = 0.25 * ridge + 0.17 * stitch - 0.37 * channel - 0.35 * fold
        return value[:, None] + [50, 44, 41], 152 + 22 * insert, height
    # A flatter, lighter nail plate, partial moon and cuticle. The thumb
    # nail starts farther from the tip and is broader than a finger nail.
    u = across / (0.71 + 0.07 * thumb)
    v = (t - 0.868 + 0.018 * thumb) / (0.091 + 0.019 * thumb)
    r = (u**4 + (v - 0.12 * u * u) ** 4) ** 0.25
    nail = (1 - smooth((r - 0.90) / 0.22)) * smooth((dorsal - 0.34) / 0.26)
    rim = np.exp(-(((r - 1.12) / 0.14) ** 2)) * back
    edge = smooth((v - 0.73 + 0.18 * u * u) / 0.17)
    moon = np.exp(-(((v + 0.92) / 0.29) ** 2) - (u / 0.54) ** 2)
    colour = [187, 128, 110] + (34 * edge + 15 * moon + 8 * np.cos(2 * u))[:, None]
    warm = pad * (np.exp(-((crease / 0.084) ** 2)) + smooth((t - 0.73) / 0.21))
    knuckle = pad * back * np.exp(-((crease / 0.092) ** 2))
    # The palm is lighter than the back. Let the same colour flow onto
    # the thumb pad, and fade the wrist into the exposed forearm.
    palm = (1 - smooth((x - 296) / 14)) * (1 - pad) * (
        1 - smooth((y - 880) / 32)
    ) + pad * (1 - back)
    skin = [172, 116, 89] + warm[:, None] * [8, -2, 1] + palm[:, None] * [14, 13, 13]
    arc = z - (102 - 0.37 * (y - 848) + 0.013 * (y - 879) ** 2)
    line = np.exp(-((arc / 1.35) ** 2) - ((y - 870) / 26) ** 4) * palm * (1 - pad)
    # Short creases at the bases, and a longer fold across the palm.
    cross = y - 848 - 0.005 * (z - 98) ** 2
    line += palm * (creases + np.exp(-((cross / 1.5) ** 2) - ((z - 78) / 32) ** 4))
    skin += heads[:, None] * [9, -10, -10]
    # Tendons fan towards the knuckles. Leave their highlights broken
    # by skin grain and keep the palm clear of the dorsal ridges.
    dorsum = (1 - pad) * smooth((x - 307) / 8) * np.exp(-(((y - 852) / 36) ** 4))
    fan = (z - 84) / np.clip((912 - y) / 82, 0.42, 1)
    tendon = (
        sum(np.exp(-(((fan - (v[2] - 84)) / 4) ** 2)) for v in FINGERS.values())
        * dorsum
    )
    vessel = (
        np.exp(-(((fan - 5 * np.sin(y * 0.087) - 0.32 * (y - 862)) / 2.4) ** 2))
        * dorsum
    )
    skin += tendon[:, None] * [13, 11, 9] - vessel[:, None] * [13, 5, 2]
    skin += (7 * knuckle - 19 * fold - 17 * rim - 18 * line)[:, None]
    return (
        blend(skin, colour, nail),
        174 - 53 * nail,
        0.26 * nail
        - 0.18 * rim
        - 0.26 * fold
        - 0.18 * line
        + 0.31 * tendon
        + 0.20 * vessel,
    )
