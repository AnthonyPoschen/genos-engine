# Foliage and wind

Status: design stub (11 Dec 2026). Nothing is built. Plan: [world plan](world/plan.md) phase W7. Earlier design: [rendering extras plan](rendering/extras-plan.md) Foliage and instancing, step 8.

## Goal

A game can fill a 16 km world with trees and grass. Trees sway branch by branch, and grass bends, in one wind field. There is no keyframed foliage animation.

## Intent

- Trees are GPU instances placed by biome scatter rules in the cook. They are world cell content.
- Grass is not stored. A compute pass makes grass instances per visible terrain tile from density and layer weights, with a stable seed per tile.
- Planned grass density follows wetness, slope and material masks across [terrain](terrain.md) cell edges. Road masks keep pavement clear. Verify that clumps keep their positions after a reload and fade with distance.
- The **wind field** is a world-anchored 3D grid of wind velocity around the camera: the global wind (direction, speed, gust noise) plus local emitters. It steps by real frame `dt`.
- A near tree has up to 32 bones. Each bone is a damped angular spring driven by the wind sample at the bone, parent to child. A mid-distance tree updates its bones less often. A far tree is an octahedral impostor with a vertex sway.
- Grass bends by a vertex function of the wind sample and a trample map.
- Trees are in the lighting tracer at their rest pose. This is a deviation: sway is not in the bounce. Grass is not in the tracer. It uses the sun cascade for untraced casters (extras plan step 15).
- This extends the extras plan's "wind is a vertex function of time": grass keeps a vertex function (of the wind field), and trees gain bones.

## Code

Not built. Planned: `crates/foliage` (`genos-foliage`): scatter rules, the wind field, the bone step. Instancing bins and skinned foliage in `crates/render`. Scatter, tree rigs, and impostors in `crates/cook`. The debug binary is `debug/foliage` (`genos-foliage-view`).

## Game use

Planned: `Wind::set_global(direction, speed, gust)`, `Wind::add_emitter(position, strength, radius, duration)`, `Wind::sample(position)`, `Foliage::cut_tree(id)`. MCP: `get_foliage_settings`, `set_foliage_settings`, `get_wind_settings`, `set_wind_settings`, `wind_sample`.

## Limits

Everything. Open: leaf overdraw cost, tree destruction, and bending under bodies for trees.

## Networking

- Replicated state: the global wind (direction, speed, gust seed). Tree instances are content. A cut tree is a notice.
- Authority: the server for the global wind and for a cut tree.
- Prediction / rollback: none.
- Determinism: the wind field is a function of the replicated values, the seed, and time. It is cosmetic and is not compared.
- Headless server: no wind field and no grass. Trunk colliders load with cells.

## Decisions

- [ADR 0050](../adr/0050-gpu-driven-rendering.md) (proposed): instancing, bins, impostors.
- [ADR 0049](../adr/0049-world-cells-and-shared-ref-counted-residency.md) (proposed): tree instances are cell content.
- [ADR 0012](../adr/0012-gi.md): the tracer and its rest-pose deviation.
