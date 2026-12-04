# Mesh grading

How an agent's mesh gets graded, which checks are trusted, and the design for an independent vision-model judge. Code: `crates/meshkernel/src/grade/`. Packs: `crates/meshkernel/rubrics/`. Validation: `crates/meshkernel/tests/grade.rs`, snapshot in [mesh-grading-validation.md](mesh-grading-validation.md).

## Why

The kernel's own scores graded the agent's work and drifted from it: `reference_score` and `reference_detail` sat near 0.94 while a head got worse, `surface_quality` passed a banded head, and the landmark detector behind `reference_detail` put a head's eyes 30 mm too high. A score nobody validated is a guess. Every check here must earn trust on a labelled corpus before an agent may act on it.

## Pieces

All generic; nothing in the framework knows what a face is.

| Piece | What it is |
|---|---|
| Region | Parts, a ball, minus excluded parts. Checks run on a region, never on "the mesh". |
| Evaluator | `evaluate(mesh, region, named regions) -> Verdict | Cannot`. `Cannot::Unmet` means the mesh lacks what it measures (n/a, not evidence); `Cannot::Failed` means it could not answer and counts against trust. |
| Check | An evaluator, its parameters, a region name and the fault kinds it claims to detect, plus a trust note. |
| Pack (rubric) | A JSON list of checks for one subject: `legacy`, `surface`, `head`. A face is one pack; a car or a fan gets its own. |
| Corpus | A manifest of entries: a saved kernel doc, a glTF import or a test-built primitive, with named regions and labels (faults present, kinds the region is clean of). |
| Harness | Runs each check on every labelled region whose label speaks to its kinds and prints a confusion table per check and per subject. Trusted = no misses, no false alarms, no "can't say", at least one fault and one control caught. |

Agents reach this through the document commands `grade_packs` and `grade` (`pack`, optional `checks`, `regions`, `only`). The reply carries each check's verdict, its readings and its trust note.

## Evaluators

| Evaluator | Measures | Parameters |
|---|---|---|
| `silhouette` | Outline IoU against a reference view, optionally in a window | reference, min_iou, window |
| `detail` | Gradient NCC and detail ratio inside the outline | reference, min_gradient_ncc, ratio range |
| `surface_quality` | Normal-angle relief against a profile (organic, hard surface) | profile, scale, filter, overrides |
| `attachment` | A part shares faces with its host or sits within a gap | to, max_gap |
| `coverage` | Rays from a part (an eyeball) reach a covering surface above and below, not across the centre | forward, up, reach, min_top, min_bottom, max_centre |
| `edge_loops` | Closed edge rings around a region's centre | axis, min_loops |
| `proportion` | A ratio of two spans between region points (centroid, max, min on an axis) | of, over, min, max, signed |
| `landmarks` | Feature rows from `reference_detail`, against a tolerance | reference, tolerance, min_strength |
| `feature_match` | A region rendered close up from three angles under raking light, compared by gradient-orientation descriptors against a photo crop and the same feature on a known-good scan | references, angles, yaw, zoom, min_score |

## Vision-model judge (design, not built)

Scores measure; they don't see. The judge is an independent vision model that looks at renders the agent did not choose and answers a rubric.

**Inputs.** The harness renders each rubric region the same way `feature_match` does (fixed angles, raking light, grey clay, 384 px), plus the whole subject at yaw 0, 35, 90 and 180, plus the reference images. The agent never picks the views, so it cannot frame a flattering shot.

**Rubric.** One file per subject beside the pack (`rubrics/head.judge.json`). Each item names a region, a fault kind from the same vocabulary the corpus uses, and a yes/no question with an anchor description, for example `{"region": "ear_l", "kind": "ear_shape", "ask": "Does the ear show a helix rim, antihelix and a bowl, rather than a ring or a flat disc?"}`. Answers are yes, no or can't tell, with one sentence of evidence. No 1-10 scales: they don't calibrate.

**Plug-in.** A `judge` evaluator in the same `Evaluator` trait. It renders, calls the model through a configured MCP tool (a `vision.ask` tool on any server: images in, structured answer out) and maps `no` to flagged, `can't tell` to `Cannot::Failed`. Because it is an evaluator, the `grade` command, packs and harness work unchanged, and the judge can be swapped for another model by changing one parameter. No credentials live in the engine; the MCP host provides the model.

**Validation.** The judge is validated exactly like every other check: run its rubric over the same corpus and read the confusion table. A rubric item is trusted only when it passes on both the scan controls and the labelled faults. Items that fail get reworded and rerun; the corpus labels do not get changed to suit the judge. Run it twice with shuffled image order and count disagreement between runs as "can't say".

**Use.** Even a trusted judge item decides keep-or-revert only, like the scores. It doesn't replace the agent's own critique (`skills/mesh-critique`).

## Planned validation set

Trust today rests on heads and primitives. Before any pack is called general, the corpus grows to six subjects, each with references, good controls, labelled faults and its own rubric pack: a full human body, a face only, a sports car, a tree, a small animal (gecko) and a desk fan. A generic check (silhouette, surface relief, attachment, judge) is trusted for general use only when it passes on all six.

## Trust today

From the snapshot run (2026-12-04). Re-run before acting on this table.

| Use | Check | Trust |
|---|---|---|
| Outline matches a reference | `silhouette_front`, `silhouette_side` (outline claims only) | Trusted on synthetic controls; misses everything inside the outline |
| Lids cover an eyeball | `lid_coverage` | Trusted on synthetic; misses the labelled b11 and c3 eyes, where the head shell counts as a lid |
| A part is attached | `lips_attached` | Trusted on synthetic, incl. a hard-surface knob; misses c3's lips |
| Edge loops around an opening | `eye_loops` | Trusted on synthetic only |
| Chin projection | `chin_projection` | Trusted (1 fault, 4 controls) |
| Eye, nose, mouth heights | `eye_line`, `eye_spacing`, `nose_base_line`, `mouth_line` | No labelled faults yet; `mouth_line` false-alarms on b11 |
| Surface relief | `relief_organic`, `relief_organic_slow` | Not trusted: real scans' pores and scan noise flag as faults; the dented block passes |
| Hard-surface relief | `relief_hard_surface*` | Not trusted: flags almost nothing |
| Features look like features | `eye_match`, `nose_match`, `mouth_match` | Not trusted: false alarms on the Grab3D scan's eyes and nose |
| Landmark rows | `landmarks` / `reference_detail` landmarks | **Untrusted**: errors up to 0.6 figure heights on the Lee Perry-Smith scan, and it found Grab3D's hairline as its eyes |
| Whole-head quality | `*_as_quality` (old scores read as quality) | Never trusted: silhouette passed the h2 heads at IoU 0.93-0.94; detail has no working controls |
