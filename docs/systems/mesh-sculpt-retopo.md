# Sculpt, then retopology

Characters are authored the way artists author them: a rough blockout, a
dense sculpt shaped with brushes, then clean topology rebuilt over the
sculpt with planned edge flow. Box-modelling a warped primitive with local
patches gave folds, streaks and wedge corners because every feature stacked
a patch on accidental topology; this pipeline separates *form* (the sculpt)
from *topology* (the retopo cage).

## Pipeline

1. **Blockout.** Any coarse closed form: primitives, a previous version of
   the asset, or a gross form warped onto the reference outlines.
2. **Uniform remesh.** `voxel_remesh` turns the blockout into an even,
   watertight surface at a target edge length (about 1.5 mm for a head),
   so brushes behave the same everywhere. Open boundaries are capped first.
3. **Sculpt.** `brush_stroke` applies brushes along a path (draw, clay,
   clay strips, smooth, flatten, inflate, pinch, crease, grab, mask) with
   radius, strength, falloff and x-mirror symmetry; `refine` splits long
   edges under the stroke where more detail is needed. Shape by anatomical
   planes and masses, not by vertices.
4. **Inspect every round.** `render_view` with `shading` clay, matcap or
   curvature; `reference_overlay` puts the photo over the render from a
   region's camera; `reference_compare` gives silhouette overlap and landmark
   offsets as a few numbers.
5. **Guides.** Place guide curves on the sculpt where loops must run: around
   the eyes and mouth, the nasolabial fold, the jawline, part boundaries.
6. **Retopology.** `retopo` builds a field-aligned quad mesh over the sculpt
   at a target face count, following the guides, projected onto the sculpt,
   and reports its poles. `retopo_strip` lays a quad strip along one guide by
   hand when the automatic result needs help in one place.
7. **Gate and continue.** The retopo cage is checked (`junk_report`, the
   pole report, outline numbers, renders) and is what texturing, rigging and
   seams use. The sculpt stays as the source of detail (normal or
   displacement bakes later).

## Data model

- The **sculpt** is a dense mesh document (or a part inside one). It is the
  form; its topology is disposable and is rebuilt whenever it degrades.
- The **retopo** output is a new document written beside the sculpt, naming
  the sculpt document it was projected onto, so it can be re-projected after
  more sculpting. Regions, references, landmarks and the subject travel with
  it.
- **Parts and seams.** Each body part (head, torso, limbs, hands) is
  sculpted and retopologised on its own. A join between parts is a
  structural shared seam ring; retopo keeps it by treating the part
  boundary as a guide loop with a fixed vertex count, and the seam check
  verifies only that link after retopo.

## Commands (shape)

- A stroke is `{kind, path: [points] | start/end with spacing, radius,
  strength | height, falloff, mirror: "x", refine?}`; dabs are spaced along
  the path and snap to the surface or project along a view.
- Remesh is `{edge, parts?, cap}`.
- `retopo` is `{faces | target_faces, edge?, guides?: [[points]],
  guide_vertices?: [[id]], keep_rings?: [seam names], boundary?: true,
  part?, save?, source?}`. The reply reports `faces`, `quad_fraction`,
  `poles` (valence to count), `max_distance`, `mean_edge`, `singularities`,
  `boundary_loops`, `manifold`, `consistent`, `kept_rings`, `guide_fit`.
- `retopo_strip` is `{guide | vertices, segments, width, rows?, closed?,
  part?, save?}`.

## Networking

Retopo is a local mesh edit. The new mesh is not a replicated component.

- Replicated state: none. The result is a new part or a new document on the editing client.
- Authority: the editing client.
- Prediction / rollback: none.
- Determinism: ordered vertex ids, no random numbers; the same mesh and the same arguments produce the same output.
- Headless server: the command runs on the mesh alone. It does not use a GPU.

## Field and extraction

The orientation and position fields follow Jakob, Tarini, Panozzo and
Sorkine-Hornung, "Instant Field-Aligned Meshes" (2015): a 4-RoSy direction
smoothed coarse to fine, hard-locked to guides, boundaries and seam rings,
and a 4-PoSy phase at the target edge length. Extraction departs from that
paper's global mixed-integer lattice. When the source spacing is within
about 2.5 of the target, the source polygons are kept and a closed guide is
seated on one existing vertex ring so the ring becomes the guide loop. A
finer sculpt is resampled by seeds spaced near the target edge, linked along
the orientation, with faces traced from that graph. The result is projected
back onto the source and relaxed tangentially. Pins and `keep_rings` stay
put.

## Evaluation

Opt-in and region-scoped. Numbers never stand in for looking: each round
pairs the compare numbers with a clay, curvature and overlay render from
front, side and 3/4. Gates on the retopo cage: 0 folds, poles placed where
the guides meet (not scattered), outline fit no worse than the box-modelled
head (front 4.8 / 10.4 mm, side 2.1 / 3.8 mm at p95 / worst).
