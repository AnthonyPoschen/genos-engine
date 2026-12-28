# Dunlin B7 eye corners, gaze and blink

[Native clip](../../assets/built/dunlin-b7/B7.gmesh) ·
[Genos capture](../../assets/source/dunlin-b7/native.mp4) ·
[Blender capture](../../assets/source/dunlin-b7/motion.mp4) ·
[Matched B6 and B7](../../assets/source/dunlin-b7/follow.jpg) ·
[Source and controls](../../assets/source/dunlin-b7/CREDITS.md)

The clearest change from [B6](dunlin-b6.md) is downward gaze. The
upper lid follows the iris, reducing the exposed white above it.
The head is held still in the matched comparison. In both videos it
turns during gaze changes and the blink. The clip demonstrates a
specific authored sequence. It has no general look controller.

## Construction

Four connected quad patches replace the inner and outer corners.
Each replaces 24 quads with 44. The medial patch rises into a small
mound. The lateral patch dips into the fold. Closure redistributes
the margin along the seam and smooths the displacement into the
surrounding rings. Edge corrections limit stretch. The resulting
55,140 quads pass native topology, sliver and fold checks at rest.
The margin remains separate from each 12.3 mm sphere.

The two vertical poses lift the upper margin by up to 1.8 mm or lower
it by 2.15 mm. The lower margin moves 46% as far and both fade toward
the corners. The four blink targets take over after vertical gaze
returns to neutral. The blink overlaps horizontal gaze and head
rotation. A simultaneous full downward gaze and blink is untested.

The 1024² atlas combines angular iris fibres, a dark border, pupil,
tinted sclera and a strip for the lid gradient. Blender varies
roughness along the waterline and uses a glossy coat over the eye.
The native viewer uses the albedo atlas. There is no refracting
corneal shell. The [native sheet](../../assets/source/dunlin-b7/native.jpg)
shows the difference from the [studio sheet](../../assets/source/dunlin-b7/motion.jpg).

## Geometry and appearance

| Measurement | B6 | B7 |
|---|---:|---:|
| Shortest closed edge relative to its rest length | 0.112 | 0.508 |
| Longest closed edge relative to its rest length | 1.980 | 1.540 |
| Visible globe width at Y 1684 mm | 22.6 mm | 22.4 mm |
| Opening inward 6 mm / centre / outward 6 mm | 8.2 / 9.2 / 6.8 mm | 7.4 / 8.4 / 6.4 mm |
| Outer socket depth error | +8.11 mm | +8.16 mm |
| Front / profile outline mean absolute error | 1.51 / 0.83 mm | 1.51 / 0.83 mm |

Each strain comparison uses the matching rest mesh. The extremes
can be on different edges. B7 measures 91,896 unique face-part edges.
Both sides passed the 0.2 mm eye grid, globe radius checks and 14
aperture probes. The full head passed rest intersection checks before
and after subdivision.

[Eye crops](../../assets/source/dunlin-b7/eyes.jpg) ·
[Portrait and gaze](../../assets/source/dunlin-b7/gaze.jpg) ·
[Clay and scan](../../assets/source/dunlin-b7/comparison.jpg) ·
[Front lights](../../assets/source/dunlin-b7/lighting.jpg) ·
[Oblique lights](../../assets/source/dunlin-b7/oblique.jpg) ·
[Registered outlines](../../assets/source/dunlin-b7/registration.jpg) ·
[Engine inspection](../../assets/source/dunlin-b7/engine.jpg)

The portrait views are generated. The scan has closed eyes and a
different identity. The last tile of the engine sheet is a Blender
material reference. No rear portrait was available.

## Native motion evidence

GazeBlinkTurn runs for two seconds. Its head and two rigid eye tracks
are accompanied by 16 keyed corrective drivers for the lid poses.
The native editor's GPU mesh viewer rendered the textured clip under
Vulkan lavapipe. The video joins 49 cropped screenshots requested
at 24 Hz. The last viewer tick wraps to the identical starting pose.
These captures establish appearance at sampled times, not frame rate.

The [per-frame comparison](../../assets/source/dunlin-b7/frame-error.csv)
compares all 55,146 native vertices with the Blender cage transformed
into Genos world space. Maximum difference at the authored ticks was
0.000494 mm or less. The [native checks](../../assets/source/dunlin-b7/native-checks.csv)
also sample the saved file through Mesh::sample_clip at 48 Hz including
both endpoints. Across 97 samples the eye regions had zero intersecting
nonadjacent face pairs. The 184 margin positions cleared the globes by
0.089–0.298 mm. The minimum occurred at 37/48 s during the transition
between vertical targets. Nine closed samples from 64/48 to 72/48 s
showed zero visible globe hits on each 104 × 160 frontal grid centred
on the moving globe. Blank CSV cells mean no exposure test at that time.

In Blender the embedded test covers 49 frames at two subdivision
levels. No eye-region intersections appeared. All five closed frames
hid both globes in head space and along the frontal camera direction.
The subdivided gap was 0.319–0.489 mm. Neither test proves clearance
between all samples or from arbitrary views.

## Repeat from the engine root

Open the native file and select GazeBlinkTurn in the mesh viewer.

```sh
target/release/genos-editor --viewer-gpu --drive '{"do":"open_file","path":"assets/built/dunlin-b7/B7.gmesh"}'
```

For a repeatable capture request editor.viewer with
`do=viewer_view`, `clip=GazeBlinkTurn`, `play=false`, `time=(frame-1)/24`,
target [0,1.675,0.065], distance 0.315, yaw and pitch zero. Confirm
the texture loaded before taking the screenshot.

```sh
set -eo pipefail
tools/mesh/test-edge-strain.sh
dir=assets/built/dunlin-b7
tools/mesh/edge-strain.sh "$dir/head.json" "$dir/closed.json" --part face --min .49 --max 1.56
tools/mesh/globe-fit.sh "$dir/head.json" eye_l 31.5 1684 98.05 12.3
tools/mesh/globe-fit.sh "$dir/head.json" eye_r -31.5 1684 98.05 12.3
tools/mesh/eye-span.sh "$dir/head.json" eye_l 31.5 1684 --columns -6,6 --step 0.2
tools/mesh/eye-span.sh "$dir/head.json" eye_r -31.5 1684 --columns 6,-6 --step 0.2
tools/mesh/aperture.sh "$dir/head.json" assets/source/dunlin-b3/samples.json | jq -e '.ok'
blender -b assets/source/dunlin-b7/B7.blend --python-exit-code 1 --python-text 'Check eyes.py'
```

## Remaining faults

1. **High, gaze range.** The clearance margin is small during transitions.
   Test arbitrary pitch, turn and blink combinations before generalising
   the keyed poses to a controller.
2. **Medium, likeness.** The eye still looks narrow beside the portrait.
   The inner corner is softer but lacks the reference's distinct tear
   duct. The outer socket measurement barely changed.
3. **Medium, materials.** Genos shows bright lids and dotted shading
   artefacts around the nose and temple. Check material response in the
   intended game lighting before matching it to the studio view.

## Session retro

The first corner patch left 60 loose vertices. Reusing them and
redistributing the patch removed five slivers. The cage closed while
55 rays per eye still saw the subdivided globe. Rolling the outer
margin fixed that leak. One strain command now identifies both extreme
edges without building a custom comparison for each pair of poses.
