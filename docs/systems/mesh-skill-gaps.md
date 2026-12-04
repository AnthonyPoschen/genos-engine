# Mesh skill-gap ledger

One entry per modelling technique: how well the agent and its tools do it
today, what is known to be missing, which numbers judge it, and what to try
next. Treat each technique as a separate skill with known gaps. A stage is
time-boxed: when its gate passes, move to the next stage even if the result
diverges slightly from the reference. The reference is a guide, not a 100%
target, unless a task says so.

Gap classes used in retros: (a) tool too rigid, (b) tool missing, (c) right
tool missed, (d) tool not doing what it claims.

## Blockout and outline fitting

- **Level:** working. `conform_warp` (biharmonic) takes a head blockout to
  outline p95 of about 3.5 mm front and 4.6 mm side, with no row banding.
- **Gate:** `outline_deviation` p95 under about 6 to 8 mm in each view, no
  glaring wrong mass, and face ripple (`ripple_report`, face box) with no
  banding pattern. Read its heat map: red on the midline features (brow, nose,
  lips) is form, not ripple; full-width horizontal stripes are banding.
- **Metrics:** outline p95 and max per view, ranked spans, face ripple at 4,
  8, 16 and 32 mm, ring roughness.
- **Known gaps:**
  - The per-round ripple guard counts the features the fit adds as ripple. On
    a featureless blockout, use a loose `ripple_tolerance` and judge with the
    heat map. (a)
  - The base UV sphere carries a jaw-taper kink and pole density into every
    fit. A quad-sphere or cube-sphere base may help; it has not been measured. (b)
  - Silhouette gaps with no mesh edge within reach (a neck that is too short)
    are skipped, not grown. Extrude first. (b)
  - Superseded: the per-slice row map with landmark feature windows. Row maps
    band along UV-sphere rows by construction, and it was deleted.
- **Try next:** cotangent weights instead of inverse edge length; a ripple
  guard that compares against a smoothed copy of the round's own target
  rather than the round's start.

## Neck and nape

- **Level:** weak. The neck stub is a tilted, partly open wedge from an
  earlier extrude. The warp reduced neck-back to about 7 mm and nape to
  about 11 mm, but the shape is still wrong.
- **Gate:** nape and neck-back spans under 4 mm, and a closed tube in cross
  section.
- **Try next:** delete the stub and extrude a fresh ring from the skull-base
  loop. Hand moves on the existing stub failed. (a)

## Face loops: eye and mouth sockets

- **Level:** not started on hd2.
- **Gate:** a ring of loops round each eye and the mouth, landing on the
  front-photo landmarks (eye corners, mouth corners) within about 3 mm.
- **Try next:** cut the loops with the knife or loop tools at the landmark
  pixels, then `conform_warp` with pins on the ring vertices.

## Eyelids and eyeball

- **Level:** not started. The plan is a seated sphere as the eyeball, with
  lids built over it from the socket ring.
- **Gate:** the lid margin sits on the eyeball with no gap or intersection
  from the front and side views.

## Nose, lips and ears (feature modelling)

- **Level:** blocks only. The ears are boxes, and the nose and lips are the
  warp's bumps.
- **Gate:** each feature's outline spans under 4 mm, plus a three-quarter
  render that reads as the feature.
- **Known gaps:** no tool shapes an ear beyond a block; the
  feature-modelling skill notes are thin. (b)

## Sculpting

- **Level:** brushes exist (smooth, inflate, crease, move) but are not yet
  used on hd2.
- **Gate:** form detail at 4 to 8 mm without raising the ripple index outside
  the sculpted region.
