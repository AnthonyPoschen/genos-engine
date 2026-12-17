#!/usr/bin/env python3
"""Run genos-camera and the frame, resize, skinned and scope tests under the Khronos validation layer
and fail on any validation error not listed in lint/vk-device-limits.txt.

Test pass/fail is not graded here (software-GPU results are unproven); only
Vulkan API misuse is. Needs a Wayland display and a Vulkan driver in the env.
Usage: scripts/vk-validation-gate.py [--self-test] [LOG...]
"""
import os
import re
import subprocess
import sys
from collections import Counter
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
ALLOW = ROOT / "lint" / "vk-device-limits.txt"
ERROR = re.compile(r"Validation Error: \[ ([^\]\s]+) \]")


def allowed() -> set[str]:
    out = set()
    for line in ALLOW.read_text().splitlines():
        line = line.strip()
        if line and not line.startswith("#"):
            out.add(line)
    return out


def errors(text: str) -> Counter:
    return Counter(ERROR.findall(text))


def grade(found: Counter, allow: set[str]) -> list[str]:
    return sorted(vuid for vuid in found if vuid not in allow)


def cargo_profile_args() -> list[str]:
    # ci-gpu-integrity.sh sets this so lavapipe+validation stay inside the
    # house 16 GiB cgroup. Assertions are unchanged; only the Rust profile.
    if os.environ.get("GENOS_GPU_INTEGRITY_RELEASE") == "1":
        return ["--release"]
    return []



def layer_manifest() -> str | None:
    """The path of the Khronos validation layer manifest the loader will find, or None.

    VK_INSTANCE_LAYERS names a layer the loader cannot find without an error, so a
    machine with no layer installed would grade every run as clean.
    """
    dirs: list[str] = []
    for var in ("VK_LAYER_PATH", "VK_ADD_LAYER_PATH"):
        dirs += [d for d in os.environ.get(var, "").split(os.pathsep) if d]
    data = os.environ.get("XDG_DATA_DIRS", "/usr/local/share:/usr/share").split(os.pathsep)
    home = os.environ.get("XDG_DATA_HOME", os.path.expanduser("~/.local/share"))
    for base in [home, *data, "/etc"]:
        dirs.append(os.path.join(base, "vulkan", "explicit_layer.d"))
    for d in dirs:
        try:
            names = os.listdir(d)
        except OSError:
            continue
        for name in names:
            if name.lower().startswith("vklayer_khronos_validation") and name.endswith(".json"):
                return os.path.join(d, name)
    return None

def run(cmd: list[str], *, scene_preset: bool = False) -> str:
    env = dict(os.environ, VK_INSTANCE_LAYERS="VK_LAYER_KHRONOS_validation")
    if scene_preset:
        # The integrity job forces Fallback for the other processes. That
        # disables cones, so the resize test would never reach its first draw
        # with a resident field. Let this test set its own preset and scale.
        env.pop("GENOS_LIGHTING_PRESET", None)
    print("+", " ".join(cmd), flush=True)
    proc = subprocess.run(cmd, cwd=ROOT, env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
    print(f"  exit {proc.returncode}", flush=True)
    return proc.stdout


def self_test() -> None:
    sample = (
        "Validation Error: [ VUID-vkCmdDraw-None-09600 ] | MessageID = 0x1\n"
        "Validation Error: [ VUID-vkCmdDispatch-groupCountX-00386 ] | MessageID = 0x2\n"
        "Validation Error: [ UNASSIGNED-Threading-MultipleThreads ] | MessageID = 0x3\n"
    )
    found = errors(sample)
    assert grade(found, allowed()) == ["UNASSIGNED-Threading-MultipleThreads", "VUID-vkCmdDraw-None-09600"], found
    assert grade(errors("no errors\n"), allowed()) == []
    print("vk-validation-gate self-test ok")


def main() -> int:
    args = sys.argv[1:]
    if args == ["--self-test"]:
        self_test()
        return 0
    if args:
        text = "".join(Path(p).read_text(errors="replace") for p in args)
    else:
        manifest = layer_manifest()
        if manifest is None:
            print(
                "FAIL: the Khronos validation layer is not installed, so no run can be graded. "
                "Install it (vulkan-validation-layers) or point VK_ADD_LAYER_PATH at its explicit_layer.d.",
                file=sys.stderr,
            )
            return 1
        print(f"validation layer: {manifest}", flush=True)
        # Full destroy: the quit path otherwise leaves VkDevice alive, and the
        # validation layer reports object leaks from vkDestroyInstance.
        profile = cargo_profile_args()
        text = run(
            [
                "cargo",
                "run",
                "--locked",
                *profile,
                "-q",
                "-p",
                "genos-camera",
                "--",
                "--frames",
                "60",
                "--lifecycle-full-destroy",
            ]
        )
        if "Validation Error" not in text and "genos-camera frames=" not in text:
            print(text[-4000:])
            print("genos-camera did not draw its frames", file=sys.stderr)
            return 1
        text += run(
            [
                "cargo",
                "test",
                "--locked",
                *profile,
                "-p",
                "genos-render",
                "--test",
                "gpu_frame",
                "--",
                "--test-threads=1",
            ]
        )
        # The first Fallback composite after resize binds the reflection pair
        # even with a zero view budget. A later water draw cannot initialise it.
        fallback = run(
            [
                "cargo",
                "test",
                "--locked",
                *profile,
                "-p",
                "genos-render",
                "--test",
                "swapchain_recreate",
                "a_resize_replaces_the_swapchain_and_keeps_presenting",
                "--",
                "--exact",
                "--nocapture",
                "--test-threads=1",
            ]
        )
        if "Validation Error" not in fallback and "test result: ok. 1 passed" not in fallback:
            print(fallback[-2000:])
            print("the Fallback resize test did not present its frames", file=sys.stderr)
            return 1
        text += fallback
        # Odd pixel counts expose clears into allocation padding. The test
        # also reads cone statistics back from the work buffer.
        resize = "the_room_corner_blocks_bounce_after_a_resize"
        resize_log = run(
            [
                "cargo",
                "test",
                "--locked",
                *profile,
                "-p",
                "genos-render",
                "--test",
                "cone_stability",
                resize,
                "--",
                "--exact",
                "--nocapture",
                "--test-threads=1",
            ],
            scene_preset=True,
        )
        if "Validation Error" not in resize_log and "347x195 scale 4, peak bounce" not in resize_log:
            print(resize_log[-2000:])
            print("cone test did not draw the resized frame", file=sys.stderr)
            return 1
        text += resize_log
        # The skinned draw: hidden triangle ranges and bind-pose morph offsets.
        text += run(
            [
                "cargo",
                "test",
                "--locked",
                *profile,
                "-p",
                "genos-render",
                "--test",
                "skinned_regions",
                "--",
                "--test-threads=1",
            ]
        )
        # The scope: the portal push range in the raster, the lens words in
        # the display pass, a squeezed viewmodel (docs/systems/scopes.md).
        text += run(
            [
                "cargo",
                "test",
                "--locked",
                *profile,
                "-p",
                "genos-render",
                "--test",
                "scope_picture",
                "--",
                "--test-threads=1",
            ]
        )
    found = errors(text)
    allow = allowed()
    for vuid, n in sorted(found.items()):
        print(f"{n:6} {vuid}{'  (device limit, allowed)' if vuid in allow else ''}")
    bad = grade(found, allow)
    if bad:
        print(f"FAIL: {len(bad)} Vulkan validation error kind(s): {', '.join(bad)}", file=sys.stderr)
        return 1
    print("vk validation: clean")
    return 0


if __name__ == "__main__":
    sys.exit(main())
