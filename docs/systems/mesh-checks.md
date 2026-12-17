# Mesh checks

Status: the numbers are built as a library and a command line (`crates/meshcheck`, `genos-meshcheck`). The pictures are not built. Not yet wired to MCP.

A mesh an agent edits needs a way to say what is wrong with it, in ids the agent can act on. The checks read a mesh-workbench workspace (`project.json`) and report compact numbers that name the failure, not a score. The rule is to measure, then compare against a limit.

## What is checked

| Check | What it reports | Fails when |
| --- | --- | --- |
| Topology | Vertices, faces, triangles, boundary edges and loops, non-manifold edges, edges two faces walk the same way (a flipped face), degenerate faces, duplicate faces, loose vertices, faces naming a missing vertex. | There is an open boundary loop, a non-manifold edge, a flipped edge, a degenerate or duplicate face, a loose vertex, or a face naming a missing vertex. A deliberately open mesh, such as a plane, reports its loops. |
| UV | Faces mapped, incomplete, with zero area, mirrored (the minority winding), outside 0..1. Stretch per face (Sander, Snyder, Gortler, Hoppe 2001: the larger singular value over the smaller, 1 is a pure scale); mean, p95, the worst five faces. Texel density min, median, max and ratio for a texture size. | A face is incomplete or flat in UV, the p95 stretch is over 2, or the density ratio is over 3. A mesh with no UVs at all is a blockout and does not fail. |
| Skin | Weights that do not sum to 1, vertices with no weights, more than four influences, weights naming an unknown bone, bones that weight nothing, bones outside the mesh bounds, mirror error of the `_L` and `_R` pairs, per-bone vertex count and peak. Nearest-bone mismatch: a vertex whose heaviest bone is not one of its two nearest bones. | A vertex has no weights or weights off 1, a weight names an unknown bone, a bone weights nothing or sits outside the bounds, or a vertex is pulled most by a far bone. More than four influences, the mirror error and the per-bone figures are reported only. |
| Rig fit | Each bone's segment is sampled inside the mesh volume. Per bone: the fraction of the segment that is outside, the greatest distance outside, and the distance from the mid-segment to the centroid of the mesh cross-section at that plane. | More than 5% of a bone is outside a closed mesh, a sample sits farther outside than 2% of the bounding diagonal, or the centroid offset is more than half the local section radius. An open mesh reports the figures and does not fail the inside test. |
| Pose | Every bone with a parent is turned 60 degrees each way about X, Y and Z, one bone at a time, and skinned linearly. Per bone, the edge that changed length most, and the stress pose that loses the most signed volume. Each of those bones is also twisted 180 degrees about its rest axis, and the joint ring (vertices weighted to that bone and another) is measured for radius collapse — the candy-wrapper. Vertices on an over-limit edge, and a hint: run `auto_weights`, or `add_bone` near vertices that sit far from the current rig. | A bone's worst edge changes by more than 1.5 times, longer or shorter; posed volume falls below half of rest; or a twist shrinks the joint radius by more than 2 times. |
| Budget | Triangles per level, `_lodN` names the level. | LOD0 is over `--triangle-budget`, or a level has no fewer triangles than the one before. |

## Command line

`genos-meshcheck [--json] [--triangle-budget N] [--texture-size PIXELS] [--uv-stretch LIMIT] [--density-ratio LIMIT] [--pose-stretch LIMIT] [--pose-volume LIMIT] [--pose-twist LIMIT] DIR|project.json` prints one line per check and one line per failure, each failure starting with the check that found it. `--json` prints the whole report, with the first 20 ids of each list. Exit 0 when nothing failed, 1 when a check failed, 2 on a usage or read error.

## Humanoid bends

Use [human_bend.py](../../tools/character/human_bend.py) on a native
mesh and a bent pose. The probe uses NumPy and the release
`genos-meshkernel` example `mesh_do`. It samples the saved weights and
correctives without saving changes. From a game root, substitute the
project's asset paths, clips, bone names and measured dimensions.

```sh
python3 ../genos-engine/tools/character/human_bend.py "$model" \
  --clips "$clips" --part body --bone forearm_l --clip prone_crawl \
  --time 0.30 --radius-mm 44 --half-band-mm 87 \
  --clearance-mm 3 --min-run-mm 40 --min-gap-mm 0 --max-fold-deg 100
```

Omit `--clips` for inline clips. Repeat `--time` for other frames.
For a custom chain supply the bone names in `--proximal` and `--distal`.
The radius is half the rest thickness. The band extends the specified
distance in both directions from the pivot. An adult knee example
used `--bone shin_l --radius-mm 72 --half-band-mm 132`. Choose thresholds
for the pose. Require a long contact run only when the limb closes.

The JSON array reports angle, edge stretch and compression, capped
volume ratio, largest adjacent normal turn and distances in mm. Rays
test 31 sections across the fold. A negative minimum indicates overlap.
No paired hits produce a null minimum. The three continuous runs are
at −0.42, 0 and +0.42 radii. Each step along the bisector is 0.025
radii. A missed ray or crossing ends the run. Sampling can miss
intersections. Follow the [rigging review](../../skills/humanoid/RIG.md#measure-the-inside-of-a-closing-joint)
for the silhouette and motion checks. The command exits 1 for a missed
threshold and 2 for invalid input.

To reuse a native `sample_clip` reply, call `human_bend.measure_bend`
with the document's mesh, raw reply, bone name and dimensions.
[human_checks.py](../../tools/character/human_checks.py) also provides
skin and mask validation, closed shell and hair checks, lid exposure,
mouth gap and dental travel. For limb checks use these functions.

- `finger_bend(sample, proximal, distal)` takes a native sample and two
  bone names. It returns the unsigned angle in degrees.
- `edge_ratios(rest, posed, a, b)` compares indexed edge lengths.
  `max_fold_deg(points, faces)` finds the largest adjacent face turn.
- `limb_profile(points, faces, pivot, proximal, view, heights)` returns
  signed left and right outlines in model units. Select the limb faces
  once at rest. Pass the posed positions, the two joint centres and
  a direction toward the camera. Heights run from the pivot toward
  the proximal joint in projection. Keep unrelated limbs out of the patch.
- `ground_clearances(points, regions)` takes vertex masks or index lists.
  The output is each region's minimum height above the ground plane.

Use document IDs for bind checks and
zero-based array rows for posed faces. Supply positions in a common
head frame to isolate the expressions. Keep clip choices, expected
parts and acceptance thresholds in the game. Run the fixture tests
with `python3 -m unittest discover -s tools/character -p 'test_human*.py'`
from the engine root.

## Choices

- The crate reads `project.json` with `genos-json`. It does not link `gpt-mesh`, so ADR 0042 holds: only `genos-meshbench` names it. It reads the fields it needs and ignores the rest.
- The poses use the rest pivots of the bones and euler angles, as mesh-workbench poses a clip. They are a stress test, not the game's animation runtime.
- Nothing here draws. A check that needs a picture (fixed-view renders, the bone overlay, per-bone weight heatmaps) is the next layer on the engine's renderer, on a GPU, and says so when it is not run.
- `evaluate` is the one score for a document: it runs the checks above, plus detail (median edge over the bounding diagonal; a crude blockout fails), an optional front-view silhouette against a reference mask, optional clothing poke-through between an inner and an outer part, and a face/head region check (the part exists and has UVs; a front shot that reads as a face is not scored yet).
