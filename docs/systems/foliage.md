# Foliage and wind

## Goal

Paint grass on the same triangles a player walks on. Let wind, moving bodies
and fallen branches bend it. A blow can shake a tree, shear one fork or fell
the whole trunk. Games can reuse the strand simulation on other surfaces.

## Try it

```sh
cargo run -p genos-foliage-view -- --play
cargo run -p genos-foliage-view -- --wind 0 --sweep --replay --steps 90
cargo run -p genos-foliage-view -- --wind 0 --hit 0 160 --steps 162 --screenshot
```

In the viewer, choose **Bare**, switch to **Paint** with V and drag over
the ground. Change Length and Radius, then erase a strip. Undo restores the
last drag or hit. Set Wind X to zero and use Tap to watch the trunk settle.
Fork severs a branch, Fell drops the trunk. Guides shows the bones and the
four corners of each patch. Damage and large bends turn red.

For a game scene use the [terrain editor brush](terrain.md#paint-grass-and-place-trees).
It uses the same stroke format as the viewer's Save button. The example
[meadow](../../debug/scenes/foliage-grass.json) has 18,201 roots across
88 square-metre patches. Its 352 guides occupy three draws when fully visible.

## Intent and code

- [Wind](../../crates/foliage/src/lib.rs) samples an advected pair of waves
  in world metres. The base velocity, gust fraction and seed are public
  `EngineSettings` values. The same place and time give the same wind for
  trees and strands. `Contact::from_body` approximates a moving body by
  a sphere. Supply smaller spheres for wheels or limbs.
- [Tree](../../crates/foliage/src/tree.rs) grows four trunk segments and
  nine forked branches from a seed. Damped angular springs update the
  31 segments from parent to child at 120 Hz. A call accepts up to one
  second of elapsed time. A point hit targets the nearest attached capsule
  containing that point. Impulses accumulate at that link. The break
  threshold in N·s is 4,000 times the squared radius in metres.
- [Vehicle contacts](../../crates/foliage/src/tree/collision.rs) sweep an
  oriented chassis box against attached wood. Compare the first contact
  time with other obstacles, then call `Tree::resolve` with the contact
  velocity and effective mass. Apply the returned impulse at the hit point.
  Normal kinetic energy below `3,000,000 × radius² × (1 − damage)` joules
  bends the trunk and stops inward travel. Repeated pressure adds no
  damage. A stronger hit spends that energy shearing the wood and the car
  continues with the remaining speed. Tangential velocity is preserved
  at a sliding contact. This threshold is a gameplay estimate.
- Project the hit onto the segment axis to find the cut. On a broad, flat
  contact use the middle of the bumper where possible. The crown keeps
  its segment ID. The lower piece stays on the parent and gets a new ID
  with `cut_from` pointing to the original. A hit at the base can leave no
  stump. A tip hit reserves a millimetre for the falling piece.
- A [severed assembly](../../crates/foliage/src/tree/fallen.rs) keeps
  its connected descendants on one rigid body. The impact applies a
  torque, gravity pulls the wood down and the lowest endpoint supplies
  a ground contact. The same point presses on the grass even after sleep.
  A previously broken fork stays separate.
- [Grass](../../crates/foliage/src/grass.rs) records ordered discs.
  A stroke replaces the grass in its footprint. A seed and integer XZ
  patch coordinates determine root position, lean and length. The field
  caches planar roots. Streaming projects them onto resident triangles
  and keeps the spring state of surviving patches. Save the history with
  `Grass::to_json` and rebuild it with `Grass::from_json`.
- [Batch](../../crates/foliage/src/strand.rs) owns four critically damped
  guides. Each responds to relative air velocity, contact pressure and
  slip. Contact support extends into the patch so a small body can part
  the strands between guides. The CPU steps the guides once per patch.
  The [vertex shader](../../crates/render/shaders/strands.glsl) interpolates
  those offsets with bilinear weights and bends two half-lengths along
  their tangents. Roots stay fixed. Depth and colour use the same function.

## Game use

Open a terrain scene with `terrain-grass`, `terrain-tree` and `terrain-wind`.
The [terrain record](terrain.md#paint-grass-and-place-trees) gives a complete
example, the six `scene.foliage_*` commands and the `LiveScene` calls.

For hair, fur or fibres construct a `strand::Batch` with four corners in
00, 10, 01, 11 order, a rest direction, a guide length and a list of
`Root` values. Supply a position, direction, width, length and patch UV for
each root. Use `genos_render::foliage::StrandDraw::new` once. Call
`Batch::translate` with the patch displacement, `Batch::step` with the
time and contacts, then `StrandDraw::sync` to send the four guide offsets.
Each patch can have its own orientation. Attachment to deforming character
skin, rotational following and strand self-collision remain future work.

## Viewer arguments

| Argument | Effect |
| --- | --- |
| `--scene meadow` or `--scene bare` | Start painted or empty. Meadow is the default. |
| `--view tree`, `--view grass`, `--view paint` | Start at the tree, near the blades or overhead. |
| `--load-paint FILE` | Replace the opening brush history with this JSON file. |
| `--stroke JSON` | Apply one [stroke](terrain.md#paint-grass-and-place-trees). Repeat in order. Zero density erases. |
| `--wind MPS`, `--gust FRACTION` | Set X velocity from −100 to 100 m/s and gust from 0 to 1. |
| `--hit JOINT NS` | Strike the middle of a connected segment along X. Repeat for cumulative damage. |
| `--sweep` | Move a 40 kg sphere across the field for three seconds. |
| `--steps N` | Run N ticks at 60 Hz. Default 90, continuous in play. |
| `--replay` | Compare all segment poses, damage and guide offsets on two runs after every tick. |
| `--dump` | Include the paint, segments and patch guides in the JSON report. |
| `--play` | Open the window. Use 1 and 2 for scenes, P for pause, V for view, R for reset and H for the panel. Loop repeats five seconds. |
| `--mcp-port PORT` | Serve MCP during play. The default 0 chooses a free port. Read the URL on stderr. |
| `--guides` | Draw bone and guide lines on screen or in the saved picture. |
| `--screenshot` | Write the final frame and metrics to `foliage/field.png` and `foliage/field.json`. |
| `--save-paint` | Write `foliage/grass.json`. |
| `--out DIR` | Select the output root. The default is `./genos-debug`. |
| `-h`, `--help` | Print usage. |

## Probes and checks

Use `scene.foliage_stats` with `{"dump":true}` to read segment endpoints,
parents, damage, point impulse and chassis energy thresholds (`break_j`),
`stump`, `cut_from`, the wind sample, patch corners and guide
offsets. `roots` counts visible-ground roots before frustum culling.
`max_bend` is a fraction of rest length. `step_us` times the last CPU step.
The viewer excludes drawing from that time. A missed hit returns an error.
Snapshot before experimenting, then restore to compare the same tick.

| Failure to check | Reproduction and evidence |
| --- | --- |
| A body between guides has no effect, or work scales with strand count | `cargo test -p genos-foliage` checks local pressure, recovery and matching offsets with 1 and 10,000 roots. It also checks isolated fork breaks, fallen wood and frame-rate changes. |
| Painting over unloaded terrain breaks the next load | The grass tests cover an over-budget stroke on absent ground and count height queries after repainting. |
| Thinly scattered grass consumes all draw slots | `cargo test -p genos-render --lib a_sparse_field` fits a 64 m radius disc at one blade per square metre, checks every guide and checks hidden draws upload none. |
| Guides move in a dump while the screen stays still | `cargo test -p genos-render --test gate_presented --features knockout strand_guides -- --nocapture` reads the presented tips and roots. With `GENOS_KNOCKOUT=strand_bend` the same command must fail. |
| A car tunnels through wood or breaks a trunk at a joint | `cargo test -p genos-editor --bin genos-editor terrain_foliage` checks a 10 m/s impact at 10, 30, 60 and 120 frames/s, stump height, stopping, reversing, sliding, wall order and two trunks within one step at 34 m/s. |

## Limits and decisions

A field reserves at most 100,000 painted roots including unloaded ground.
The renderer groups up to 32 patches per draw. Each blade uses nine
resident vertices. Geometry, overdraw and memory still scale with root count
and share the scene's draw and shape budgets. A tree has its own mesh.
Foliage receives lighting and currently contributes no traced occlusion.
Terrain changes reproject paint on the frame thread. A fallen assembly
rests on a horizontal plane at the tree base. The [editor car](editor/README.md#vehicle-contacts)
uses two-way contact with standing wood. Cut stumps and fallen assemblies
do not block vehicles. A plain sphere `Contact` only drives vegetation. The [world plan](world/plan.md) still covers
biome scatter, masks, distant impostors and large-world streaming.

## Networking

The following contract is planned. The current implementation runs locally.

- Replicated state includes wind velocity, gust, seed and tree breaks with the segment ID, cut fraction, impulse and tick. Terrain paint and tree placements are scene content.
- Authority belongs to the server for wind, breaks and vehicle impulses.
- Clients interpolate the vehicle and replay confirmed breaks. Prediction and rollback exclude cosmetic guide and branch motion.
- Determinism relies on seeded placement and explicit time. Network peers need no bitwise pose agreement.
- A headless server can step tree contacts without a renderer and omit grass. The debug viewer can also replay both systems without a window.
