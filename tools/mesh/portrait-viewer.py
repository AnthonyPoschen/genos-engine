"""Capture matched portrait views in a private Genos editor with Weston and lavapipe."""

import argparse
import base64
import contextlib
import io
import json
import os
import subprocess
import tempfile
import time
import urllib.request
from pathlib import Path

from PIL import Image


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
        self.headers = {
            "Content-Type": "application/json",
            "Accept": "application/json, text/event-stream",
        }
        self.rpc(
            "initialize",
            {
                "protocolVersion": "2025-03-26",
                "capabilities": {},
                "clientInfo": {"name": "portrait_viewer", "version": "1"},
            },
        )

    def rpc(self, method, params):
        body = json.dumps(
            {"jsonrpc": "2.0", "id": 1, "method": method, "params": params}
        ).encode()
        with urllib.request.urlopen(
            urllib.request.Request(self.url, body, self.headers), timeout=120
        ) as reply:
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
            result = self.rpc("tools/call", {"name": name, "arguments": arguments})
            content = result["content"]
            if not result.get("isError"):
                break
            if content[0]["text"] != "unknown command " + name.replace(".", "_"):
                raise RuntimeError(content[0]["text"])
        else:
            raise RuntimeError(content[0]["text"])
        if name == "screenshot":
            data = next(item["data"] for item in content if item["type"] == "image")
            return Image.open(
                io.BytesIO(base64.b64decode(data, validate=True))
            ).convert("RGB")
        return json.loads(content[0]["text"])


@contextlib.contextmanager
def studio(args, folder):
    # A private runtime also isolates the discovery record and the MCP screenshot.
    with (
        tempfile.TemporaryDirectory() as runtime,
        (folder / "editor.log").open("w") as log,
    ):
        env = dict(
            os.environ,
            XDG_RUNTIME_DIR=runtime,
            WAYLAND_DISPLAY="studio",
            VK_DRIVER_FILES="/usr/share/vulkan/icd.d/lvp_icd.json",
        )
        weston = ["weston", "--backend=headless", "--socket=studio", "--idle-time=0"]
        with child(weston, env, log) as compositor:
            wait_for(Path(runtime) / "studio", compositor)
            cmd = [
                args.editor,
                "--headless",
                "--viewer-gpu",
                "--size",
                "1260x920",
                "--mcp-port",
                "0",
                "--out",
                str(folder),
                "--drive",
                json.dumps({"do": "open_file", "path": args.mesh}),
            ]
            with child(cmd, env, log) as process:
                record = Path(runtime) / "genos/mcp" / f"{process.pid}.json"
                wait_for(record, process)
                url = json.loads(record.read_text())["url"]
                yield Editor(url)
                request = urllib.request.Request(
                    url.removesuffix("/mcp") + "/cmd/quit",
                    b'{"code":0}',
                    {"Content-Type": "application/json"},
                )
                with urllib.request.urlopen(request, timeout=10):
                    process.wait(timeout=15)


def wait_for_maps(editor):
    deadline = time.monotonic() + 120
    editor.call("screenshot", timeout_s=30)
    while True:
        stats = editor.call("render.get_material_stats")
        lines = [s for s in stats["stream"] if s.startswith("texture_stream ")]
        maps = [dict(pair.split("=", 1) for pair in s.split()[1:]) for s in lines]
        if (
            maps
            and len(maps) == stats["textures"]
            and all(int(m["shown"]) <= int(m["wanted"]) for m in maps)
        ):
            return lines
        if time.monotonic() >= deadline:
            raise RuntimeError(f"texture detail did not settle: {lines}")
        time.sleep(0.15)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "mesh", type=Path, help="Native portrait with a colour atlas in the B19 frame"
    )
    parser.add_argument(
        "--editor",
        default="target/release/genos-editor",
        help="Path to the Genos editor executable",
    )
    parser.add_argument(
        "--out",
        type=Path,
        default=Path("genos-debug/portrait-viewer"),
        help="Folder for screenshots and logs",
    )
    args = parser.parse_args()
    args.mesh = str(args.mesh.resolve(strict=True))
    args.out.mkdir(parents=True, exist_ok=True)
    with studio(args, args.out) as editor:
        for label, yaw, pitch, distance in [
            ("front", 0, 0, 0.39),
            ("angle", 0.55, 0.06, 0.39),
            ("side", 1.57, 0, 0.39),
            ("back", 3.14, 0, 0.39),
            ("low", -0.54, -0.31, 0.39),
            ("close", 0.55, 0.06, 0.30),
        ]:
            state = editor.call(
                "editor.viewer",
                do="viewer_view",
                target=[0, 1.65, 0.042],
                distance=distance,
                yaw=yaw,
                pitch=pitch,
                drawer="",
                checks=False,
                bones=False,
            )
            if (
                state.get("renderer") != "gpu"
                or state.get("error")
                or state.get("doc") != Path(args.mesh).stem
            ):
                raise RuntimeError(
                    f"Unexpected viewer state for {label}: {state.get('doc')} {state.get('renderer')} {state.get('error')}"
                )
            print(label, wait_for_maps(editor), flush=True)
            editor.call("screenshot", timeout_s=40).save(args.out / (label + ".png"))


if __name__ == "__main__":
    main()
