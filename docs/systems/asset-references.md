# Asset references

Status: design ([ADR 0047](../adr/0047-asset-references-are-paths-with-a-key-fallback.md), proposed). No code yet.

## Goal

An agent or a person can see, for each asset, the assets it uses and the assets that use it. A mesh shows its textures, its skeleton, and its clip sets. A texture shows each mesh that uses it. Meshes share skeletons and skin clips, and a mesh can add its own skin clips.

## Intent

- A reference is a path plus an asset key. The path is primary. The key finds the file after a move.
- `AssetId` (the content hash) stays the cook, cache, and network id. A reference never names it.
- Each asset kind declares its references in one function. The index, the checks, the MCP commands, the CLI, and the editor read that one function.
- Each reference has a `field`, so the reader sees why the reference exists.
- A mesh opts in to clip sets. A skeleton does not give clips to a mesh.
- The engine gives variants and a deterministic `pick`. The game decides when to use them.

## Code

Planned:

- `crates/assets`: the key, the reference type, the resolver, the project index, and the checks. `Library::used_in` moves to the index.
- `crates/assets/src/bin/genos-assets.rs`: `refs` and `check`.
- `crates/scene-program/src/asset_panel.rs`: **Uses** and **Used by** in the Inspector.
- `crates/meshasset` and the mesh document: the skeleton reference, clip sets, actions, and slot options.

## Game use

- Play an exact variant: `death/death_b`.
- Choose a variant: `pick(action, seed, tags)`. Seed it with the entity and the tick so that the server and the client agree.
- Set the active option of a slot by name. Clear it when the slot is `optional`.

## Networking

- Replicated state: `AssetId`, the active option per slot, the action, the variant index, and the clip time.
- Authority: the server.
- Prediction / rollback: the owning client predicts the variant with the same seed.
- Determinism: the same seed, action, and tags give the same variant.
- Headless server: the index, the skeletons, and the skin clips. No textures.

## Limits

The order of work:

1. The asset key, the reference resolver, the index, the reference functions for the kinds that exist, `editor_asset_refs`, `editor_asset_check`, `genos-assets`, and the lint step.
2. **Uses** and **Used by** in the Inspector.
3. The soldier's bones move to a shared `.grig`. Clip sets and action resolution.
4. Slot options, with the soldier's `weapon` slot as the first case.
5. Actions with several variants, and `pick`.

Not planned: retargeting a skin clip to a different skeleton.

## Decisions

- [ADR 0047](../adr/0047-asset-references-are-paths-with-a-key-fallback.md): paths with a key fallback, opt-in clip sets, variants, slots.
- [ADR 0044](../adr/0044-agent-source-assets.md): the source directory and its local ids.
- [ADR 0038](../adr/0038-animation-adopts-design-and-fills-gaps.md): skins and skin clips.
