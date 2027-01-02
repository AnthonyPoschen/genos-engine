# Flora generation

A plant has two parts. A **recipe** defines the shape that many plants can share.
A **placement** gives one plant a root, height, yaw and optional fork choice.
The camera can change the mesh detail and skip hidden draws. It never changes the planting.

The full botanical valley has **406,756 placements** from 56 recipes.
The test asks whether a soldier 150 m away stays behind the same cover as you zoom in.
The [visual targets](virtual-geometry.md#the-picture-to-deliver) combine Bellum's forest density with Ghost Recon Breakpoint's individual plant detail.
The soldier, gear and rifle provide a scale and visibility reference.
This work covers procedural vegetation and the viewer's optic. General virtual geometry remains in the [engine plan](virtual-geometry.md).

[Experiment history and results](geometry/flora-progress.md) · [Viewer options and counters](geometry.md) · [Interactive foliage and wind](foliage.md)

The [world inventory](flora-inventory.md) lists missing forms, regional candidates and the steps to verify one species.

## Inspect the forest

Use Linux with Wayland, Vulkan and the soldier and M4 Git LFS assets.
Run these commands from the repository root.

```sh
cargo build --release -p genos-geometry-view
viewer=target/release/genos-geometry-view
"$viewer" --scene botanical --lod screen --height 1440 --view mountain-scope --play
```

Press **Z** to double magnification from 8× through 1024×.
Watch the gaps between trunks and the ground below them. The exterior stays at 1×.
Press **V** for the next checkpoint or **R** to return to the start.
Use **H** to hide the panel and **Escape** to exit.

| Question | Run with the same viewer |
|---|---|
| Can I see individual needles, leaves and blades? | `--scene nursery --lod screen --view needles --play` |
| Do repeated trees look alike in motion? | `--scene botanical --lod screen --branch-variants paired --wind 0.2 --play` |
| Do coarse leaves open gaps in shrubs? | `--scene nursery --lod screen --flora-quality economy --play`, then repeat with `full`. |
| Can I see the soldier with and without cover? | `--scene botanical --lod screen --height 1440 --zoom 32 --cover-test` |
| How much work does occlusion save? | Run the [paired GPU and Hi-Z sweeps](geometry/experiments/hi-z/README.md#reproduce). |

Specify `--lod screen` for the dense valley. The viewer defaults to `source` for reference captures.
The [full source run](geometry/experiments/flora-source/README.md) took over a second per ridge frame on the GPU.
Use separate `--out` directories for comparisons. Repeating a view in the same directory replaces its captures.

## Generate a shape once

The [recipe generator](../../crates/foliage/src/procedural.rs) builds a plant in local coordinates with a nominal height of one.
Games and the viewer share the [engine catalogue](../../crates/foliage/src/catalogue.rs).
Use `genos_foliage::catalogue::RECIPES.get(id)` for a saved slot or iterate over `&RECIPES[GRASSES]` for grass.
Each recipe has a stable kind and seed. Copy it to adjust growth before calling `generate()`.

| Slots | Kind | Default primary count | Shape |
|---|---|---:|---|
| 0–11 | Fir | 84 | [Boughs, sprays and individual needles](../../crates/foliage/src/procedural/fir.rs) |
| 12–19 | Broadleaf | 18 | [Trunk, forks and leaves](../../crates/foliage/src/procedural/deciduous.rs) |
| 20–49 | Shrub | 10 | Several woody stems from the root collar |
| 50–55 | Grass | 36 | Blades with optional seed heads |

`Growth` controls primary branches or blades (2–255), spread (0.25–2), extra rise per reach (±0.5) and tip bend along local X and Z (±0.4).
Bend uses fractions of plant height. Zero bend keeps the natural lean.
The generator bounds each input. Separate random sequences keep one branch stable when another loses detail.

The palette starts from `0xba5e_2026`. The [forest](../../debug/geometry/src/forest.rs) uses `0xbef0_2026` for placement.
The extra mountain shrubs and grass use `0xbed5_3481`.
Changing camera direction or the order of mesh requests leaves the recipes intact.

For a repeatable world, save the generator revision, kind, seed, growth values, placement and fork choice.
The tests establish repeatability within one build. Floating-point meshes can differ across platforms or generator revisions.
A server can omit cosmetic geometry and wind. The [foliage system](foliage.md) handles breakable trees and contact with painted grass separately.

## Choose plants by biome

Use [BiomeFlora](../../crates/foliage/src/biome.rs) to choose a species for each suitable site.
The [regional profiles](flora-inventory.md#regional-profiles) describe which plants can appear together.
Each candidate lists its WCVP ID, nominal height in metres, selection weight and 3–10 reusable recipe IDs.
A [dedicated model](flora-inventory.md#how-the-engine-stores-a-model) overrides the generic shapes across all regions. The game supplies the site, spacing and orientation.

```rust
use genos_foliage::{biome::{BiomeFlora, Planting}, procedural::Detail};
use genos_math::Vec3;
use genos_render::{foliage::Plant, World};

fn plant_region(world: &mut World, region: &str, sites: &[(u32, Vec3, f32)]) -> Result<(), String> {
    let profile = BiomeFlora::find(region).ok_or("unknown biome")?;
    let mut planting = Planting::default();
    for &(key, root, yaw) in sites {
        let species = profile.choose(key);
        planting.place(species, key, Plant { root, yaw, height: species.height_m });
    }
    for (_, base, placements) in planting.into_batches() {
        let mesh = base.mesh(Detail::Source);
        world.add_plants(mesh.vertices, mesh.normals, mesh.colors, &placements)?;
    }
    Ok(())
}
```

Use a persistent world site key. The key selects a candidate and one of its existing variants.
A grass base contains a whole tuft. All its placements share the blades and seed heads.
For a larger clump, add nearby tuft placements with distinct keys and yaw angles.
To keep one species throughout the clump, call `choose` once at the centre and reuse that candidate.

Collect sites across regions in one `Planting` before calling `into_batches`.
The iterator generates one base per occupied recipe ID. Equal IDs share one batch even across species.
For multiple detail levels, use `base.levels()` once per batch and register the result as below.
Keep those batches between frames. Separate calls create separate meshes.
Each draw accepts up to 65,535 placements. Partition larger populations before registration.
The game still owns terrain suitability, streaming and the lifetime of registered meshes.

Run `cargo test -p genos-foliage-view denser_sites_only_add_instances` to compare 1,000 and 10,000 sites.
These source meshes used the same vertex storage at both densities.

| Profile | Meshes | Position, normal and colour bytes |
|---|---:|---:|
| `nz-short-tussock` | 6 | 224,208 |
| `mojave-scrub` | 10 | 15,530,400 |
| `southern-rockies-ponderosa` | 20 | 52,258,608 |

The headless check measures the arrays passed to the renderer. It excludes placement records, spatial indices, GPU allocations and other detail levels.
Per-instance memory still grows with density.

## Add a batch to a game

This example registers one shrub recipe for many sites. Each site has a finite world root, positive uniform height and yaw in radians.
Use 1 to 65,535 sites per batch.

```rust
use genos_foliage::procedural::{PlantKind, PlantRecipe};
use genos_render::foliage::{Plant, PlantLods, PlantMesh};
use genos_render::World;

fn add_shrubs(world: &mut World, sites: &[Plant]) -> Result<PlantLods, String> {
    let mut recipe = PlantRecipe::new(PlantKind::Shrub, 1531);
    recipe.growth.branches = 16;
    recipe.growth.spread = 1.25;
    let meshes = recipe.generate().levels().map(|mesh| PlantMesh {
        vertices: mesh.vertices,
        normals: mesh.normals,
        colors: mesh.colors,
    });
    let errors = [0.0, 1.0 / 360.0, 1.0 / 95.0, 1.0 / 32.0];
    PlantLods::add(world, meshes, sites, errors)
}
```

Keep the returned [PlantLods](../../crates/render/src/foliage/plant_lod.rs) with the world that owns its surface slots.
Discard the handle when you restore the surface mark.
For a fixed mesh, use [World::add_plants](../../crates/render/src/foliage/plants.rs).
These vertex-coloured meshes have no individual object IDs, portal geometry or global illumination casters.

Before you pack each frame, call `world.set_plant_wind(seconds, strength)` once with absolute time.
Then call `lod.select(world, camera, renderer.height(), renderer.scope(), reset)?` for each batch.
Set `reset` on the first frame and camera cuts. Pass `false` during motion to keep the previous level within the 10% transition band.
See the [viewer integration](../../debug/geometry/src/main.rs) and [replay loop](../../debug/geometry/src/bench.rs).

### Choose variety, motion and cost independently

- **Forks.** For paired woody variants, call `branch_parts` at each level and pass the four triples to `PlantLods::add_branched`.
  Supply one stable boolean per site. The viewer combines root X and Z bits with the seed.
  Every fourth primary limb gets an alternative. Two vertex ranges overlap at the common trunk and limbs.
  Each placement draws one fork set. Grass and plants with fewer than four limbs use the single mesh path.
- **Idle movement.** Strength 0 freezes the plant, 0.2 gives a light sway and 1 gives full sway.
  Two waves drive a [cubic bend](../../crates/render/shaders/strands.glsl). The root and its tangent stay fixed.
  The normal follows the bend. Both projections share the phase and pose. Limbs follow the stem without individual physics.
- **Projected wind in the cluster renderer.** Estimate the size of each plant from its extent, camera-space depth and the focal length of the most magnified view.
  Motion stops at 12 projected pixels, eases in with a smoothstep and reaches full strength at 40 pixels.
  A scope restores wind at the current phase. The transition uses 32 strength steps shared across the 16 phase buckets.
  Lower joints rotate less than upper ones. Rigid detail and rocks stay still.
  The physical span controls motion even when a draw overrides its geometry level. Parallel and shared mirror views conservatively keep full motion.
  Run `cargo test -p genos-render --lib plant_wind_fades` to check the tip and root as the lens changes.
- **Quality.** `economy_levels()` replaces only the finest woody meshes.
  Broader sprays and simpler leaves preserve much of the projected area. Gaps can still move.
  Grass keeps its finest blades and seed heads in both quality modes. Lower levels use fewer, wider blades.
- **Density.** At 100%, the botanical scene plants 31,079 trees, 112,232 shrubs and 263,445 grass clumps.
  These counts exclude the separate landscape grass. At 0%, the two framing trees remain.
  Density is an explicit comparison control. The farthest level keeps a mesh at each site.

## Follow a plant through the renderer

1. **Select detail.** The CPU chooses source, near, middle or far from projected size and the estimated error for that plant family.
   The errors start at zero and increase in units of plant height.
   The [viewer thresholds](geometry.md#screen-space-vegetation) use a one-pixel target.
   A plant in the lens can gain detail. The reticle gets up to twice the selection weight of the rim.
   For imported shrubs in a ground batch the cluster renderer uses the nearest edge of the plant's bounds.
   Within 48 m it keeps the full mesh. Beyond that, projected spans of 80, 40 and 18 pixels select
   progressively cheaper meshes. At 16 pixels a shrub with a ready directional atlas uses a billboard.
   Trees with several clusters switch between 7 and 12 pixels, staggered by placement.
   While the atlas is being prepared or would exceed the geometry budget, each placement keeps
   the cheapest available mesh. This avoids the temporary growth in the silhouette that occurred
   when the old 4 × 4 × 4 volume filled the gaps between leaves. Grass retains its mesh levels.

   A worker projects the source mesh along 16 azimuths at seven elevations plus both poles.
   Each of the 114 views stores colour, coverage, object-space normal and depth at 16, 8 and 4 pixels
   per side. A species uses 299.25 KiB across all placements. The renderer selects the nearest view
   in plant space and uses the stored depth in the visibility buffer. It lights the normal each frame.
   Coverage below half leaves a gap in the image. A different ray can hit geometry behind that gap,
   so the lighting renderer keeps its existing shadow geometry. The atlas stores no light history.

   Inspect the skyline, the gaps in planted beds and the same sites through an optic.
   Run `cargo test -p genos-render --lib -- impostor shrubs_share rigid_plant_bakes zoom_changes_triangle_cost`
   to check the views, shared storage, normal changes, zoom and fallback levels.
2. **Test visibility.** The [spatial index](foliage.md#plant-visibility) groups up to 16 sites per leaf.
   Bounds include coarse branches, crowns and maximum wind sway. The terrain must hide the entire width and height before rejection.
   A visible crown above a ridge keeps the tree. For a static grid, register `TerrainOccluder` after the terrain draw.
3. **Build draws.** [GPU culling](renderer.md#static-plant-batches) tests individual bounds, compacts visible placements and writes indirect commands.
   A placement can contribute to the main view, the lens or both. Both views use the same fork and level.
   Unsupported batches and devices fall back to CPU culling.
4. **Test depth when enabled.** [Hi-Z](renderer.md#plant-depth-pyramid) uses this frame's opaque depth and plants with at least 96 triangles.
   Each 4 × 4 and 16 × 16 tile stores the farthest depth. A hole or uncertain projection keeps the candidate.
   Smaller surviving meshes write depth after the test. Moving the camera can reveal a hidden plant on the next frame.
5. **Draw the optic.** The [native lens](scopes.md#native-detail-in-the-geometry-viewer) uses complementary masks in one G-buffer.
   The magnified field fills 80% of the viewer height. Its texture requests include the soldier's gear and rifle.
   A finer mesh alone cannot fix undersampling or a late texture.

| Control | Geometry viewer | Game integration |
|---|---|---|
| Visibility | `--culling gpu` by default. Compare with `hiz`. | `World::plant_culling` defaults to `PlantCulling::Hierarchy`. Select `Gpu` or `HiZ` explicitly. |
| Optic | `--lens native` by default. Use `screen` for the earlier lens. | Opt in with `Renderer::set_native_scope(true)`. Check `native_scope_active()` for fallback. |
| Shape | Full quality, single forks, still replay and 0.2 wind in interactive instanced scenes. | Choose the recipe, levels, fork mask and wind in game code. |

For missing vegetation, inspect `unpacked_in_view_ids` before tuning detail.
For unexpected speed, confirm `gpu_candidates`, `hiz_active` and the actual resolution.
For a change in concealment, compare the six [cover captures](geometry.md#mountain-zoom-and-soldier-cover) with matching texture levels.
The [progress record](geometry/flora-progress.md) explains what each test can establish.
