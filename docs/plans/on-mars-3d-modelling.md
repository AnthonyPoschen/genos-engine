# Study On Mars 3D’s modelling workflow in Genos

**First experiment.** Model a front fender for an original 4×4. Cut a recessed vent into the curved panel. Can another agent widen the vent without breaking the wheel arch or leaving a dent in the reflection?

Aunmar Mohammed [reports 8 rounds of review](https://x.com/OnMars3D/status/2137024936795627666) with Claude on a 4×4. His [workflow overview](https://www.youtube.com/watch?v=p5N5oikFWE8) gives us the study order. The public descriptions and chapter lists establish the topics. The exercises and acceptance tests below are Genos proposals. The post does not specify what he reviewed in each round.

The [first trial](on-mars-3d-revolver.md) used a revolver grip in place of the fender. It includes a replayable bevel failure and a comparison of 5 grip meshes.

## 1. Study the decisions

Watch the overview through the [case studies at 3:52](https://www.youtube.com/watch?v=p5N5oikFWE8&t=232s). Then revisit each chapter with the fender brief. For each decision, record the timestamp, visible cue, alternative, edit and result. Mark any inferred reason as a hypothesis. Sketch the relevant edges before and after the edit.

| Chapter | Question for the artist | Evidence to keep in Genos |
|---|---|---|
| [0:52 · Reference](https://www.youtube.com/watch?v=p5N5oikFWE8&t=52s) | Which views constrain the shape? | Follow [mesh references](../../skills/mesh-references/SKILL.md). Align front and side views by wheel center and diameter. Reserve an oblique view for review. |
| [1:10 · Context](https://www.youtube.com/watch?v=p5N5oikFWE8&t=70s) | What will the player see? | Specify the closest camera, screen size, triangle budget and required edits. Distinguish the editable cage from the game mesh. |
| [1:47 · Forms](https://www.youtube.com/watch?v=p5N5oikFWE8&t=107s) | What must read first? | Mark the fender volume and arch as primary, the flare and vent as secondary, and the fasteners as tertiary. |
| [2:07 · Blockout](https://www.youtube.com/watch?v=p5N5oikFWE8&t=127s) | Does the shape work without detail? | Save a plain shaded view and silhouette overlays. Fix the arch and panel crown before cutting the vent. |
| [2:35 · Topology](https://www.youtube.com/watch?v=p5N5oikFWE8&t=155s) | Where must loops continue or end? | Trace the vent rim, support loops and poles on the cage. Compare the subdivided highlight with the uncut panel. |
| [2:51 · Detail](https://www.youtube.com/watch?v=p5N5oikFWE8&t=171s) | Which details need connected geometry? | Compare a separate fastener with a baked detail at the target camera. Record the visible difference and triangle cost. |
| [3:19 · Polish and look development](https://www.youtube.com/watch?v=p5N5oikFWE8&t=199s) | What survives the final material? | Inspect the same views with neutral gloss and the game material. Check the triangulated result for new shading faults. |

## 2. Practice one decision at a time

Use the chapter links to study the demonstration before each trial. Start each pair from the same checkpoint.

| Lesson | Trial | What would disprove the proposed technique? |
|---|---|---|
| [Local topology, 0:37](https://www.youtube.com/watch?v=rwW6HpOcAuw&t=37s) and [support edges, 13:32](https://www.youtube.com/watch?v=rwW6HpOcAuw&t=812s) | Compare loops across the whole fender with loops confined to the vent. Try 2 support distances with `select_loop_cut`. | Local loops pinch the panel or change the intended corner radius. |
| [Triangles, 19:40 and loop connections, 20:10](https://www.youtube.com/watch?v=4-mPIVSBt9g&t=1180s) | Compare a termination on a flat area with a continuous loop through the arch. Widen the opening by 20% in both versions. | The cheaper layout breaks the next edit or produces a crease after subdivision. |
| [Corners, 11:22](https://www.youtube.com/watch?v=70hefEEuejw&t=682s) and [vent, 17:19](https://www.youtube.com/watch?v=70hefEEuejw&t=1039s) | Compare a beveled corner with a rim built from matching rings and `loop_bridge`. | The highlight changes width abruptly around the corner. |
| [Repair edge flow, 13:56](https://www.youtube.com/watch?v=bQqr8ImjScU&t=836s) and [rebuild, 17:58](https://www.youtube.com/watch?v=bQqr8ImjScU&t=1078s) | Introduce a visible ripple. Compare `select_slide` with a local rebuild. | The repair hides the ripple from only one angle or flattens the crown. |

## 3. Measure what the review adds

1. Run the current skills first in a fresh session. Save the brief, reference set, revision, model, time limit and review budget.
2. Repeat with only the proposed guidance changed. Use the same inputs and limits. Log human corrections separately from agent decisions.
3. At each [checkpoint](../../skills/mesh-hill-climb/SKILL.md), name one fault and predict the effect of one edit. Save the command, affected IDs, measurements and matched images. Keep or revert the edit. Stop when the checks pass or the budget expires.
4. Give a reviewer unlabeled pairs of cage, shaded and game views. Ask them to locate defects before they see the numbers. Record ties and regressions.
5. Repeat the winning approach on an unseen curved enclosure with a different opening. Give the next agent only the brief and revised skill.

| Claim | Check |
|---|---|
| The form holds. | Compare aligned silhouette errors by region. Require no new error outside the edit region and no visible dent in the reserved view. |
| The surface holds. | Inspect a moving highlight across the corner. Compare [pole locations](../../crates/meshkernel/src/poles.rs) and [surface quality](../../crates/meshkernel/src/surface_quality.rs) in the same region. Exclude only declared design creases. A visible ripple fails even if both reports pass. |
| The mesh remains editable. | Repeat the 20% width edit without rebuilding the panel. Check the rim continuity, arch clearance and surrounding highlight again. |
| The game mesh works. | Run [genos-meshcheck](../systems/mesh-checks.md) on the workbench project with the agreed triangle budget. Require a closed panel with no topology failures. Verify UV coverage separately because a blockout can pass without UVs. |

Use the [engine entry point](../../skills/genos-engine/SKILL.md) before asset work. Run all [art gates](../../skills/mesh-critique/GATES.md) before declaring a stage complete. Finish with the [session retro](../../skills/session-retro/SKILL.md).

## 4. Turn repeatable results into changes

Record each failure in the [skill-gap ledger](../systems/mesh-skill-gaps.md). Check [tool coverage](../systems/mesh-tool-coverage.md) and reproduce the failure with the current commands.

- **Missed decision.** If existing commands work, add the cue, edit, counterexample and verification to [mesh editing](../../skills/mesh-editing/SKILL.md). Put reference choices in the reference skill.
- **Missed defect.** If the reviewer finds a ripple that the reports miss, save the clean and damaged panels. Test whether the current probe can distinguish them without flagging the intentional rim. Add a critique check only after it passes both controls.
- **Missing or rigid operation.** If both assets need the same manual repair, reduce it to a small fixture. Specify the selection, protected edges, expected result and refusal case. For example, test whether loop spacing can change while the outer ring stays fixed.
- **Incorrect operation.** If an existing command violates its contract, write a failing regression test first. Fix that command and rerun the original edit.

For a kernel change, extend [debug/mesh-kernel](../../debug/mesh-kernel/README.md) with deterministic replay of the fixture. Expose affected IDs, parameters, before and after values, and the reason for refusal. Verify undo and unchanged geometry on refusal. Follow the [agent rubric](../agent-rubric.md).

**Adoption decision.** Keep a pattern when both assets pass the checks and the blinded review finds the target fault reduced without a new defect. Record time, command count and review rounds alongside quality. If both versions pass equally well, prefer the simpler workflow. If neither passes, retain the failing example and revise the hypothesis.

**Next milestone.** Assemble a front quarter of the 4×4. Study [wheel repetition at 4:31](https://www.youtube.com/watch?v=y2IBB7aprfw&t=271s) and [fender details at 13:48](https://www.youtube.com/watch?v=2njmoOswJEk&t=828s). Check the tire seam, wheel clearance, panel gaps and detail scale together before attempting a whole vehicle.
