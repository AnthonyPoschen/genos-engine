#!/usr/bin/env python3
"""Measure the 1080p STEADY captures or the Sponza arch at 2526 x 1376.

Report display luma in 8-bit codes. A real shadow can reverse, too. Check
the pictures and the control patch before interpreting these measurements.
"""
import argparse
import json
from pathlib import Path

import numpy as np
from PIL import Image

SIZE = (1920, 1080)
PATCH = (1472, 520, 1478, 526)
STONE = (1472, 565, 1478, 571)
RIGHT = (1448, 520, 1478, 1048)
LEFT = (196, 520, 238, 1048)
CORNER = (645, 145, 715, 225)


def frame(path):
    with Image.open(path) as image:
        if image.size != SIZE:
            raise ValueError(f"{path} is {image.size}, expected {SIZE}")
        return image.convert("L")


def blocks(image, region):
    pixels = np.asarray(image.crop(region))
    h, w = pixels.shape
    return pixels.reshape(h // 6, 6, w // 6, 6).mean(axis=(1, 3))


def reversals(samples):
    """Count a turn only if both changes reach the specified magnitude."""
    delta = np.diff(samples, axis=0)
    a, b = delta[:-1], delta[1:]
    turns = np.where(a * b < 0, np.minimum(abs(a), abs(b)), 0)
    return {"at_least_8": int((turns >= 8).sum()),
            "at_least_24": int((turns >= 24).sum()),
            "peak": round(float(turns.max()), 2)}


def sponza(folder, first_step):
    right, left, ledge, stone = [], [], [], []
    for step in range(12, 73):
        image = frame(folder / f"frame-{step - first_step:04}.png")
        right.append(blocks(image, RIGHT))
        left.append(blocks(image, LEFT))
        if 14 <= step <= 18:
            ledge.append(round(float(blocks(image, PATCH).mean()), 2))
            stone.append(round(float(blocks(image, STONE).mean()), 2))
    return {"ledge": ledge, "stone": stone,
            "right": reversals(right), "left": reversals(left)}


def room(path):
    crop = np.asarray(frame(path).crop(CORNER))
    return {"mean": round(float(crop.mean()), 2), "peak": int(crop.max()),
            "above_200": int((crop > 200).sum())}


def arch(image):
    """Count one-row breaks in the lamp-only view of the pale stone."""
    if image.size != (2526, 1376):
        raise ValueError(f"arch needs 2526 x 1376, got {image.size}")
    red = np.asarray(image.convert("RGB").getchannel("R"))

    def dips(x0, y0, x1, y1):
        strip = red[y0 - 1:y1 + 1, x0:x1]
        dark = strip[1:-1] < 40
        bright_neighbors = (strip[:-2] > 155) & (strip[2:] > 155)
        return int((dark & bright_neighbors).sum())

    return {"trim": dips(820, 640, 1110, 689), "arch": dips(674, 541, 1510, 709)}


def self_test():
    # The original 5-step flash and a nearby patch under the same lamp.
    pair = np.array([[101, 142], [48, 141], [94, 140], [47, 137], [96, 135]])
    assert reversals(pair) == {"at_least_8": 3, "at_least_24": 3, "peak": 47.0}
    assert reversals([49, 48, 48, 47, 47])["peak"] == 0
    # A single 24-code reversal in one complete 6 x 6 block.
    image = Image.new("L", SIZE)
    off = blocks(image, RIGHT)
    image.paste(24, PATCH)
    on = blocks(image, RIGHT)
    assert reversals([off, on, off])["at_least_24"] == 1
    stone = Image.new("RGB", (2526, 1376), "white")
    stone.paste("black", (1002, 663, 1005, 664))
    stone.paste("black", (900, 670, 950, 672))  # a continuous groove
    stone.paste("black", (1200, 650, 1201, 651))
    assert arch(stone) == {"trim": 3, "arch": 4}
    print("edge_metrics self-test passed")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--self-test", action="store_true", help="check the metric on synthetic data")
    command = parser.add_subparsers(dest="scene")
    corner = command.add_parser("room", help="measure light inside the wall")
    corner.add_argument("image", type=Path, help="third settled Room PNG")
    trim = command.add_parser("arch", help="count one-row shadow breaks on the arch")
    trim.add_argument("image", type=Path, help="2526 x 1376 lamp-only direct PNG")
    lamp = command.add_parser("sponza", help="measure reversals on both pillars")
    lamp.add_argument("folder", type=Path, help="flicker directory with frame-NNNN.png files")
    lamp.add_argument("--first-step", type=int, default=1,
                      help="lamp step in frame-0000.png (default 1)")
    args = parser.parse_args()
    if args.self_test and not args.scene:
        return self_test()
    if not args.scene or args.self_test:
        parser.error("choose room, sponza, arch or --self-test")
    try:
        if args.scene == "arch":
            with Image.open(args.image) as image:
                result = arch(image)
        elif args.scene == "room":
            result = room(args.image)
        else:
            result = sponza(args.folder, args.first_step)
    except (OSError, ValueError) as error:
        parser.error(str(error))
    print(json.dumps(result))


if __name__ == "__main__":
    main()
