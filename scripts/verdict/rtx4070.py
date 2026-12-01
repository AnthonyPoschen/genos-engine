#!/usr/bin/env python3
"""PASS, FAIL, or UNSURE for an RTX 4070 benchmark directory.

Reads the files the existing bench and capture tools already write and
compares four metrics with the pinned reference (default ``52875490``).

  mid_luma          middle-third linear Rec.709 from the fill-knockout
                    ``bands`` print (frame 40 of that harness)
  overall_luma      mean of the top, mid, and bottom bands on that line
                    (the three vertical thirds)
  long_run_energy   whole-frame sRGB-code luma from ``fill energy``
                    (``all``), the highest frame number in the log
  lighting_ms       median ``lighting_span_ms`` from a ``--profile-passes``
                    CSV, or, when that CSV is absent, the median ``lighting=``
                    field of ``GPU_MS`` lines

``LIGHTING_MS total`` is not lighting_ms. That total leaves pass 9 out.
``fps`` on ``GPU_MS`` and ``BENCH`` lines is read so a timing log is
recognised. Frames per second are not a fifth metric.

A metric with no candidate sample, or no reference sample, is UNSURE.
One sample has no noise band. Two or more use the p10–p90 half-width
(two samples: half the gap, so the band is the min and the max). The
verdict is PASS when that whole band sits inside the pass tolerance,
FAIL when the whole band sits outside the fail tolerance, and UNSURE
when the band crosses either edge.

Exit 0 PASS, 1 FAIL, 2 UNSURE. Stdout is the table and one verdict line.
``--out`` (default ``./genos-debug/verdict/4070``) receives ``verdict.txt``.
``GENOS_VERDICT_4070_REFERENCE`` and ``GENOS_VERDICT_OUT`` apply only when
the matching flag was omitted.

Tolerances (also in docs/VERIFY.md):

  mid_luma, overall_luma   pass 0.01, fail 0.03   absolute linear luma
  long_run_energy          pass 2,    fail 8      absolute sRGB-code luma
  lighting_ms              pass 5%,   fail 10%    of the reference value

The 5% lighting allowance is one still capture against the pin. The fail
line is twice that, ``noise_multiple`` in ``crates/lighting-ref/lighting-ref.conf``.
"""

from __future__ import annotations

import argparse
import csv
import os
import re
import statistics
import sys
from dataclasses import dataclass, field
from pathlib import Path

PASS = "PASS"
FAIL = "FAIL"
UNSURE = "UNSURE"
CODE = {PASS: 0, FAIL: 1, UNSURE: 2}

DEFAULT_ID = "52875490"
PINNED_SHA = "528754908f83b9dd016687d2493b723155028529"

# (pass, fail, relative). Relative tolerances scale by the reference value.
TOLERANCES: dict[str, tuple[float, float, bool]] = {
    "mid_luma": (0.01, 0.03, False),
    "overall_luma": (0.01, 0.03, False),
    "long_run_energy": (2.0, 8.0, False),
    "lighting_ms": (0.05, 0.10, True),
}
METRICS = tuple(TOLERANCES)

BANDS = re.compile(
    r"bands top ([0-9]+(?:\.[0-9]+)?) mid ([0-9]+(?:\.[0-9]+)?) "
    r"bottom ([0-9]+(?:\.[0-9]+)?) left ([0-9]+(?:\.[0-9]+)?) right ([0-9]+(?:\.[0-9]+)?)"
)
ENERGY = re.compile(
    r"fill energy: frame (\d+) sRGB luma all ([0-9]+(?:\.[0-9]+)?) mid ([0-9]+(?:\.[0-9]+)?)"
)
GPU_MS = re.compile(
    r"GPU_MS\s+frames=\d+\s+size=(\d+)x(\d+)\s+.*?lighting=([0-9]+(?:\.[0-9]+)?)\b.*?fps=([0-9]+(?:\.[0-9]+)?)"
)
FPS_LINE = re.compile(r"\bfps=([0-9]+(?:\.[0-9]+)?)")

SKIP_SUFFIXES = {".png", ".jpg", ".jpeg", ".webp", ".bin", ".exr", ".hdr", ".gif", ".wasm"}


@dataclass
class Series:
    """One metric's samples and where they were read."""

    values: list[float] = field(default_factory=list)
    notes: list[str] = field(default_factory=list)
    sizes: set[tuple[int, int]] = field(default_factory=set)

    def median(self) -> float | None:
        if not self.values:
            return None
        return float(statistics.median(self.values))

    def noise(self) -> float:
        """Half-width of the noise band. One sample has no band."""
        if len(self.values) < 2:
            return 0.0
        ordered = sorted(self.values)
        if len(ordered) == 2:
            return abs(ordered[1] - ordered[0]) / 2.0
        return max(0.0, (_percentile(ordered, 0.9) - _percentile(ordered, 0.1)) / 2.0)


@dataclass
class Capture:
    mid_luma: Series = field(default_factory=Series)
    overall_luma: Series = field(default_factory=Series)
    long_run_energy: Series = field(default_factory=Series)
    lighting_ms: Series = field(default_factory=Series)
    lighting_csv: Series = field(default_factory=Series)
    lighting_gpu: Series = field(default_factory=Series)
    fps: Series = field(default_factory=Series)
    energy_frame: int = -1

    def series(self, name: str) -> Series:
        return getattr(self, name)


def _percentile(ordered: list[float], p: float) -> float:
    if len(ordered) == 1:
        return ordered[0]
    index = p * (len(ordered) - 1)
    low = int(index)
    high = min(low + 1, len(ordered) - 1)
    frac = index - low
    return ordered[low] * (1.0 - frac) + ordered[high] * frac


def repo_root() -> Path:
    return Path(__file__).resolve().parents[2]


def read_texts(root: Path) -> list[tuple[Path, str]]:
    found: list[tuple[Path, str]] = []
    if not root.is_dir():
        return found
    for path in sorted(root.rglob("*")):
        if not path.is_file():
            continue
        if path.name == "verdict.txt" or path.suffix.lower() in SKIP_SUFFIXES:
            continue
        blob = path.read_bytes()
        if b"\0" in blob[:1024]:
            continue
        found.append((path, blob.decode("utf-8", errors="replace")))
    return found


def _floats(row: dict[str, str], key: str) -> float | None:
    raw = row.get(key)
    if raw is None or raw.strip() == "":
        return None
    try:
        value = float(raw)
    except ValueError:
        return None
    if value != value:  # NaN
        return None
    return value


def parse_tree(root: Path) -> Capture:
    """Read every text file under ``root`` into one capture."""
    capture = Capture()
    for path, text in read_texts(root):
        _parse_csv(path, text, capture)
        _parse_log(path, text, capture)
    _choose_lighting(capture)
    return capture


def _parse_csv(path: Path, text: str, capture: Capture) -> None:
    lines = text.splitlines()
    if not lines or "lighting_span_ms" not in lines[0]:
        return
    reader = csv.DictReader(lines)
    if reader.fieldnames is None or "lighting_span_ms" not in reader.fieldnames:
        return
    for row in reader:
        value = _floats(row, "lighting_span_ms")
        if value is None:
            continue
        capture.lighting_csv.values.append(value)
    if capture.lighting_csv.values:
        capture.lighting_csv.notes.append(str(path))


def _parse_log(path: Path, text: str, capture: Capture) -> None:
    for line in text.splitlines():
        bands = BANDS.search(line)
        if bands:
            top, mid, bottom = (float(bands.group(i)) for i in (1, 2, 3))
            capture.mid_luma.values.append(mid)
            capture.overall_luma.values.append((top + mid + bottom) / 3.0)
            capture.mid_luma.notes.append(str(path))
            capture.overall_luma.notes.append(str(path))
        energy = ENERGY.search(line)
        if energy:
            frame = int(energy.group(1))
            overall = float(energy.group(2))
            if frame >= capture.energy_frame:
                if frame > capture.energy_frame:
                    capture.long_run_energy.values.clear()
                    capture.energy_frame = frame
                capture.long_run_energy.values.append(overall)
                capture.long_run_energy.notes.append(f"{path} frame {frame}")
        gpu = GPU_MS.search(line)
        if gpu:
            width, height = int(gpu.group(1)), int(gpu.group(2))
            capture.lighting_gpu.values.append(float(gpu.group(3)))
            capture.lighting_gpu.sizes.add((width, height))
            capture.lighting_gpu.notes.append(str(path))
            capture.fps.values.append(float(gpu.group(4)))
            continue
        fps = FPS_LINE.search(line)
        if fps:
            capture.fps.values.append(float(fps.group(1)))


def _choose_lighting(capture: Capture) -> None:
    """Prefer the profile-passes CSV. A disagreeing GPU_MS median is recorded.

    Picture sizes stay on the series either way. Two ``GPU_MS`` sizes, or a
    size that differs from the reference, are UNSURE even when the CSV is the
    sample.
    """
    csv_mid = capture.lighting_csv.median()
    gpu_mid = capture.lighting_gpu.median()
    capture.lighting_ms.sizes.update(capture.lighting_gpu.sizes)
    if csv_mid is not None:
        capture.lighting_ms.values.extend(capture.lighting_csv.values)
        capture.lighting_ms.notes.extend(capture.lighting_csv.notes)
        if gpu_mid is not None:
            capture.lighting_ms.notes.append(f"gpu_ms_median={gpu_mid:.4f}")
        return
    capture.lighting_ms.values.extend(capture.lighting_gpu.values)
    capture.lighting_ms.notes.extend(capture.lighting_gpu.notes)


@dataclass
class Row:
    metric: str
    candidate: float | None
    reference: float | None
    delta: float | None
    pass_tol: float | None
    fail_tol: float | None
    noise: float
    verdict: str
    reason: str


def _limits(metric: str, reference: float | None) -> tuple[float | None, float | None]:
    pass_tol, fail_tol, relative = TOLERANCES[metric]
    if reference is None:
        return None, None
    if relative:
        scale = abs(reference)
        return pass_tol * scale, fail_tol * scale
    return pass_tol, fail_tol


def judge_metric(metric: str, candidate: Series, reference: Series) -> Row:
    cand = candidate.median()
    ref = reference.median()
    noise = candidate.noise() + reference.noise()
    pass_tol, fail_tol = _limits(metric, ref)
    if cand is None or ref is None or pass_tol is None or fail_tol is None:
        missing = []
        if cand is None:
            missing.append("candidate")
        if ref is None:
            missing.append("reference")
        return Row(metric, cand, ref, None, pass_tol, fail_tol, noise, UNSURE, "missing " + " and ".join(missing))
    if metric == "lighting_ms" and _sizes_disagree(candidate, reference):
        return Row(
            metric,
            cand,
            ref,
            cand - ref,
            pass_tol,
            fail_tol,
            noise,
            UNSURE,
            "picture size differs",
        )
    if metric == "lighting_ms" and _csv_gpu_disagree(candidate, pass_tol):
        return Row(
            metric,
            cand,
            ref,
            cand - ref,
            pass_tol,
            fail_tol,
            noise,
            UNSURE,
            "profile-passes and GPU_MS disagree",
        )
    delta = cand - ref
    low, high = cand - noise, cand + noise
    inside = high <= ref + pass_tol and low >= ref - pass_tol
    outside = low > ref + fail_tol or high < ref - fail_tol
    if inside:
        verdict, reason = PASS, "within tolerance"
    elif outside:
        verdict, reason = FAIL, "outside tolerance"
    else:
        verdict, reason = UNSURE, "noise band crosses the tolerance"
    return Row(metric, cand, ref, delta, pass_tol, fail_tol, noise, verdict, reason)


def _sizes_disagree(candidate: Series, reference: Series) -> bool:
    if len(candidate.sizes) > 1 or len(reference.sizes) > 1:
        return True
    if candidate.sizes and reference.sizes and candidate.sizes != reference.sizes:
        return True
    return False


def _csv_gpu_disagree(candidate: Series, pass_tol: float) -> bool:
    median = candidate.median()
    if median is None:
        return False
    for item in candidate.notes:
        if item.startswith("gpu_ms_median="):
            gpu = float(item.split("=", 1)[1])
            return abs(gpu - median) > pass_tol
    return False


def judge(candidate: Capture, reference: Capture) -> list[Row]:
    return [judge_metric(name, candidate.series(name), reference.series(name)) for name in METRICS]


def overall(rows: list[Row]) -> str:
    if any(row.verdict == FAIL for row in rows):
        return FAIL
    if any(row.verdict == UNSURE for row in rows):
        return UNSURE
    return PASS


def _cell(value: float | None, metric: str) -> str:
    if value is None:
        return "missing"
    if metric == "lighting_ms":
        return f"{value:.3f}"
    if metric == "long_run_energy":
        return f"{value:.2f}"
    return f"{value:.4f}"


def _signed(value: float | None, metric: str) -> str:
    if value is None:
        return "n/a"
    text = _cell(abs(value), metric)
    return f"+{text}" if value >= 0 else f"-{text}"


def render_table(rows: list[Row], status: str, reference_label: str) -> str:
    header = ("metric", "candidate", "reference", "delta", "pass_tol", "fail_tol", "noise", "verdict")
    body = []
    for row in rows:
        body.append(
            (
                row.metric,
                _cell(row.candidate, row.metric),
                _cell(row.reference, row.metric),
                _signed(row.delta, row.metric),
                _cell(row.pass_tol, row.metric),
                _cell(row.fail_tol, row.metric),
                _cell(row.noise, row.metric),
                row.verdict,
            )
        )
    widths = [len(name) for name in header]
    for line in body:
        for index, cell in enumerate(line):
            widths[index] = max(widths[index], len(cell))
    def format_line(cells: tuple[str, ...]) -> str:
        return "  ".join(cell.ljust(widths[index]) for index, cell in enumerate(cells))

    lines = [format_line(header), format_line(tuple("-" * width for width in widths))]
    lines.extend(format_line(line) for line in body)
    if status == PASS:
        reason = "all metrics within tolerance"
    else:
        parts = [f"{row.metric} {row.reason}" for row in rows if row.verdict == status]
        # A FAIL with a leftover UNSURE still reports the FAIL rows.
        if status == FAIL:
            parts = [f"{row.metric} {row.reason}" for row in rows if row.verdict == FAIL]
        reason = "; ".join(parts)
    lines.append(f"{status} {reason} reference={reference_label}")
    return "\n".join(lines) + "\n"


def resolve_reference(token: str) -> tuple[Path, str]:
    direct = Path(token)
    if direct.is_dir():
        label = token
        source = direct / "source.txt"
        if source.is_file() and PINNED_SHA in source.read_text(encoding="utf-8"):
            label = PINNED_SHA
        return direct.resolve(), label
    pin = repo_root() / "scripts" / "verdict" / "refs" / token
    if pin.is_dir():
        label = PINNED_SHA if token == DEFAULT_ID else token
        return pin.resolve(), label
    raise FileNotFoundError(token)


def parse_args(argv: list[str]) -> argparse.Namespace:
    parser = argparse.ArgumentParser(
        prog="verdict-4070",
        description=(
            "Compare an RTX 4070 results directory with the pinned reference. "
            f"The default reference is commit {PINNED_SHA} (id {DEFAULT_ID})."
        ),
    )
    parser.add_argument("results", help="directory of profile-passes CSV, luma and energy logs, and fps logs")
    parser.add_argument(
        "--reference",
        help=f"results directory, or a pin id under scripts/verdict/refs (default {DEFAULT_ID})",
    )
    parser.add_argument(
        "--out",
        help="directory for verdict.txt (default ./genos-debug/verdict/4070)",
    )
    args = parser.parse_args(argv)
    if args.reference is None:
        args.reference = os.environ.get("GENOS_VERDICT_4070_REFERENCE", DEFAULT_ID)
    if args.out is None:
        args.out = os.environ.get("GENOS_VERDICT_OUT", "genos-debug/verdict/4070")
    return args


def main(argv: list[str] | None = None) -> int:
    try:
        args = parse_args(sys.argv[1:] if argv is None else argv)
    except SystemExit as err:
        code = err.code
        if code not in (0, None):
            print(f"{UNSURE} bad arguments", file=sys.stdout)
            return CODE[UNSURE]
        return 0
    results = Path(args.results)
    out = Path(args.out)
    if not out.is_absolute():
        out = Path.cwd() / out
    try:
        reference_dir, label = resolve_reference(args.reference)
    except FileNotFoundError:
        text = f"{UNSURE} reference not found reference={args.reference}\n"
        sys.stdout.write(text)
        return CODE[UNSURE]
    if not results.is_dir():
        text = f"{UNSURE} results not found reference={label}\n"
        sys.stdout.write(text)
        _write(out, text)
        return CODE[UNSURE]
    rows = judge(parse_tree(results), parse_tree(reference_dir))
    status = overall(rows)
    text = render_table(rows, status, label)
    sys.stdout.write(text)
    _write(out, text)
    return CODE[status]


def _write(out: Path, text: str) -> None:
    out.mkdir(parents=True, exist_ok=True)
    (out / "verdict.txt").write_text(text, encoding="utf-8")


if __name__ == "__main__":
    sys.exit(main())
