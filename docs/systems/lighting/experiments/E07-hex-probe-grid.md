# E07: Hex-offset (triangular lattice) probe grid

- **Date:** 2026-10-10
- **Result:** parked (Anthony)
- **Commit / patch:** none
- **Source:** Engine chat transcript (positions 33-3359), plus git where a commit is named.

## Idea
Hex-offset (triangular lattice) probe grid

## Motivation
not recorded

## Paper basis
OpenAI preprint, universal optimality of the triangular lattice

## What was implemented
not recorded

## Numbers
Estimate only: about 13% fewer probes for the same quality (not measured).

Numbers context: gi-check scores (error against path-traced references) unless stated; the GPU was the RTX 4070 on zanven-pc where the chat says "on the 4070"; resolution not recorded unless stated.

## Outcome and why
not recorded

## From the Engine chat (Anthony's feedback, reasons, numbers stated)
Anthony (t44u): A/B candidate after v2 is good; park and remind. (t123u): fold into the performance pass with the few-rays work.

From Chief's notes: the OpenAI maths shortlist (/workspace/openai-math-engine-shortlist.md) [date uncertain, ~10-11 Oct] was sent to Engine; Engine adopted the sphere-energy score for probe ray sets and queued the hex-grid experiment. Result still open.

## Lessons / when to revisit
not recorded

## Pixel coverage and angular error, 1 January 2027

[OpenAI family 090](https://github.com/openai/math/blob/main/lean/docs/090.md)
has a formal proof for the planar energy problem. The proof fixes density
and restricts the family of distance potentials. It gives no lighting
error bound at a depth edge. Keep the earlier 13% estimate separate
from both the theorem and these finite tests.

### Coverage on a flat surface

Let the square gather pitch be p pixels. Its largest gap to the nearest
sample in the continuous plane is p/√2. An equilateral triangle of side
a has circumradius a/√3. Setting a = p√(3/2) matches that radius.
Its infinite lattice uses 4/(3√3) as many sample points per unit area.

I rounded the sites to pixel centres, then measured the distance to the
nearest sample at every pixel centre in a 512 × 512 area. Both grids
include the origin. I included neighbours outside the area for distances
and counted only the sites inside. This represents a smooth interior
without silhouettes, motion or separate normals.

| Pitch | Square samples | Triangle samples | Largest square gap in px | Largest triangle gap in px |
|---|---:|---:|---:|---:|
| 2 | 65,536 | 50,578 | 1.414 | 1.414 |
| 3 | 29,241 | 22,460 | 1.414 | 2.236 |
| 4 | 16,384 | 12,645 | 2.828 | 2.828 |

Only pitch 2 merits an initial trial on smooth surfaces. Pitch 4 also
kept the largest gap but increased RMS distance from 1.732 to 1.832 px.
Measure shade, resolve **and fill** together. Extra misses at edges can
erase the savings. The screen gather and world probe hash have separate
layouts. Fewer gather sites need not reduce the number of traced probes.

### Choosing directions inside the existing bins

The renderer divides z in [−1, 1] into t equal rows with 2t azimuth
bins per row. At the row midpoints, mean z² is (1 − 1/t²)/3. A uniform
sphere has mean z² of 1/3. Scaling each midpoint by 1/√(1 − 1/t²)
matches that moment. Recompute the horizontal radius as √(1 − z²).
The test preserved every bin index. This is an independent numerical
proposal. The planar proof does not imply an optimal spherical rule.

I isolated normalized cosine-weighted integration without the renderer's
directional moments, voxel occlusion, history or interpolation. For
32,768 pairs of unit normals n and light axes l I used a Halton sequence
starting at 1 with bases 2, 3, 5, 7 for the two z and azimuth pairs.
For radiance 1 + 0.8(l·w), the exact mean is 1 + (1.6/3)(n·l).
For radiance 1 where l·w is positive and 0 elsewhere, it is (1+n·l)/2.

| Rays | Smooth RMS now | Adjusted | Hard boundary RMS now | Adjusted |
|---|---:|---:|---:|---:|
| 8 | 0.05212 | 0.02308 | 0.14377 | 0.13722 |
| 32 | 0.01251 | 0.00532 | 0.04983 | 0.04819 |
| 128 | 0.00322 | 0.00148 | 0.01852 | 0.01803 |

Staggering azimuth by alternating quarter-bin offsets lowered pairwise
logarithmic energy at all three budgets, yet increased smooth error by
itself. Score the integral directly. The latitude correction keeps the
ray count unchanged. Compare against reference images and exercise
parent and child interval matching before changing the shipping pattern.

### Renderer trials on Veyra

I tested each change separately against `659b981c` on an RTX 4070 at
1920 × 1080. Each entry below is the median of the same-frame sum of
`shade`, `resolve` and `fill` across 85 frames, in milliseconds.

| View | Square grid | Staggered rows |
|---|---:|---:|
| Street | 4.13 | 4.03 |
| Walk | 5.06 | 4.98 |
| Flight | 4.28 | 4.33 |
| Lounge | 4.72 | 4.47 |
| Terminal | 4.52 | 4.68 |
| Verge | 4.35 | 4.08 |

The trial rounded the triangular grid to alternating two- and three-pixel
horizontal gaps and shifted alternate rows by one pixel. It used 414,720
sites instead of 518,400 at pitch two. On the walk, shading fell from
1.62 to 1.28 ms but fill rose from 0.49 to 0.66 ms and resolve still
took about 3 ms. Total lighting during flight rose from 12.53 to
12.90 ms. Keep square sites and the exact same-frame fill.

The latitude trial kept the same sample count and all bin boundaries.
Total lighting during flight stayed at 12.53 ms. It went from 13.60 to
13.95 ms on the street and from 11.96 to 11.54 ms in the lounge.
The reason to use the corrected rows in
[`cone_directions.glsl`](../../../../crates/render/shaders/cone_directions.glsl)
is their lower integration error above. The changes in frame time vary
by view. The previous table's “now” columns refer to the old midpoints.
