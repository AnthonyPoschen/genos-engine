# H0 and H1 | Neutral head and animation diagnosis

H1 is an editable neutral head study. Keep the original characters in use.
The soldier has the more complete facial system. Dunlin supplies the paired
portrait that makes a likeness comparison possible.

## Visual study

I decoded both silent 60 fps video streams. I measured the mean absolute
difference between consecutive 144 × 80 grayscale frames. I inspected
overview frames, then selected runs of eight consecutive frames starting
at each time below. The scan covered 366,124 frames. The visual review
covered selected sequences only. A large difference can be a camera move.

| On Mars 3D lesson | Frames decoded | Starts of visually inspected runs | What carried over |
|---|---:|---|---|
| [Head blockout](https://www.youtube.com/watch?v=z68TUMK4dY8) | 204,515 | 21:00, 24:00, 25:55, 27:10, 32:55, 39:10, 40:55, 49:20 | Set the eye in the volume first. Expand a small ring into a facial patch. Inspect the side gap before joining the skull. |
| [Facial features](https://www.youtube.com/watch?v=gMY1EMLLaTQ) | 161,609 | 02:55, 09:10, 15:30, 19:20, 25:10, 29:50, 32:20, 33:05, 38:35, 39:20, 42:10 | Check rim depth in profile, separate the mouth edges and fit the ear boundary to a cut in the head. |

The stylised proportions do not transfer to this subject. I built horizontal
sections for the skull, jaw and throat, left openings for five patches,
and joined the eye, mouth and ear rings to those boundaries. The crown
and neck use grid caps. The sockets surround separate globes. The lips
turn into a closed pocket. The angle optimisation penalised narrow
triangles, opposing normals and globe intrusion while limiting movement.
These are implementation choices for this study.

## H0 and H1 evidence

Genos baseline f90161ec, Assault Element baseline 20434612. Compare
uncovered geometry at the same orthographic scale. Use full faces above
145 mm below the eye line. Select Dunlin face, ears and eyes, soldier
body, eyes and oral parts, and all H1 parts. Exclude hair and clothing.
The inventories differ, especially inside the mouth. Slivers count faces
with a triangle angle under 10°. All three crops had zero folds over 160°.

| Region | Faces | Slivers | Minimum angle | Profile mean absolute error |
|---|---:|---:|---:|---:|
| Dunlin H0 | 43,242 triangles | 133 | 6.69° | 5.54 mm |
| Soldier H0 | 34,923 quads | 265 | 3.73° | Different identity |
| H1 | 10,224 quads | 0 | 11.92° | 0.67 mm |

The complete H1 cage has 11,338 vertices and 11,332 quads. Native check
passed with 22,664 triangles, no boundary or non-manifold edges, loose
vertices, inconsistent winding or degenerates. The preview uses subdivision.
No production UVs, skin materials, hair, teeth, tongue, weights or rig are
included. The neck ends in a temporary cap.

### Reproduce the measurements

The [portrait](../../assets/source/dunlin/portrait.png) front eye centre
is (385, 393). The side registration uses (980, 385) at depth zero,
eye height 1684 mm and 3.32 pixels/mm. For Y from 1569 to 1729 mm at
5 mm intervals, sample row round(385 − 3.32 × (Y − 1684)). Find the
rightmost pixel where red minus blue exceeds 19 or green is below 135.
Subtract 980 from the column, divide by 3.32 and round to 0.1 mm.
This segmentation is specific to the light background. The rows guided
the modelling. They measure fit on the reference used, with no independent
validation of identity or depth. The largest final error is near the lip.
As a second check, I offset the rows by 2.5 mm and sampled 32 heights
on the same portrait. Dunlin measured 5.50 mm. H1 at subdivision level
two measured 0.79 mm.

```sh
head=assets/built/humanoid-h1/head.json
ref=assets/source/humanoid-h1/profile.json
tools/mesh/profile-error.sh "$head" "$ref" --part skin --limit 1
cargo run -q -p genos-meshkernel --example mesh_do -- "$head" \
  '{"command":"junk_report","all":true,"top":0,"sliver_deg":10,"fold_deg":160}' --no-save --full
```

For Dunlin export the original native document to JSON and use
`--part face` with the same reference. The same 1 mm limit fails.
The local evidence directory is `genos-debug/humanoid-h1/`. It contains
comparison.jpg, registration.png, final.jpg, live.png, head.check,
overlap.log, h0/H0.md, animation/README.md and the reproduction scripts.
Local debug outputs are outside Git.

## Remaining faults, highest priority first

1. **High, motion.** Seven of nine M4 aims on the dressed soldier exceeded
   1.15× neck stretch. Centre aim hit the sight with all joint limits passing.
   Peak skin and collar ratios were 1.225× and 1.178×. All nine clavicle
   checks passed. Isolate weights from spine and neck rotation before changing
   either. The result measures surface strain and does not prove bone
   elongation. The H1 head has no animation.
2. **High, elbow coverage.** All 167 shared clips passed the authored
   limit check. An isolated backward bend of 63.23° passed too. Unsigned
   angles across 18 runtime elbows ranged from 41.50° to 123.65°.
   These samples do not establish hyperextension. Verify signed bend and
   wrist miss with a calibrated hinge after IK.
3. **High, timing.** Both AK reload passes omit the speed predicate.
   Inspect ticks around 110 before and after IK. The [speed diagnostic](../systems/animation.md#check-reported-joint-speed-changes)
   also catches the M4 finger spike. The runtime test run had three passes
   and two failures. No solver behaviour changed.
4. **Medium, face.** The mouth and eyelid boundaries read more clearly
   than Dunlin's. The expression remains rigid. The brow, nose underside
   and mouth corners need finer planes. Test blinks, lip seal, jaw opening
   and cheek compression against the soldier before adopting the cage.
5. **Medium, ear and neck.** The concha looks shallow and the lobe still
   pulls a horizontal crease onto the cheek. Refine the helix and tragus
   separately. Fit the nape and jaw to a moving torso before judging the join.

## Session retro

The first cage had 1,719 sliver faces and eight folds. Changing caps alone
left 515 slivers and twelve folds. Shorter socket and mouth steps plus
local angle correction brought both to zero. That result still hid 209
intersecting face pairs. A later brow edit reintroduced 38. Protecting the
inner wall and checking the surface at levels 0, 1 and 2 gave zero pairs
at all levels, excluding pairs sharing a vertex. A failed native save with
a mismatched document name cost one retry. Match the filename to the open
document. One profile command now measures 33 rows and one log check
reviews 11 bounded speed values, flagging three excesses. One additional
peak had no printed limit.
