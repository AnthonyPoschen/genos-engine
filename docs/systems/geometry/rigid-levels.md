# Rigid mesh detail levels

## Cook and inspect a model

Run from the engine checkout with the path to the original model.

```sh
cargo run --release --locked -p genos-cook --bin genos-cook -- \
    --sidecar --check-lods path/to/model.glb
```

The check inspects the actual runtime file on both a fresh cook and a cache hit.
It totals the triangles of each placed mesh across its materials. Above the
default cluster triangle budget (128), the root cut must have fewer triangles
than the leaves or each affected node must have a cheaper authored level.
An assembly alone cannot cover an unmatched copy. A failed check exits
nonzero and prints the file, node, mesh, placements and triangle counts.
Fix the source or supply a cheaper alternative before publishing. Use the
check in a staging directory, since it writes the sidecar before validation.
Regular editor imports can still show the full model.

A passing check establishes a reduction. It does not measure image error,
the camera distance at which the GPU can select the cut, or frame cost.
Content that only serves as a distant replacement can itself be a terminal
mesh. Run this check on the original and cook the replacement separately.

## When a hard surface stalls

A modeled bevel can split every corner into separate normal and UV vertices.
The default simplifier can then leave the root as expensive as the leaves.
Cooker settings version 8 adds guarded reductions for rigid meshes.

- Group wedges by position while retaining shading attributes. Lock shared
  boundaries, check the surviving faces and include displacement and grid
  rounding in the parent error.
- Remove a cap centre only when the diagonal preserves its position,
  normal and texture coordinates.
- For a thin closed beam, a sufficiently small end can taper to a closed
  wedge. Keep any supporting box intact and end that branch of the hierarchy.
- Allow a cheaper terminal cut with the same number of clusters when the
  guarded reduction saves at least a quarter of the triangles and at least
  six triangles. Very small primitives and skinned surfaces do not need
  artificial duplicate levels.

Extra detail pages can increase disk size even as root residency falls.
Inspect the root, full-detail leaves and stream cost separately. Re-run
`cargo test --locked -p genos-cook` for hard seams, cap UVs, beam winding,
buried supports, skinning, mixed cuts and the diagnostic on split materials.

## Provide whole-object and assembly levels

For a terrain source named `station.glb`, supply `station.lod.glb` and
`station.lod.json` alongside it. Ship both files. A cooked release replaces
both GLBs with their corresponding `.gcook` files and keeps the JSON.
Use identity transforms on replacement nodes and express vertices in
the local space of the first member. Here the panel uses proxy node 1
up to 24 pixels and node 0 up to 80 pixels.

```json
{
  "genos_lods": [
    {
      "members": [
        ["panel.solid", [1,0,0,0, 0,1,0,0, 0,0,1,0, 0,0,0,1]]
      ],
      "levels": [[24,1], [80,0]]
    }
  ]
}
```

The index addresses mesh instances in the loader's traversal order.
For a bank of panels, add another template with all its members in order
and give each member its own single-object template too. After the first
member use a column-major transform relative to the first. Only fixed
terrain draws can match. Keep each name specific to one mesh. A missing
member leaves the individual selections available. Unique trim meshes
can span multiple cells. Import them in landscape metres, since the
ordinary object importer's 80 m safety check rejects a scattered set.

The renderer projects the longest bounds dimension at the nearest depth.
This is a size heuristic, not a bound on silhouette error. It tests cells,
then complete assemblies, then individual parts. A selected template
supplies all its materials together and a shared list of placements. The
Nanite path still selects clusters within each draw. Source objects own
collision, damage and light occlusion throughout. Before changing a fixed
placement call `release_terrain_placements`. The next selection retires
the entire affected assembly. Near displacement and views without a
perspective footprint use the originals.

Check the import log for bound placement and assembly counts. With the
editor's `--performance-profile`, `NANITE_MS` reports `proxy_parts` for
submitted replacement primitive instances and `proxy_cand` for their
cluster candidates before GPU visibility. Compare `cand - plant_cand`
at a fixed camera and inspect the same angle under lighting and in the
albedo view. A hidden proxy at the origin would incorrectly count as
one additional placement. Run `cargo test -p genos-render --lib pack::scenery`
for zoom, unmatched copies and release.

For ordinary static copies, the renderer groups placements by size and
128 m cell. Inside a visible cell it tests the bounds of each prototype
in 32 m patches before submitting the copies. Camera clearance still uses
all members. A hidden patch can contain the closest collision surface.

## Adjust one placement

Use `world.set_lod_scale(draw, scale)?` on the draw index returned when
placing the object. The scale multiplies its projected size for level
selection. Read it with `world.lod_scale(draw)`. A scale of 2 keeps
detail twice as far away at the same field of view. At 0.5 an 80 pixel
replacement can appear at 160 pixels. A scale of 1 clears the override.
The setter rejects missing draws, zero, negative and nonfinite values.
Set all the material draws of a model together. The largest member scale
governs an authored replacement or a whole assembly. Children resume their
own scales when the assembly opens.

The override applies to authored levels, rigid cluster error tests and
plant draws that have detail alternatives. A plant draw shares its scale
across its placements. The close tree guard still applies. The override
does not add levels to a flat mesh, affect a skin palette or change
collision, culling bounds or the pixel span used for texture streaming.

On a connected cooked surface, the culler compares each group's projected
error against the scaled tolerance. Nearby groups can refine while distant
groups remain coarse. Shared boundary vertices keep their positions.
Whole-object replacements switch as units. Keep real openings and outline
changes in geometry. Check temporal popping separately from cracks.

Run `cargo test -p genos-cook --test cluster_dag_seams` to follow a moving
mixed-level boundary along a continuous 128 m strip. Run
`cargo test -p genos-render --lib gpu_selects_lod_per_rigid_instance`
for two placements sharing one mesh, and
`cargo test -p genos-render --lib lod_scale` for resets, assembly members
and invalid inputs.

## Check material transitions

A template lives at a hidden origin. Only its selected copies should request
texture detail. The selector records the largest visible span and nearest
depth per template as it batches geometry. The streamer uses these to keep
two face charts across the short side, with a floor of eight texels across
a tile subject to the streaming budget. When a new level first uses a
normal map, a page copied in the same transfer can feed that draw.

To reproduce the failure, put an untextured original near a lamp and give
its replacement a textured surface with a mostly flat normal map. Zoom
through the transition. Compare the normal view and the lit picture on
the first frame and after streaming settles. A uniform tilt across flat
faces can mean the normal atlas is still at its last mip. An earlier
pallet test sampled the average of the entire shelf, including its padding.
Run `cargo test -p genos-render --lib visible_copies_request` to check the
streamer's request. Repeat the picture check after swapping assets in
one renderer to catch stale atlas bindings.
