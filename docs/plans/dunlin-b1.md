# Dunlin B0 and B1 portrait study

B0 fixes the cameras. B1 asks whether the large forms resemble Dunlin
before spending time on eyelids, lip returns, ears, skin or animation.
The [editable study](../../assets/source/dunlin-b1/CREDITS.md) is a blockout.
Keep the existing character in use.

## What I looked for before building

I selected demonstrations where I could see an artist change a primary
form or judge it from another angle. I scanned all 93,403 decoded frames
for adjacent image changes at reduced resolution. I visually inspected
overview sheets and short runs of consecutive frames, including the
32-frame runs linked below. This was a sample of the footage.
The links open the original lessons. No frames went into the mesh.

| Lesson and start of close study | Frames scanned | What changed in the blockout |
|---|---:|---|
| [Philippe Faraut, Sculpting a Portrait in Clay](https://www.youtube.com/watch?v=3lXy-G3UVKA&t=45s) | 5,135 | The blade works under a broad mass while the sockets are empty. Establish the brow roof and cheek break before the eyes. |
| [Andrew Joseph Keith, 10 Steps to Portrait Sculpture](https://www.youtube.com/watch?v=Z7KLhtN8KvU&t=251s) | 13,033 | Check the silhouette and the wedge of the cheek from different directions. Look under the jaw before accepting the profile. |
| [Anatomy for Sculptors, Masculine Features](https://www.youtube.com/watch?v=5DZMV1kdXX8&t=217s) | 16,373 | Compare the planar and full heads. Carry the brow back into the temple. Spread the chin beyond the lower lip recess. |
| [Follygon, Sphere to Realistic Face](https://www.youtube.com/watch?v=EdueuMmGZMo&t=78s) | 58,862 | Rotate the rough skull early to check the back of the cranium against the chin. Leave the ear as a tilted mass. |

## B0 registration

Use the original 1536 × 1024 [portrait](../../assets/source/dunlin/portrait.png).
The [registration](../../assets/source/dunlin-b1/registration.json) assumes
orthographic views at 3.32 pixels/mm. Front X is (u − 385)/3.32.
Profile Z is (u − 980)/3.32. Add (eye line − v)/3.32 to 1684 mm for Y.
The front eye line is 393 px and the side is 385 px. The dark centres
of the eyes span about 206.6 px (62.2 mm) and average 389 px in height.
That 4 px discrepancy alone is about 1.2 mm. Treat the scale as an
estimate. The generated views have no measured lens or independent depth.

[Trace confidence](../../assets/source/dunlin-b1/trace.csv) travels with
the targets. Six upper rows estimate scalp under hair, two cross sideburns,
five measure cheeks. Exclude the five lower rows where the neck can
supply the widest point. Preserve the measured left and right offsets
even though the blockout is symmetric. There is no matched rear or
three-quarter portrait. The other soldier is a separate visual benchmark.

![H0 orange and B1 cyan](../../assets/source/dunlin-b1/registration.jpg)

## B1 shape and evidence

Starting with an empty mesh, I drew horizontal cross sections for the
skull, sockets, cheek planes, nose, mouth mass, jaw and neck. I raised
the outer jaw toward the ear, replaced separate ear blanks with connected
patches and redistributed the crown rows. The clay preview uses two
levels of subdivision. H0 Dunlin comes from the original character at
f90161ec. All errors below are in mm. The same targets guided construction,
so these measure fit to the drawing, with no independent test of likeness.

| Probe | H0 Dunlin | B1 control mesh |
|---|---:|---:|
| Mean absolute front border error, 26 endpoints | 1.85 | 1.40 |
| Cheek subset, 10 endpoints | 1.50 | 0.51 |
| Mean absolute profile error, 33 heights | 5.54 | 0.82 |
| Nine front midline rays, mean absolute depth error | 5.28 | 0.47 |
| Nasal wing, signed depth | +14.07 | +10.32 |
| Mouth corner, signed depth | +3.28 | +3.92 |

The subdivided face measured 1.50 front and 0.79 side using descendants
of the same face polygons. A 50% vertex weight threshold included part
of the ear transition and gave 1.95 front. Keep the region fixed.
The oblique check caught a ridge that continued around the neck.
I let the jaw fade into the neck even though the profile score worsened.

![Before and after relaxing the nape](../../assets/source/dunlin-b1/revision.jpg)

**Still open.** H0 has a more readable face. B1 has a closer rear skull
and chin silhouette but an overly straight brow shadow, soft cheek planes
and a pinched nasal base. The ears read as discs. The mouth corner got
worse. Check the nasal wing and lip corner in section before adding
anatomy. The estimated jaw ray struck the cheek about 40 mm forward
of the target. Carving that distance out of the face would damage it.
A different head and a withheld angle are needed to test transfer.

![Genos front, side, rear, low, wire, flat, curvature, ear, socket and live views](../../assets/source/dunlin-b1/native.jpg)

## Recheck

```sh
head=assets/built/dunlin-b1/head.json
src=assets/source/dunlin-b1
tools/mesh/test-profile-error.sh
tools/mesh/profile-error.sh "$head" "$src/front.json" --view front --part face
tools/mesh/profile-error.sh "$head" assets/source/humanoid-h1/profile.json --part face
cargo build --release -p genos-meshkernel --example mesh_do
m=target/release/examples/mesh_do
"$m" "$head" '{"command":"check","triangle_budget":10000}' --no-save --full
"$m" "$head" '{"command":"junk_report","all":true,"top":2,"sliver_deg":10,"fold_deg":160}' --no-save --full
cargo run -q -p genos-tools --bin portrait-depth -- "$head" "$src/registration.json" --mesh-do "$m" --json
```

Native checks found 2,674 quads, no open or non-manifold edges,
inconsistent winding, degenerates, folds or slivers. Blender BVH checks
excluding pairs sharing a vertex found zero intersections at subdivision
levels 0, 1 and 2. No UV, deformation or finished ear claim follows.
Local comparison sheets including the separate Assault Element character
are in genos-debug/dunlin-b1/{comparison,angles}.jpg.

## Session retro

- The instruction to hide equipment needed an explicit hit check. H0's
  forehead hit the cover at +11.27 mm. Bare skin gave −2.63 mm.
  One wasted batch. Inspect the isolated parts before the first batch.
- Side profile alone missed the nape ridge. Keep the labelled oblique
  pair even when the number improves. The early 0.71 became 0.82 mm.
- The profile tool now measures both borders in one invocation for all
  13 rows. Previously it had no front mode. A front-only width change
  leaves the side score unchanged. The synthetic test catches it.
- Crown and ear revisions took the connected mesh from 21 slivers to
  two at the ear root and then zero with the same one-call report.
