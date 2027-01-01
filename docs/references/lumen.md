# Lumen and densely lit scenes

Epic limits how many lights affect a cached surface tile and how much of the cache it refreshes each frame. MegaLights addresses a separate cost, direct lighting at visible pixels. These mechanisms budget different work.

## How Lumen updates indirect light

Lumen captures material properties from several directions using views called Cards. It stores these properties in a Surface Cache and calculates direct and bounced light there over multiple frames. Rays for diffuse global illumination and reflections can look up lighting where they hit a surface. [Epic’s technical overview](https://dev.epicgames.com/documentation/en-us/unreal-engine/lumen-technical-details-in-unreal-engine) explains coverage limits and the alternative of evaluating lighting at a ray hit.

The [Lumen Performance Guide](https://dev.epicgames.com/documentation/en-us/unreal-engine/lumen-performance-guide-for-unreal-engine) describes three controls under *Lumen Scene Lighting*.

| Control | Work it regulates |
| --- | --- |
| `r.LumenScene.DirectLighting.MaxLightsPerTile` | How many high-priority lights Lumen selects per Surface Cache tile |
| `r.LumenScene.DirectLighting.UpdateFactor` | How often Lumen refreshes direct light in the cache |
| `r.LumenScene.Radiosity.UpdateFactor` | How often Lumen refreshes bounced light in the cache |

The tile limit applies to cached surfaces. It does not establish a limit on visible lights or the cost of finding candidates. Caching trades GPU time for response time. Epic reports that local changes propagate quickly, while a global change such as switching off the sun can take seconds. [Lumen lighting update speed](https://dev.epicgames.com/documentation/en-us/unreal-engine/lumen-global-illumination-and-reflections-in-unreal-engine) describes separate scene and final gather controls.

## How MegaLights handles direct light

[MegaLights](https://dev.epicgames.com/documentation/en-us/unreal-engine/megalights-in-unreal-engine) spends a fixed ray budget per pixel. It samples likely contributors more often and periodically retries occluded lights to detect changes. It shares energy-based light rejection with Lumen. Large overlapping light volumes still hurt sample quality. With many strong contributors, denoising can blur detail or leave noise and ghosting. Epic recommends tightening attenuation radii and spotlight cones.

Epic’s [SIGGRAPH 2025 presentation, slides 14–22](https://advances.realtimerendering.com/s2025/content/MegaLights_Stochastic_Direct_Lighting_2025.pdf#page=14) describes how to find those contributors. Each 8 × 8 screen tile records lights that reached surfaces in the previous frame. The sampler checks those lights and a subset of the wider light grid. If history is missing, it checks more grid lights. This gives a newly visible light a chance to enter the list. The presentation describes one implementation. The tile size is not a Lumen setting.

## What limits Hill Drive

The [landscape shader](../../crates/render/shaders/cone_landscape_lamps.glsl) searches the light grid separately for [bounce probes](../../crates/render/shaders/cone_lamp.comp) and [direct surface samples](../../crates/render/shaders/cone_gather.glsl). It keeps four lights after ranking the candidates. This bounds the selected list, but the search still visits every lamp in the cell. [Landscape lighting during Play](../systems/lighting/README.md#landscape-lighting-during-play) documents a failure where four blocked lights displace a visible one.

The [point lamp formula and grid](../../crates/render/src/pack.rs) explain the overlap. With [paint albedo 0.8](../../crates/scene/src/types.rs), a peak channel of 0.58 gives a radius of about 74 m. The grid spans the scene in X and Z. Lamps on different floors share cells. In the tested scene, applying the grid formula gave about 75 candidates in the camera cell. This estimate describes one cell, not the average across visible surfaces.

### Hill Drive measurements

The release Assault Element editor used Veyra on an RTX 4070 at 1262 × 1376. The camera eye was (-80886.766, 52.018, 74359.59), yaw 0.6809112 and pitch −0.018032 radians. Each run timed 360 presented frames after the first 120. The houses, furniture and vegetation stayed in place.

| Hill Drive lamps | Runs | Frame time |
| --- | ---: | ---: |
| All 252 at full brightness | 2 | 17.79–17.99 ms |
| All 252 with peak channel reduced to 0.010 | 1 | 10.59 ms |
| None | 2 | 9.07–9.94 ms |

These are whole-frame observations from one daytime view. Background workloads varied. Dimming preserved lamp icons but changed both brightness and range. The roughly 8 ms difference with lamps removed includes direct light, shadows, indirect light and editor work. It cannot establish the cost of GI alone.

## Experiment order for Genos

1. **Separate the costs.** Use [completed flight timestamps](../systems/lighting/nanite-work.md#1-completed-flight-profiling) on the same camera path. Compare [lamp insertion, probe lamp rays, shade, resolve and fill](../../crates/render/src/cone_gpu.rs). Count candidates examined, rays blocked and visible lights missed against an unrestricted reference. The existing game profile needs an equivalent editor capture for a direct comparison.
2. **Reduce overlap before ranking.** Test a separate indoor influence radius with smooth falloff at the edge. Hold near-field brightness fixed. Compare against a tighter spatial grid with vertical slices, using unchanged radii. This separates a change in lighting from a change in search cost. Keep light through doors and windows.
3. **If direct lighting dominates**, test a short list of previously visible lights per screen tile. Reserve samples for other candidates. Refresh on disocclusion and light changes. Measure flicker, missed light and the delay after opening a door. A full stochastic implementation also needs reconstruction and denoising.
4. **If probe lighting dominates**, reuse stable probe lighting and refresh changed regions first. Give bounced light its own update budget. Invalidate affected probes when lights, doors or blockers move. Measure the time until a switched lamp or moving shadow settles.

Repeat outdoors and indoors by day and night. Include a turn away and back, a doorway crossing, a moving vehicle and a rapid lamp switch. Compare frame time and high-percentile spikes alongside matched images. Reject improvements that darken rooms, leak through walls or leave stale shadows.
