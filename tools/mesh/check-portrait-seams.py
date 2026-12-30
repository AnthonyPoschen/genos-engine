"""Compare fixed Pinkett close views captured by portrait-viewer.py at 1260 × 920."""

import argparse
from pathlib import Path

import numpy as np
from PIL import Image

# Three small windows cover the offending streaks in the 30 cm view.
WINDOWS = {
    "lower lid": (619, 341, 690, 366),
    "bridge": (738, 355, 821, 386),
    "lip": (698, 515, 863, 562),
}


def counts(path):
    with Image.open(path) as image:
        if image.size != (1260, 920):
            raise ValueError("Use uncropped 1260 × 920 close.png")
        rgb = np.array(image.convert("RGB"))
    # Reject blank frames and views without a lit face in the test area.
    cheek = rgb[405:470, 545:630].mean((0, 1))
    if not (80 < cheek[0] < 210 and cheek[0] > cheek[2] + 20):
        raise ValueError(f"Expected lit Pinkett cheek in {path}")
    return {
        label: int((rgb[y:b, x:a].min(2) > 155).sum())
        for label, (x, y, a, b) in WINDOWS.items()
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "baseline", type=Path, help="FrontStudy close.png with visible streaks"
    )
    parser.add_argument(
        "candidate",
        type=Path,
        help="B21 close.png under the same camera and default lighting",
    )
    args = parser.parse_args()
    before, after = counts(args.baseline), counts(args.candidate)
    print("Bright samples", before, "to", after)
    if min(before.values()) < 20:
        parser.error("Baseline must reproduce all three streaks")
    if any(after[k] > 0.1 * n for k, n in before.items()):
        raise SystemExit("Expected at least 90% fewer bright samples per window")


if __name__ == "__main__":
    main()
