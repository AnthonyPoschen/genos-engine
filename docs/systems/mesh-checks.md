# Mesh checks

Status: the numbers are built as a library and a command line (`crates/meshcheck`, `genos-meshcheck`). The offline [animation probe](#animated-surface-deformation) adds wireframe heat maps. Neither tool requires MCP.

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

## Animated surface deformation

Build the [human-deform probe](../../tools/character/src/bin/human-deform/main.rs)
with `cargo build --release -p genos-character --bin human-deform` in the
engine checkout. Run it from a game root. PNG output uses ImageMagick 7
(`magick`). These examples assume a sibling engine checkout. Set `model`
and `clips` to the object's document and external clip set. The probe
works on deforming meshes without requiring a humanoid skeleton.

```sh
probe=../genos-engine/target/release/human-deform
"$probe" "$model" --part body --rest --heatmap --out genos-debug/bind
"$probe" "$model" --clips "$clips" --all-clips --fps 30 \
  --group-by bone --limit stretch=2 --limit compression=3 \
  --heatmap --view 0 0 --out genos-debug/front > genos-debug/clips.json
"$probe" "$model" --part body --clips "$clips" --clip sprint \
  --bounds -.24 .63 -.19 .24 1.05 .19 --fps 120 \
  --limit compression=3 --limit bend_deg=60 --heatmap --peak bend_deg
```

- Pass a native `.gmesh` or JSON document. The default uses the linked
  mesh kernel. Supply `--mesh-do PATH` to run a separate kernel executable. The tool saves a temporary copy and
  reads the kernel's `sample_clip` positions, including pose correctives.
- Choose `--rest` for the bind pose, `--clip NAME` for a single animation
  or `--all-clips` for the entire set. Supply `--clips FILE` to replace
  the inline selection with an external set. Each clip includes its
  keys and both endpoints. Add regular samples with `--fps RATE` or
  restrict the run to repeated `--time SECONDS` values. Each time must
  be valid for every selected clip. Check runtime blends separately.
- Narrow the selection with `--part NAME`, repeated `--bone NAME` for
  influences and `--bounds XMIN YMIN ZMIN XMAX YMAX ZMAX` in bind metres.
  Every vertex of a face must match all filters and have positive weight
  on at least one listed bone when that filter is set. Include skin on
  both sides of seams. A tight box cuts the neighbourhood at its edge.
- Use `--group-by bone` or `--group-by part` to find smaller faults in
  the same pass. `groups` partitions the selected faces after measurement,
  preserving adjacency across group boundaries. Each group reports its
  face count and each metric's independent peak, original face ID, time
  and bind value on the same triangle. A missing measurement is null.
  With a limit, `faces_over_limit` counts distinct faces that exceeded it
  at any sample. `new_faces` excludes faces that already exceeded it on
  any triangle at rest. The global failure policy stays the same.
- Bone grouping sums saved weights over each face and uses the largest
  sum, breaking ties by first encounter. Treat this as a location hint.
  Inspect all influences and active correctives before assigning a cause.
  Part grouping requires whole-face membership. Shared and unmatched
  faces appear under `(overlap)` and `(unassigned)`. Bone grouping
  retains `(unweighted)` faces. Check that group counts cover the intended
  surface. The numbers in the example are review guides for the first
  sweep. Calibrate limits by material, region and pose before using them
  as acceptance criteria.
- Test contact separately. For two local patches chosen in bind space,
  call `genos_character::human_checks::crossing_quads(&posed, &ribs, &arms)` with zero-based
  quad indices into the same `Vec3` position array. Each returned pair
  indexes the original patch rows, once per crossing pair of quads.
  The test uses both edge directions and skips faces sharing a vertex.
  It catches strict crossings through the interior of the native 0–2
  triangles. It cannot certify separation at tangent or coplanar contact,
  exact triangle boundaries or complete enclosure. Inspect signed gaps
  and the contact silhouette too.
- Standard output is JSON. Each metric records its worst time, value,
  face and vertex IDs, strongest summed bone influence and bind centre.
  The 95th percentile is over valid triangle entries at that time.
  `--limit METRIC=MAX` is repeatable. `over_limit` counts failing poses,
  `faces_over_limit` counts distinct affected faces in the peak pose.
  Exit 1 means a requested bound failed or the metric had no samples.
  Invalid input and collapsed geometry exit 2. Choose bounds for the
  region and motion. The example values are local review thresholds.
- With `--all-clips`, the JSON contains a `clips` array of individual
  reports and a `failures` list of clip names. The tool finishes all
  clips before exiting 1 for failed limits. Each map has its own
  numbered subdirectory under the output directory. The report gives
  its exact path. A new run using the same directory can overwrite maps.
- `--heatmap` writes one `deformation.png` in `genos-debug/deformation`
  or `--out DIR`. Choose the worst frame with `--peak METRIC` (default
  `stretch`). Use `--view YAW PITCH` in degrees (default −58 −10). Try
  0 0 for the front, −90 0 for profile or −15 −60 under a raised leg.
  The depth buffer shows the nearest selected surfaces. Counts include
  hidden faces. An ID marked hidden received no visible pixels. Change
  the view to inspect it. Colour ranges stay fixed. Caption guides
  change with explicit limits and never fail a run on their own.
- For multiple samples the last row maps every face's maximum over
  the clip onto the bind mesh. Each face counts once even if both
  triangles exceeded the guide in several poses. The row combines times.
  Read `heatmap.counts.clip` for these counts and `heatmap.counts.posed`
  for the single frame selected by `--peak`. For a secondary hot patch,
  narrow the region and rescan to locate its own worst time.

| Metric | Meaning at the worst triangle or quad |
| --- | --- |
| `stretch`, `compression` | Largest principal stretch and reciprocal smallest principal stretch relative to bind. A diagonal pinch can leave all boundary edges long. |
| `area_gain`, `area_loss` | Posed triangle area divided by bind area and its inverse. |
| `crowding` | Largest bind-to-posed area ratio over the triangle's three incident vertex neighbourhoods. Each neighbourhood sums selected triangles touching that vertex. |
| `shear_deg` | Largest absolute change of a triangle corner angle. |
| `fold_deg` | Largest angle between adjacent triangle normals, including internal diagonals. |
| `bend_deg` | Angle between the two triangle normals within a quad, split on its first diagonal. |
| `twist_deg` | Largest change from bind in rotation of opposite quad edges about the line joining their midpoints. |
| `aspect` | Condition number of the quad's centre Jacobian. A square gives 1. |
| `corner_deg` | 90° minus the smallest included corner of a quad. A limit of 70 flags corners below 20°. |

For embedded checks, construct a [DeformationScan](../../tools/character/src/deformation.rs)
with `DeformationScan::new(&mesh, None, &[], None)?` and call
`scan.measure(&sample, &limits)?` on each native reply. The last four metrics need quads. Triangles use a fan from the
first vertex of each face. A nearby surface can cross the patch without
stretching it. Check self-intersections, silhouette and
[hinge contact](#humanoid-bends) independently.

For a broad crease, call `chord_deviation(profile)` from the same module
with at least three ordered 3D positions along a surface section. Select
landmarks in bind and follow their IDs into the pose. The function
returns the greatest distance to the segment joining the two endpoints,
in the input units. Rotation and translation leave it unchanged. Inspect
the clay section to distinguish a hollow from a ridge. See the
[soft-body review](../../skills/mesh-critique/GATES.md#soft-bodies-in-motion).

## Humanoid bends

Build [human-bend](../../tools/character/src/bin/human-bend.rs) with
`cargo build --release -p genos-character --bin human-bend` from the engine root.
The probe samples the saved weights and correctives on a private copy
using the linked mesh kernel. Supply `--mesh-do PATH` to run an external
mesh executable instead. From a game root, substitute the project’s
asset paths, clips, bone names and measured dimensions.

```sh
../genos-engine/target/release/human-bend "$model" \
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

To reuse a native `sample_clip` reply, call `genos_character::human_bend::measure_bend`
with the document's mesh, raw reply and a `Bend` containing the bone name and dimensions.
[human_checks](../../tools/character/src/human_checks.rs) also provides
skin and mask validation, closed shell and hair checks, lid exposure,
mouth gap and dental travel. For limb checks use these functions.

- `finger_bend(sample, proximal, distal)` takes a native sample and two
  bone names. It returns the unsigned angle in degrees.
- `toe_bend(mesh, sample, foot, toes)` returns the absolute change in
  the included angle from bind. It measures alignment independent of
  foot pitch. Use local keys to distinguish the direction of rotation.
- `edge_ratios(rest, posed, a, b)` compares indexed edge lengths.
  `max_fold_deg(points, faces)` finds the largest adjacent face turn.
- `limb_profile(points, faces, pivot, proximal, view, heights)` returns
  signed left and right outlines in model units. Select the limb faces
  once at rest. Pass the posed positions, the two joint centres and
  a direction toward the camera. Heights run from the pivot toward
  the proximal joint in projection. Keep unrelated limbs out of the patch.
- `ground_clearances(points, regions, ground_y)` takes vertex index lists.
  The output is each region's minimum height above the ground plane.

Use document IDs for bind checks and
zero-based array rows for posed faces. Supply positions in a common
head frame to isolate the expressions. Keep clip choices, expected
parts and acceptance thresholds in the game. Run the fixture tests
with `cargo test -p genos-character` from the engine root.

## Choices

- The crate reads `project.json` with `genos-json`. It does not link `gpt-mesh`, so ADR 0042 holds: only `genos-meshbench` names it. It reads the fields it needs and ignores the rest.
- The poses use the rest pivots of the bones and euler angles, as mesh-workbench poses a clip. They are a stress test, not the game's animation runtime.
- The Rust checks produce numbers. The animation probe projects measured fields on the CPU. Inspect the lit skin and bone overlay in the GPU viewer.
- `evaluate` is the one score for a document: it runs the checks above, plus detail (median edge over the bounding diagonal; a crude blockout fails), an optional front-view silhouette against a reference mask, optional clothing poke-through between an inner and an outer part, and a face/head region check (the part exists and has UVs; a front shot that reads as a face is not scored yet).
