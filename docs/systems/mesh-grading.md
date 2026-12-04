# Mesh grading

How an agent's mesh gets graded, which checks are trusted, and how a check earns trust. Code: `crates/meshkernel/src/grade/`. Packs: `crates/meshkernel/rubrics/`. Validation: `crates/meshkernel/tests/{grade,mutate,details,profile,drawing,lines,form}.rs`, snapshot in [mesh-grading-validation.md](mesh-grading-validation.md).

## Why

The kernel's own scores graded the agent's work and drifted from it: `reference_score` and `reference_detail` sat near 0.94 while a head got worse, `surface_quality` passed a banded head, and the old grading called lips, eyes and brows "partly met" when they bore no resemblance to the reference. A score nobody validated is a guess. Every check here must earn trust on labelled controls and faults before an agent may act on it.

## The workflow it serves

The reference is 2D concept art: front, side and three-quarter views or a turnaround. It is inspiration, not a template. So grading is:

1. **Coarse proportions and gross form** from the drawing (where the eyes, nose base and mouth sit, chin projection, and each region's outline: overlap plus width, height and thickness ratios) with loose tolerance. No tight pixel IoU.
2. **A per-region detail checklist** derived from the drawing: each detail must be present and read right. For a face: brow ridge and arch, lid crease and almond, cupid's bow, philtrum, ear helix, antihelix and lobe, nostril wings. For hard surface: panel seams, rivets, bevels, greebles, checked on isolated close-ups. Detail ticks count only when that region's gross-form criterion (`outline_fit`) passes.
3. **Structure**: parts attached, lids covering eyeballs, edge loops around openings.

Drawings carry guide lines, dimension marks and text (Fairbanks-style sheets); anything read from a drawing must ignore or mask them.

## Pieces

All generic; nothing in the framework knows what a face is. A face is one rubric pack.

| Piece | What it is |
|---|---|
| Region | Parts, a ball, minus excluded parts; optionally a view and a traced reference outline for form checks. Checks run on a region, never on "the mesh". |
| Evaluator | `evaluate(mesh, region, named regions) -> Verdict | Cannot`. `Cannot::Unmet` means the mesh lacks what it measures (n/a, not evidence); `Cannot::Failed` means it could not answer and counts against trust. |
| Check | An evaluator, its parameters, a region name and the fault kinds it claims to detect, plus a trust note. |
| Pack (rubric) | A JSON list of checks for one subject: `legacy`, `surface`, `head`. A car or a fan gets its own. |
| Corpus | A manifest of entries: a saved kernel doc or a test-built shape, with named regions and labels (faults present, kinds the region is clean of). Only our own sessions and synthetic shapes; no third-party scans. |
| Harness | Runs each check on every labelled region whose label speaks to its kinds and prints a confusion table per check and per subject. Trusted = no misses, no false alarms, no "can't say", at least one fault and one control caught. |
| Mutation | A content-agnostic fault injected into a region by kernel calls, at a severity (share of the mesh's largest extent; 0 is the control). `Scale` stretches a region along one axis (widen, narrow, thin, thicken). |

Agents reach this through the document commands `grade_packs` and `grade` (`pack`, optional `checks`, `regions`, `only`, `reference`, and `drawing` to fill the reference record from a reference image). The reply carries each check's verdict, its readings, its trust note, and the `reference` record.

A checklist that asks about one region needs its own claim kind (`panel_details_missing`, `face_details_missing`); a shared kind such as `feature_shape` makes the harness ask it about every region labelled with that kind.

## Evaluators

| Evaluator | Measures | Parameters |
|---|---|---|
| `silhouette` | Outline IoU against a reference view, optionally in a window | reference, min_iou, window |
| `detail` | Gradient NCC and detail ratio inside the outline | reference, min_gradient_ncc, ratio range |
| `surface_quality` | Normal-angle relief against a profile; `scale_share` sets the smoothing scale and `ignore_below_share` pre-smooths relief finer than that (pores, grain) | profile, scale, scale_share, ignore_below_share, filter, overrides |
| `details` | The detail checklist (below) | items, fine, coarse, depth, sharp_degrees |
| `attachment` | A part is face-connected to its host (the `to` region, or the largest piece of the mesh it isn't in), or sits within a gap; joining another loose part doesn't count | to, max_gap |
| `coverage` | Rays from an eyeball toward the viewer and up/down reach a covering surface above and below, not across the centre | forward, up, reach, min_top, min_bottom, max_centre |
| `edge_loops` | Closed edge rings around a region's centre | axis, min_loops |
| `proportion` | A ratio of two spans between region points (centroid, max, min on an axis), against a range or a target from the reference | of, over, min, max, signed, target, tolerance, reference_key |
| `profile` | Landmarks along the midline profile (peaks forward, valleys back), as shares of crown to main peak, against expected ones | up, forward, rows, smooth, reach, min_prominence, expect [{name, kind, target, tolerance, reference_key}] |
| `outline_fit` | Overlap (IoU) of a region's silhouette against a traced reference outline in one view, plus width, height and thickness ratios (mesh over reference). Opt-in: not applicable without an outline. Faces from the region, or a lasso of the outline. | outline, yaw, pitch, center, radius, grid, min_iou, max_ratio_off, faces |

Dropped: the image `landmarks` evaluator of `reference_detail` (it put eyes on hairlines and missed rows by over half a figure height; `profile` and `grade::drawing` replace it) and `feature_match` (photo-crop descriptor matching; false alarms on good features). The 3D scan controls and the glTF importer that fed them are gone too: the reference is concept art, and the controls are our own meshes.

## The reference record

Grading is fidelity to the reference the mesh was built against, so a measured check takes its target from that reference, not from a canon. Each subject carries a reference record: numbers measured off its drawings, by key. A check with `reference_key` reads its `target` from the record (`proportion` directly, `profile` per expected landmark); the value written in the pack is only the fallback (Fairbanks for the head pack). Corpus entries carry the record as `reference`. The `grade` command takes it as `reference`, or fills it from `drawing` (a path, `{png, crop, facing_right}`, or `{reference}` naming an image already on the mesh); an explicit `reference` overrides keys the drawing also produced. `drawing` alone is enough: the reply then carries the record, with no checks run.

The record is filled from the drawing (`grade::drawing`, also via `grade`'s `drawing`):

1. Ink on long straight horizontal or vertical runs (15% of the height) goes: guide and dimension lines.
2. Each remaining stroke goes if it is small (under 6% of the height across: lettering, arrowheads), dead straight (a dimension line broken by its numbers), or mostly short straight runs (a dimension mark with its ticks).
3. The front profile is traced row by row from its most forward point, each row taking the ink nearest the row before; the crown is the highest ink within half the width behind the face.
4. Landmarks along it come from the same extrema code as the mesh's midline profile, as shares of crown to the main peak, and `record()` keys them by place: `profile.peak.0` is the main peak, `profile.peak.1` the first peak below it, `profile.valley.-1` the first valley above it.

On the Fairbanks sheet the nose tip is found at the right row and the chin at 1.433 of crown-to-nose (Fairbanks' measurements give about 1.45). Guide lines, dimension lines, arrowheads and lettering drawn over a line render of c3 leave its landmarks exactly where they were, and those agree with the mesh's own midline within 0.04.

## Line renders as controls

`Mesh::line_render` draws a mesh as concept art: outline, occluding edges and creases (a bend in the depth slope; the raster's normals are smoothed, so a box's edges come from depth) as black on white. A saved head's line render is a drawing with known faults: read it like a reference, then hold the mesh (or a mutated copy) to the record. Held to its own side drawing, c3 passes, and its nose moved up is caught from 0.01, down from 0.02.

## Detail checklist (`details`)

Each item names a cue, a minimum count and, for lines, a minimum length (share of region size). Relief is band-passed: the mesh smoothed at `fine` minus the mesh smoothed at `coarse` (shares of size), along the normal, with a smoothing margin past the region so its boundary doesn't flatten the curvature. Connected runs deeper than `depth` count; a run within two rings of an opposite run at least twice as strong is a flank of that run and is dropped. `coarse` must be at least about three times the widest detail (default 0.15).

| Cue | Reads as | Examples |
|---|---|---|
| `ridge` | A raised line | Brow ridge, helix rim, weld bead |
| `groove` | A cut line | Lid crease, panel seam, philtrum edge |
| `bump` | A raised spot | Rivet, bolt head, lobe |
| `pit` | A sunk spot | Nostril, screw hole |
| `bevelled` | Sharp edges (dihedral over `sharp_degrees`) carrying a bevel | Machined bracket edges |

An item may also give `max`: the most of that cue the region may show. A plain hard-surface region lists nothing and allows nothing (`hard_surface_clean` in the `surface` pack, run on a region named `panel`), so a dent, lump or band reads as an extra detail; a panel with six rivets says `max: 6`. The checklist is flagged when any item falls short or a cue goes over, and the note says which. Point it at a flat or gently curved region: on a whole small closed block, the coarse smoothing reads the corners as spots. Trusted on the built hard-surface panel (seams, rivets), bracket bevels and an organic ball with brow, crease and nostrils; it catches erased details and stays quiet under fine grain. It doesn't yet judge whether a detail *reads right* (arch shape, almond shape); that is the next step, from drawing contours. When the same region has an `outline_fit` check, a passing checklist is flagged if that form check did not pass: detail ticks do not count while gross form is off.

## Fault injection and dose-response

`src/grade/mutate.rs` applies a fault to a region with kernel calls: shift or grow a feature region, scale it along one axis (widen, narrow, thin, thicken), stroke bands, noise, a dent, erase detail at a scale, flatten, detach (delete the joining faces, then move), delete. Each mutation names the check it should trip and the fault kind; harmless ones (fine grain) list kinds they must not read as. `dose_response` runs a check over severities from 0 and reports the lowest severity it catches, whether the control passes, and whether the harmless ones stay quiet. A check is useful only if it catches its fault at a severity a modeller would care about and passes the control.

## Investigations

- **`lips_attached` missed c3.** The evaluator counted faces shared with *any* other vertex, and c3's upper lip shares 480 faces with its lower lip; the two lips form one floating piece, joined to each other and not to the head. Now a part is attached only when it is face-connected to its host: the `to` region, or by default the largest piece of the mesh it isn't in.
- **Relief checks never caught the injected dent on h2-r5-2.** The dent was 10% of the mesh across. On h2's dense mesh (edges 0.3% of its size) that is a change of form with shallow slopes, and no relief check sees it at any depth or smoothing scale (0.04 to 0.12); a 3%-wide dent is caught from 0.002 (`relief_organic`) and 0.004 (`relief_band`). c3 only caught the wide dent because its crown is coarse (edges 1.7%), where the dent is a few-vertex pit. The relief checks now claim lumps and dents up to about 3% across (their trust note says so), the dose plan injects that size, and broad form is left to silhouettes, profiles and the reference.

## Lid fix

`lid_coverage` cast its rays straight up and down from the eyeball, so any shell above or below counted as a lid. It now casts toward the viewer and tilted up and down. The b11 and c3 eyes, once labelled `lid_missing`, do have lid parts (`lid_l`, `lid_r`) covering the ball top and bottom; they just don't read as lids (a ball-shaped shell with a jagged almond hole, no fold or crease). They are now clean of `lid_missing` and carry `lid_shape`, a detail fault for the checklist, and `lid_coverage` is trusted on the saved sessions.

## Vision-model judge (design, not built)

Scores measure; they don't see. The judge is an independent vision model that looks at renders the agent did not choose and answers the checklist.

**Inputs.** Each checklist region rendered close up at fixed angles (yaw -30, 0, 30 off the region's facing, plus below for jaws and undersides) under raking light, grey clay, 384 px; the whole subject at yaw 0, 35, 90 and 180; and the concept drawings with guide lines masked. The agent never picks the views.

**Rubric.** The same per-region checklist as `details`, one file per subject beside the pack (`rubrics/head.judge.json`). Each item names a region, a fault kind from the corpus vocabulary and a yes/no question with an anchor, for example `{"region": "ear_l", "kind": "ear_shape", "ask": "Does the ear show a helix rim, antihelix and lobe, as in the drawing, rather than a ring or a flat disc?"}`. Answers are yes, no or can't tell, with one sentence of evidence. No 1-10 scales: they don't calibrate. The geometric checklist says a detail is present; the judge says whether it reads like the drawing.

**Plug-in.** A `judge` evaluator in the same `Evaluator` trait. It renders, calls the model through a configured MCP tool (a `vision.ask` tool on any server: images in, structured answer out) and maps `no` to flagged, `can't tell` to `Cannot::Failed`. The `grade` command, packs and harness work unchanged; the model is one parameter. No credentials live in the engine.

**Validation.** Exactly like every other check: the corpus's controls and labelled faults, plus mutation dose-response (erase a detail by degrees; the judge should flip where the geometric checklist does). Items that fail get reworded and rerun; labels don't change to suit the judge. Run twice with shuffled image order and count disagreement as "can't say".

**Use.** Even a trusted item decides keep-or-revert only. It doesn't replace the agent's own critique (`skills/mesh-critique`).

## Planned validation set

Trust today rests on heads, primitives and a hard-surface panel. Before any pack is called general, the corpus grows to six subjects, each with concept references, good controls, labelled and injected faults and its own pack: a full human body, a face only, a sports car, a tree, a small animal (gecko) and a desk fan. A generic check is trusted for general use only when it passes on all six.

## Trust today

From the snapshot run (2026-12-05). Re-run before acting on this table.

| Use | Check | Trust |
|---|---|---|
| Outline matches a reference | `silhouette_front`, `silhouette_side` (outline claims only) | Trusted on synthetic controls; sees nothing inside the outline |
| Details present | `details` checklists | Trusted on built panel, bevel and face-detail controls; catches erased details, quiet under grain |
| Lids cover an eyeball | `lid_coverage` | Trusted (saved sessions and synthetic) |
| A part is attached | `lips_attached` | Trusted: saved heads 5/5 caught and one head control (g5's slot mouth, named `lip_upper` from the mouth region, 121 faces join the host); c3 and b11 lips still float as one piece joined only to each other. Synthetic lip and hard-surface knob detach caught from 0.001 |
| Edge loops around an opening | `eye_loops` | Trusted |
| Chin projection | `chin_projection` | Trusted; chin pushed back caught from 0.06 |
| Mouth height | `mouth_line` | Trusted (target from the reference record, Fairbanks fallback 0.64, tolerance 0.04). b11 is a labelled fault (0.732, 0.09 off the line); c3 is the control (0.657). On c3, mouth down caught from 0.01, up from 0.04 |
| Eye height | `eye_line` | Trusted on saved sessions (target from the reference record, Fairbanks fallback 0.5, tolerance 0.04); eyes down caught from 0.02, up from 0.06 on c3 |
| Fine relief: strokes, lumps, bands | `relief_band`, `relief_band_slow`, `relief_organic*` | Fine relief only (up to about 3% across). Fast pair trusted on saved heads; slow pair misses h2-r7-5's temple bands. Not for hard surfaces (misses block-dented's broad dent, slow pair false-alarms on its control): use `hard_surface_clean`. Dose: bands from 0.002 (synthetic) and 0.004 (saved), small dents from 0.002-0.004 on c3 and h2-r5-2, quiet under grain |
| Side-profile landmarks | `profile` (midline peaks and valleys) | Trusted on a bumped plate: main bump up caught from 0.02, down from 0.04; on c3 against its drawing record, nose up caught from 0.01, down from 0.02 |
| Gross form against a traced outline | `outline_fit` (`mouth_form`, `panel_form`) | Trusted on a mouth-like patch and a hard-surface plate (opt-in: not applicable until the region supplies an outline). Widen and thicken caught from 0.1, narrow and thin from 0.2. Detail ticks on the same region do not count if this check fails |
| Reference record from a drawing | `grade` `drawing`, or `grade::drawing` | Fairbanks chin 1.433 (canon about 1.45); c3 line render with and without guides identical (gap 0.000); c3 mesh to its drawing worst gap 0.040. An agent passes `drawing` to `grade` and gets the record back in the reply |
| Hard-surface flaws | `hard_surface_clean` (a `panel` region), or a checklist with `max` counts | Trusted on built blocks and plates: dents caught from 0.002, lumps from 0.001, bands from 0.0005-0.001, quiet under grain. Replaces `relief_hard_surface*`, which caught nothing |
| Whole-head quality | `*_as_quality` (old scores read as quality) | Never trusted |
