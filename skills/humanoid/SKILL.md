---
name: humanoid
description: Load before you build, rig, weight, or animate a humanoid character (a head, two arms with hands, two legs) in genos-engine. Routes to MESH.md (proportions, anatomy, joint topology, the bare-body gate), HEAD.md (facial likeness, front and profile depth measurements, removable hair), RIG.md (the standard skeleton, finger bones, sockets, weighting) and ANIMATION.md (cycles, phase markers, 8-direction locomotion, layers, aim offsets, hand poses, foot curves). Not for props, vehicles, creatures, or hard-surface meshes; those use mesh-editing alone.
---

# Humanoid characters

A humanoid is common enough to have its own rules. The generic mesh skills (`mesh-editing`, `mesh-critique`, `mesh-hill-climb`, `mesh-references`) apply to every mesh. This skill adds what is true only of humanoids. Load it with them, not instead of them.

## Read the file for the step

| Step | Read |
|---|---|
| Blocking out, sculpting, or retopologizing a human body, head, hands, or feet | [MESH.md](MESH.md) |
| Sculpting a face from photos or a turnaround, checking depth and likeness, fitting hair over a shaved scalp | [HEAD.md](HEAD.md) |
| Adding bones, finger bones, twist bones, sockets, or weights; moving a rig to a shared `.skeleton` | [RIG.md](RIG.md) |
| Clumped polygons, a hip ridge, stretch or twist in a clip | [Heat maps and silhouette checks](RIG.md#catch-compression-in-motion) |
| Elbow or knee pinching, gaps, bulging or twisting in motion | [Hinge solve](ANIMATION.md#keep-roll-out-of-the-hinge) and [skin contact](RIG.md#measure-the-inside-of-a-closing-joint) |
| Impossible poses or a grip that twists too far | [Calibrate joint limits](RIG.md#calibrate-the-joint-frame) and [release and regrip](ANIMATION.md#release-and-regrip-a-moving-object) |
| Making or editing clips: cycles, strafes, upper-body actions, aim poses, hand poses, turn in place | [ANIMATION.md](ANIMATION.md) |
| Making an option hide part of the body (boots, gloves, a helmet) or reshape it (`ear_tuck`, `cuff_tight`), fitting gear to each top (`fit_to_layer`), surface sockets on gear | [SLOTS.md](SLOTS.md) |

Put the character in its family folder (`assets/characters/<name>/`) and shared clothing and kit in their libraries (`assets/clothing/<name>/`, `assets/kit/<name>/`), each with a manifest; clothing provides `humanoid_body` with its `body`. Check `genos-assets catalogue` and [LAYOUT.md](../genos-engine/LAYOUT.md) for compatible assets. For a body requested from scratch, build a fresh cage from the subject's references. Share the modeling tools, bone names and motion conventions. Keep example bodies and head templates out of the geometry pipeline.

Each step ends with the stage gates in [mesh-critique/GATES.md](../mesh-critique/GATES.md). A numeric gate alone is not enough: on the first soldier rebuild every number passed while the face band, the high elbow, the flat ears and the hovering kit were plain in the renders.

Read the earlier steps' files once before a later step: a rig on a body that fails the bare-body gate, or a clip on a rig that breaks the standard names, costs more to fix than to avoid.

## Choose the character type

For a **fixed outfit**, build the visible surfaces. Check each continuous
surface separately. Include the face, each glove and the full trouser join.
Inspect openings, joins and contact from underneath and in profile.
A boot with separate laces and tread is an assembly. Check its shell
separately where possible. A static model has no pose evidence.

For a **removable outfit** or a **bare body**, follow the order below.
A fixed outfit cannot replace the skin that a player can uncover.

1. **Body** ([MESH.md](MESH.md)). Pass the bare-body gate before any clothing, bone, or clip.
2. **Rig** ([RIG.md](RIG.md)). Use the standard skeleton names and hierarchy, so the shared masks, hand poses and IK chains work with no extra data.
3. **Weights** ([RIG.md](RIG.md)). Joint loops first, then `auto_weights`, then the hand and twist rules.
4. **Test the uncovered rig** with the [soft-body review](../mesh-critique/GATES.md#soft-bodies-in-motion).
   Run the existing clips and independent poses. If there are no clips
   yet, drive representative bends and contacts on a temporary copy.
5. **Clothing and kit** (`mesh-editing`, "Clothing layers, rig and clips"). Repeat the review across layers.
6. **Clips** ([ANIMATION.md](ANIMATION.md)). Keep shared clips in the skeleton's `.clips` set and character-specific clips in the character document. Recheck every affected body.

## Build mode and virtualized geometry

- **Skinned characters (`--mode cage`):** Deforming bodies, heads, and skinned clothing stay on discrete LODs and the cage workflow (`genos-mesh-build --mode cage`) through Phase 5. They graduate to GPU-skinned cluster DAGs in Phase 6 once pose-expanded cluster bounds and border-weight preservation are certified.
- **Rigid kit and gear attachments (`--mode virtual`):** Non-deforming socketed gear (helmets, optics, rigid plates, hard pouches, weapons) builds with the default `genos-mesh-build --mode virtual`. Keep source detail, decoupled simple collision, and pass `genos-meshcheck --nanite --asset-role hero` (or `prop`).

## What the engine does with a humanoid

The engine repository's plan is `docs/systems/animation/plan.md`. Each frame: directional locomotion, warping, upper-body layers through a mask, an aim offset, hand poses, then IK for the off hand and the feet. Data that follows this skill plugs into each stage; data that does not needs per-character fixes.

## End the session

Run `session-retro`. When a humanoid session teaches something, record it in the retro; in the engine repository, change the file here in the same pull request.
