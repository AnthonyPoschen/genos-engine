# Dunlin B2 facial anatomy study

[Open the study](../../assets/source/dunlin-b2/CREDITS.md).
Use this as a static sculpt. The original character remains in use.

![Matched views](../../assets/source/dunlin-b2/comparison.jpg)

The middle portrait is a generated interpretation of the original sheet.
I used it to review the oblique view. All measurements use the fixed
[B0 registration](../../assets/source/dunlin-b1/registration.json).
The clay cameras use a 296 mm orthographic field and yaw of 0, 40 and
90 degrees toward screen right. There is no rear portrait. The separate
H0 soldier appears only in the local revisions.jpg under genos-debug/dunlin-b2.

## What changed

I applied two subdivision levels to B1 and shaped the resulting surface.
That increased the mesh from 2,674 to 42,784 quads. The B2 clay preview
adds one smoothing level. This is too dense to treat as a finished cage.

- The upper and lower lid arcs now follow a convex eye volume. The lower
  rim blends into the cheek. The stepped native lid still needs loops
  that follow the margin. No separate eyeball or blink has been tested.
- The cheek turns under the outer socket and into the nasal fold. The
  hollow below the cheekbone looks stronger than in the new portrait.
- I rounded the nose tip into the wings and shaped the underside.
  The base still reads as a horizontal shadow from the front.
- I separated the lip volumes with a contact line and moved the corners
  back. The upper lip looks pinched. The mouth has no opening or cavity.
- The front ear root now flows into the temple. The rear return casts
  a shadow and the lobe has volume. H0 retains a clearer inner ear.
  The tragus, notch and canal remain unresolved.

![Feature comparison](../../assets/source/dunlin-b2/details.jpg)

## Fixed targets

Values in mm use the native meshes. The outline rows give mean absolute
error. The remaining rows give signed errors at individual landmarks.
Positive values indicate a surface too far forward or too wide.

| Measure | H0 Dunlin | B1 | B2 |
|---|---:|---:|---:|
| Front, 26 endpoints | 1.85 | 1.40 | 1.50 |
| Profile, 33 heights | 5.54 | 0.82 | 0.81 |
| Nasal wing depth | +14.07 | +10.32 | +3.57 |
| Nasal wing lateral | +7.44 | +7.79 | +1.62 |
| Mouth corner depth | +3.28 | +3.92 | +0.61 |
| Mouth corner lateral | +5.52 | +3.08 | +0.51 |

The front score regressed against the B1 cage. The B1 subdivided
surface also measured 1.50 mm. The small profile difference is below
the uncertainty of the source. The estimated eye centre moved from
+0.72 to +0.79 mm. The outer socket estimate still misses by 5.16 mm
in depth and 12.36 mm laterally. The jaw ray still meets the cheek.
These samples cannot establish likeness.

![Registered outlines](../../assets/source/dunlin-b2/registration.jpg)

## Recheck the native meshes

```sh
set -e
tools/mesh/test-compare-portrait.sh
tools/mesh/test-profile-error.sh
cargo build --release -p genos-meshkernel --example mesh_do
cargo build -p genos-tools --bin portrait-depth
m=target/release/examples/mesh_do
out=genos-debug/dunlin-b2
mkdir -p "$out"
for v in b1 b2; do
  head=assets/built/dunlin-$v/head.json
  target/debug/portrait-depth "$head" assets/source/dunlin-b1/registration.json \
    --mesh-do "$m" --json > "$out/$v.depth"
  tools/mesh/profile-error.sh "$head" assets/source/dunlin-b1/front.json --view front --part face
  tools/mesh/profile-error.sh "$head" assets/source/humanoid-h1/profile.json --part face
done
tools/mesh/compare-portrait.sh "$out/b1.depth" "$out/b2.depth"
"$m" "$head" '{"command":"check","triangle_budget":100000}' --no-save --full
"$m" "$head" '{"command":"junk_report","all":true,"top":2,"sliver_deg":10,"fold_deg":160}' --no-save --full
```

![Native controls and live render](../../assets/source/dunlin-b2/engine.jpg)

The native document has 85,568 triangles, zero open or non-manifold
edges and consistent winding. Blender BVH checks found zero intersecting
non-adjacent face pairs before and after one subdivision. The flat view
and eye wire still show stepping. Deformation, UVs and materials remain
untested.

## Session retro

- First pass to final, one junk report per pass. Slivers fell from 130
  to zero and folds from four to zero after relaxing the root and rim.
- The old manual comparison required reading two probe outputs and
  matching rows by hand. Two probes plus one comparison now report all
  signed changes and reject wrong main hits. Side hits still need review.
- A front-only check favoured a 1.54 mm wing error while the lateral
  error grew to 12.86 mm. Checking the cheek section exposed the cause.
  Both axes improved against B1 after revising the transition.
- Blending the ear widened the face. Reducing the outward lift brought
  front error from 1.89 to 1.50 mm. Keep the original face selection.
