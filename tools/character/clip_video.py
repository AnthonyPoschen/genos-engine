#!/usr/bin/env python3
"""Record a mesh clip through a private Genos editor. Requires Weston, lavapipe, Pillow and FFmpeg."""
import argparse
import base64
import contextlib
import io
import json
import math
import os
from pathlib import Path
import subprocess
import tempfile
import time
import urllib.request

from PIL import Image, ImageDraw


@contextlib.contextmanager
def child(command, env, log):
    process = subprocess.Popen(command, env=env, stdout=log, stderr=subprocess.STDOUT)
    try:
        yield process
    finally:
        if process.poll() is None:
            process.terminate()
            try:
                process.wait(timeout=5)
            except subprocess.TimeoutExpired:
                process.kill()
                process.wait()


def wait_for(path, process):
    deadline = time.monotonic() + 120
    while not path.exists():
        if process.poll() is not None or time.monotonic() >= deadline:
            raise RuntimeError(f"{process.args[0]} did not start. See editor.log")
        time.sleep(0.1)


class Editor:
    def __init__(self, url):
        self.url = url
        self.headers = {"Content-Type": "application/json", "Accept": "application/json, text/event-stream"}
        self.rpc("initialize", {"protocolVersion": "2025-03-26", "capabilities": {},
                                "clientInfo": {"name": "clip_video", "version": "1"}})

    def rpc(self, method, params):
        body = json.dumps(dict(jsonrpc="2.0", id=1, method=method, params=params)).encode()
        with urllib.request.urlopen(urllib.request.Request(self.url, body, self.headers), timeout=120) as reply:
            if method == "initialize":
                self.headers["Mcp-Session-Id"] = reply.headers["Mcp-Session-Id"]
            data = json.load(reply)
        if "error" in data:
            raise RuntimeError(data["error"])
        return data["result"]

    def call(self, name, **arguments):
        # The generic queue can drain an editor request after the viewer
        # already took its turn. Only retry an explicit dispatch rejection.
        for _ in range(4):
            result = self.rpc("tools/call", dict(name=name, arguments=arguments))
            content = result["content"]
            if not result.get("isError"):
                break
            if content[0]["text"] != "unknown command " + name.replace(".", "_"):
                raise RuntimeError(content[0]["text"])
        else:
            raise RuntimeError(content[0]["text"])
        if name == "screenshot":
            data = next(item["data"] for item in content if item["type"] == "image")
            return Image.open(io.BytesIO(base64.b64decode(data, validate=True))).convert("RGB")
        return json.loads(content[0]["text"])


@contextlib.contextmanager
def studio(args, folder):
    # A private runtime also isolates the discovery record and the MCP screenshot.
    with tempfile.TemporaryDirectory() as runtime, (folder / "editor.log").open("w") as log:
        env = dict(os.environ, XDG_RUNTIME_DIR=runtime, WAYLAND_DISPLAY="studio",
                   VK_DRIVER_FILES="/usr/share/vulkan/icd.d/lvp_icd.json")
        weston = ["weston", "--backend=headless", "--socket=studio", "--idle-time=0"]
        with child(weston, env, log) as compositor:
            wait_for(Path(runtime) / "studio", compositor)
            cmd = [args.editor, "--headless", "--viewer-gpu", "--size", "544x624", "--mcp-port", "0",
                   "--out", str(folder), "--drive", json.dumps(dict(do="open_file", path=args.mesh))]
            with child(cmd, env, log) as process:
                record = Path(runtime) / "genos/mcp" / f"{process.pid}.json"
                wait_for(record, process)
                url = json.loads(record.read_text())["url"]
                yield Editor(url)
                request = urllib.request.Request(url.removesuffix("/mcp") + "/cmd/quit", b'{"code":0}',
                                                 {"Content-Type": "application/json"})
                with urllib.request.urlopen(request, timeout=10):
                    process.wait(timeout=15)


def wait_for_maps(editor):
    deadline = time.monotonic() + 120
    editor.call("screenshot", timeout_s=30)
    while True:
        stats = editor.call("render.get_material_stats")
        lines = [s for s in stats["stream"] if s.startswith("texture_stream ")]
        maps = [dict(pair.split("=", 1) for pair in s.split()[1:]) for s in lines]
        if len(maps) == stats["textures"] and all(int(m["shown"]) <= int(m["wanted"]) for m in maps):
            return lines
        if time.monotonic() >= deadline:
            raise RuntimeError(f"texture detail did not settle: {lines}")
        time.sleep(0.15)


def record(editor, args, folder):
    view = dict(target=[0, 0.88, 0], distance=2.25, yaw=0.65, pitch=0.04)
    view.update(args.view)
    state = editor.call("editor.viewer", do="viewer_view", **view, drawer="", checks=False, bones=False)
    doc = state["doc"]
    if args.params:
        editor.call("editor.anim_params", document=doc, params=args.params)
    samples = []
    for i in range(args.frames):
        at = args.start + i / args.fps
        state = editor.call("editor.viewer", do="viewer_view", clip=args.clip, time=at, play=False, bones=False)
        if state.get("error") or state["clip"] != args.clip or state["playing"]:
            raise RuntimeError(state.get("error") or f"could not pause {args.clip} at {at}")
        row = dict(frame=i, seconds=at, clip_time=state["time"])
        if args.clip == "animator":
            row["animator"] = editor.call("editor.anim_state", document=doc)
        samples.append(row)
        if i == 0:
            maps = wait_for_maps(editor)
        for mode in (["clean", "debug"] if args.debug else ["clean"]):
            if mode == "debug":
                # Toggle only the overlay. Re-sampling a stateful graph can advance it.
                check = editor.call("editor.viewer", do="viewer_view", bones=True)
                if not check["show_bones"] or check["time"] != row["clip_time"]:
                    raise RuntimeError(f"overlay lost sync at frame {i}")
            picture = editor.call("screenshot", timeout_s=30)
            w, h = picture.size
            picture = picture.crop((0, 32, w, h - 32))
            if mode == "debug":
                label = f"{args.clip}    frame {i}    {row['clip_time']:.3f} s"
                ImageDraw.Draw(picture).text((10, 8), label, fill="white", stroke_width=2, stroke_fill="black")
            picture.save(folder / f"{mode}-{i:04}.png")
    return dict(document=doc, mesh=args.mesh, revision=state["revision"], renderer=state["renderer"],
                slots=state["slots"], first_frame_maps=maps, params=args.params,
                view=view, clip=args.clip, fps=args.fps, samples=samples)


def encode(folder, mode, fps):
    subprocess.run(["ffmpeg", "-v", "error", "-nostdin", "-framerate", str(fps),
                    "-i", str(folder / f"{mode}-%04d.png"), "-c:v", "libx264", "-threads", "2",
                    "-crf", "16", "-pix_fmt", "yuv420p", "-movflags", "+faststart",
                    str(folder / f"{mode}.mp4")], check=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("mesh", help="mesh document path")
    parser.add_argument("--clip", required=True, help="viewer clip name or animator")
    parser.add_argument("--params", type=json.loads, default={}, help="animator parameters as a JSON object")
    parser.add_argument("--view", type=json.loads, default={}, help="JSON with target, distance, yaw, pitch, hide_slots or wear")
    parser.add_argument("--start", type=float, default=0, help="start time in seconds (default 0)")
    parser.add_argument("--fps", type=int, default=24, help="samples per second, 1 to 60 (default 24)")
    parser.add_argument("--frames", type=int, default=24, help="frame count, 1 to 240 (default 24)")
    parser.add_argument("--debug", action="store_true", help="also write a synchronized skeleton and time overlay")
    parser.add_argument("--editor", default="target/release/genos-editor", help="editor executable (default target/release/genos-editor)")
    parser.add_argument("--out", type=Path, default=Path("genos-debug/animation"), help="parent of a new run directory (default ./genos-debug/animation)")
    args = parser.parse_args()
    if not (1 <= args.frames <= 240 and 1 <= args.fps <= 60 and math.isfinite(args.start) and args.start >= 0):
        parser.error("expected 1..240 frames, 1..60 fps and a finite, nonnegative start")
    if not isinstance(args.view, dict) or args.view.keys() - {"target", "distance", "yaw", "pitch", "hide_slots", "wear"}:
        parser.error("unsupported view field, see --help")
    if not isinstance(args.params, dict) or (args.params and args.clip != "animator"):
        parser.error("--params requires a JSON object and --clip animator")
    args.out.mkdir(parents=True, exist_ok=True)
    run = Path(tempfile.mkdtemp(prefix="clip-", dir=args.out))
    print(run, flush=True)
    with tempfile.TemporaryDirectory(dir=run) as temp:
        frames = Path(temp)
        with studio(args, run) as editor:
            report = record(editor, args, frames)
        (run / "frames.json").write_text(json.dumps(report, indent=2) + "\n")
        for mode in (["clean", "debug"] if args.debug else ["clean"]):
            encode(frames, mode, args.fps)
            (frames / f"{mode}.mp4").rename(run / f"{mode}.mp4")


if __name__ == "__main__":
    main()
