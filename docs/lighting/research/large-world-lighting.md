# Large-world lighting: techniques mapped to the glossary

Status: research note (11 Dec 2026). It is the step-5 record of the [glossary](../GLOSSARY.md)'s "How to compare a new technique" procedure for [world plan](../../systems/world/plan.md) phase W6. It decides nothing. Anthony Poschen accepts or rejects each verdict.

The problem: keep the GI accuracy, use less compute per frame than today, and light a 16 km × 16 km map. Today the near tier reaches about 64 m.

## Rules checked for every row

- **The sun always moves.** No row may assume a still sun or bake one time of day (Anthony, 11 Dec 2026).
- **Pre-fill.** A newly seen far pixel has a value on the frame it appears. The B3 baked fill gives that value with no rays.
- **No whole-frame reuse.** Every band runs the every-frame cheap check. A far band refreshes a share per frame, not a held frame.
- **Repeatable references.** The tuning loop uses fixed viewpoints, fixed exposure, a fine-everywhere picture, and the path-traced reference.
- **200+ fps target.** The total lighting time at a 16 km view must be at or below today's near-scene time.

## Distance bands and caching

| Technique part | Role | Our term | Verdict |
|---|---|---|---|
| GIBS screen-relative surfel size (§1.6) | STORE | cache cell size, cache level | extend: discrete levels per distance band, tuned by measurement |
| GIBS trapezoid acceleration grid (§1.7) | STORE | acceleration grid (proposed) | extend: keyed per world cell (streaming) for B2 |
| Lumen world radiance cache (far rays) | STORE | world radiance cache (WRC), world cells | extend: more levels and a band per level, same hash |
| DDGI cascaded probe volumes, camera-centred | STORE | — | no-equivalent: rejected, camera-centred volumes change stored light ([ADR 0012](../../adr/0012-gi.md)) |
| DDGI probe relocation and visibility moments | VIS | visibility / leak test | new, later: only if B1 leaks through thin walls in the loop |
| Lumen "far field" (HLOD traced past the near scene) | STORE | far shadow field (proposed) | new: a coarse SDF per world cell (streaming), world-anchored |
| Amortised probe update (DDGI rolling update; Lumen surface cache budget) | SCHED | work cap, priority, refresh frames per band | extend: rolling stride per band |
| Change-driven invalidation | SCHED | wake, change record, smart wake | extend: a world cell (streaming) load and a terrain edit are change records at the band's level |
| Precomputed irradiance for static far terrain (baked light maps, PRT) | STORE | far sky fill (proposed) | new: a basis per world cell (streaming) over sun directions, interpolated every frame; no rays |

## Shadows

| Technique part | Role | Our term | Verdict |
|---|---|---|---|
| Cascaded shadow maps | VIS | sun disc, traced sun | no-equivalent: rejected as the main method ([extras plan](../../systems/rendering/extras-plan.md) Shadows) |
| Virtual shadow maps (UE5) | VIS | — | no-equivalent: rejected (needs a cluster rasterizer, per-frame page marking) |
| Distance field shadows on a far global SDF (UE4/UE5) | VIS | far shadow field (proposed) | extend: world-anchored per-cell bricks, not a camera clipmap |
| Horizon mapping (Max 1988); scalable height field self-shadowing (Timonen and Westerholm 2010) | VIS | terrain horizon map (proposed) | new |
| One cached sun cascade for untraced casters | VIS | (extras plan step 15) | equivalent: grass and cards use it |

## Sky, atmosphere, time of day

| Technique part | Role | Our term | Verdict |
|---|---|---|---|
| Hillaire 2020 transmittance LUT | STORE | transmittance LUT (proposed) | new |
| Hillaire 2020 multi-scattering LUT | STORE | multi-scattering LUT (proposed) | new |
| Hillaire 2020 sky-view LUT | SAMPLE | sky light, sky-view LUT (proposed) | extend: fills `Scene::sky`, the value a miss reads; rebuilt every frame |
| Hillaire 2020 aerial perspective froxel volume | OUT | aerial perspective volume (proposed) | new: coarse, separate from the fog froxel grid |
| Hillaire 2015 froxel fog | OUT | froxel grid, height fog | equivalent (ADR 0018) |
| Bruneton and Neyret 2008 precomputed scattering | STORE | — | no-equivalent: replaced by Hillaire 2020 |
| Time of day, continuous (the sun always moves) | TOOL / SCHED | sun clock, sun band, sun staleness (proposed) | extend: a per-band relight trickle of `entries × ω × dt / θ_b`; sun share applied every frame; visibility and bounce time-sliced |
| Sun-angle basis for static far light (precomputed transfer over sun directions) | STORE | far sky fill (proposed) | new: a cooked basis interpolated per frame, never one baked time |

## Sources

- Sébastien Hillaire, "A Scalable and Production Ready Sky and Atmosphere Rendering Technique", EGSR 2020, sections 4 and 5.
- Sébastien Hillaire, "Physically Based and Unified Volumetric Rendering in Frostbite", SIGGRAPH 2015.
- Zander Majercik et al., "Dynamic Diffuse Global Illumination with Ray-Traced Irradiance Fields", JCGT 2019.
- Daniel Wright et al., "Lumen: Real-time Global Illumination in Unreal Engine 5", SIGGRAPH 2022 Advances (far field, world radiance cache).
- Henrik Halén, Andreas Brinck, Kyle Hayward, and Xiangshun Bei, "Global Illumination Based on Surfels" (GIBS), SIGGRAPH 2021 ([GIBS.md](GIBS.md) §1.6, §1.7).
- Nelson Max, "Horizon Mapping", The Visual Computer, 1988.
- Ville Timonen and Jan Westerholm, "Scalable Height Field Self-Shadowing", Eurographics 2010.
- Pontus Andersson, Jim Nilsson, and Tomas Akenine-Möller, "FLIP: A Difference Evaluator for Alternating Images", HPG 2020 (the tuning metric).
