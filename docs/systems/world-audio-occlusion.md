# World audio occlusion

The [audio mixer](audio.md#propagation) handles nearby boxes and water. World-cell integration remains a design stub. Plan: [world plan](world/plan.md) phase W8. It extends [audio design](audio-design.md) §4 "Propagation" and §8 "Occlusion" ([ADR 0041](../adr/0041-one-audio-mix-device-outputs-only.md)).

## Goal

A sound in a 16 km world is muffled by the walls and the hills between it and the listener, fades with air absorption over distance, and has a reverb that fits the place (a room, a valley, a forest, an open field).

## Intent

- The mix in `genos-audio` stays the one DSP. This system computes gains, cutoffs, and the reverb choice on the frame thread. The callback does not cast.
- **Walls.** The direct path keeps the audio design's transmission (`exp(-absorption * thickness)`) and its per-wall one-pole cutoff, at most four crossings. Occluders are resident per world cell.
- **Terrain.** A segment test against the terrain heightfield and its horizon map. A blocked path adds a terrain loss and a low cutoff. A path over a ridge keeps a diffraction term from the ridge height.
- **Distance.** Air absorption by frequency (ISO 9613-1) as a distance-dependent cutoff, beside the existing distance gain.
- **Reverb.** Reverb zones stay for rooms. Outdoors, the listener's openness (sky visibility) and the biome's reverb preset choose the tail.
- Audio does not read the surface light cache.

## Code

`genos_audio::AcousticScene` accepts caller-selected boxes. [Audio probes](audio.md#listen-and-measure) cover transmission and echoes. The GPU still computes broadband transmission only. The heightfield segment test and cell queries remain planned.

## Game use

Planned: nothing new for a game that plays sounds. `AudioSettings` keys `terrain_occlusion`, `air_absorption`, `outdoor_reverb`.

## Limits

Terrain occlusion, atmospheric absorption, outdoor reverb selection, diffraction and portal paths across cells remain open.

## Networking

- Replicated state: none. Sounds play from replicated events.
- Authority: each client mixes its own audio.
- Prediction / rollback: none.
- Determinism: the CPU gain path keeps the audio design's offline hash.
- Headless server: no audio device and no occlusion queries.

## Decisions

- [ADR 0041](../adr/0041-one-audio-mix-device-outputs-only.md): one mix, device outputs only.
- [ADR 0049](../adr/0049-world-cells-and-shared-ref-counted-residency.md) (proposed): occluders stream with cells.
