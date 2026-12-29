# Physics

The physics step moves bodies. It applies gravity, a move wish, contact, and springs.

## Goal

A game can simulate a falling mass, a bounce, a hit between two masses, friction, and one spring. A capsule, a box, and a simplified mesh take part in that hit.

## Intent

Gravity is `GRAVITY`, along -Y. A body has no air drag of its own. An aircraft payload adds lift, drag, and thrust on that chassis. `step` takes a world and a time step and updates that world in place. The first step may size the contact lists. A later step does not allocate.

Each body has a motion quality. `Discrete` is the default and resolves an overlap that already exists. `Speculative` grows the contact distance by `min(speed * dt, speculative margin)` before the move, and the solver stops that approach. The default margin is 0.25 m. `Swept` runs time of impact on the pairs whose bounds meet that body. The advance is `gap / (|v_a − v_b| + |ω_a| r_a + |ω_b| r_b)`. `angular_velocity` is world-space, radians per second. `r` is the bounding radius. There is no scale factor. A pair whose relative travel over the tick exceeds the smaller bounding radius advances in slices of at most that radius. The loop stops at a 1 mm gap or when the tick is used. After 16 advances with the gap still above 1 mm, the pair stays at the last safe time and `toi_failed` increments. Pairs past `swept_pair_cap` (default 8) use the speculative margin for that tick and increment `toi_deferred`. Bodies that are not in a swept pair keep the one integration.

When `motor` is set, the step copies `wish.x` and `wish.z` into the velocity before contact. Contact then removes the part of that wish that points into a surface.

Contact restitution is the larger value on the two bodies. Friction is the larger value too. A spring pushes while the body is closer than `rest_length`. It does not pull. Rest compression on a vertical spring is `mass * -GRAVITY.y / stiffness`.

A breakable starts as one body from a cooked `.gfract` asset. Chunks are not bodies until a bond's health reaches 0. `apply_damage` is the one call, whether the amount is a contact impulse or a game value. At health 0 the unsupported leaves spawn with the intact body's linear and angular velocity. A chunk that can still walk a live bond to `WORLD` stays inside the intact body, and that body stays static. Children of a still-supported parent stay unspawned. A spawned chunk under 0.02 m³ is debris. Debris does not collide with debris. It sleeps after 0.1 s under 0.4 m/s. Past `debris_budget`, the smallest asleep debris are tombstoned in place so later body indices do not move. `allow_slice` stays false. `step` does not slice. There is no fixed-joint solver, so a remaining bond between two dynamic chunks does not pull them together. A contact impulse on the intact body is applied to the largest non-world bond. Chunk-versus-chunk contacts do not call `apply_damage`. A world bond has no face, so its health is `health_per_area * 10`.

A capsule is a segment along local Y plus a radius. `half_height` is the segment half-length. A box uses `half_extents` on the local axes. `orientation` aims the capsule segment and the box. The step turns `orientation` only when `angular_velocity` is non-zero: `dq/dt = ½ ω q`, after an implicit gyroscopic step in the body frame so a free spin does not gain energy. Contact writes a torque. Each narrow-phase hit carries up to four world-space points. A hull-versus-hull edge axis keeps the one point between the two edges and corrects by that separating-axis depth. A face clip of that axis returns a polygon. Sample penetrations clamp at 0, and the anchor refresh then stores that 0 in place of the separating-axis depth. A pose can keep one sample's depth, so the clip is still present and the support fallback does not run. Face clipping stays on a face axis. The normal impulse uses `v + ω × r` and the body-frame inertia rotated into the world. Friction is two tangent rows at the point, clamped to a Coulomb box. Restitution applies only when the closing speed is above 1 m/s. Position correction moves the centres and does not change velocity. A dynamic body with no spring and no motor sleeps after 0.5 s under 0.12 m/s and 0.25 rad/s, even if a neighbour is still awake. An aircraft with finite fields and a positive throttle whose thrust is a finite non-zero force wakes that chassis and the rest of its island before gravity, and holds it awake the same way. It does not set `motor`. A closed, zero, negative, or non-finite throttle does not wake and does not hold. Bodies that were in contact share an island id. `wake` and `set_position` wake that island. A contact faster than 0.25 m/s or 0.4 rad/s wakes the sleeper it touches and leaves the rest of the island asleep, so a settled pile is not thawed by one restless cube. Holding every contact awake until the fastest body is calm matches sleep disabled. A frictionless yawed hull pile then keeps the overlap's normal impulse as horizontal speed and is about 3.6 m/s at 4 s. The resting-pile scene sets friction to 0.6, and that run stays under 0.5 m/s with sleep off. `remove` does not. Asleep bodies are not integrated and are not solved. Statics live in one AABB tree and dynamics in another. `insert_many` builds those trees in one pass. Object layer 0 is static, 1 is dynamic, 2 is debris, and debris does not meet debris. Rotational energy is `½ ωᵀ I ω` with `I` diagonal in the body frame. A box uses `Ixx = m/3 (hy² + hz²)` on the half extents. A sphere uses `2/5 m r²`. A mesh uses the volume integral of its convex pieces.

`Shape::from_triangles` builds a mesh collider before the step. A convex mesh becomes one hull of at most 12 vertices. A concave mesh is split into at most 6 boxes, so a hole in the source stays open. Contact tests those pieces. The pieces stay on the occupied volume.

## Code

The crate is `crates/physics`, package `genos-physics`.

- `Body`, `World`, `Spring`, `Shape`, `MotionQuality`, `Presence`, and `step` are in `src/lib.rs`.
- `rotorcraft::Flight` advances a governed rotor and airframe without a window or a world. Supply the loaded `Drive`, `Airframe`, `RotorSpec` and `CyclicSpec` to `Flight::running`. For each fixed tick, use `step_supported` while parked or `step_free` in flight. The latter returns gravity plus main rotor acceleration for landing calculations. The game supplies controls and resolves contact and damage. At a fixed tick boundary, pair `Cyclic::state` and `Cyclic::restore` with the same airframe calibration. Saving just the tilt loses pending mouse travel and angular rates. Run `cargo test -p genos-physics cyclic_resume` for a mixed stick and mouse restart.
- A vehicle is in `src/vehicle.rs`: `Vehicle`, `GroundContact`, `Wheel`, `WheeledGround`, `Drive`, `Aircraft`, `Thruster`, `SpaceCraft`, `WidePos`, `Orbit`. `chassis_rest_world` builds the G1 fixture. `locked_wheel_world` builds the P28 slip fixture. `first_gear_world` builds the P29 gearbox fixture. `aero_trim_world` builds the A1 fixture. `gear_miss_world` and `gear_plane_world` build the T1 fixtures. `thruster_world` builds the S1 fixture. `circular_orbit_world` builds the S2 fixture.
- [Water](water.md) adds disjoint displacement boxes to any dynamic body. The step samples each box before gravity and resolves persistent wet contacts before integration. `Water::ocean_only` lends the renderer the mean level, depth and wave list only when there are no local overrides. Physics always samples the original regions on the CPU. `sample_with_compression` exposes the area loss from that same solve for shading. Lake and river samples return zero area loss.
- On a [moving river](water.md#river-motion), the step records each wet hull's wake after resolving the bodies. Every hull samples the same history on the next step. A change to the history invalidates prepared buoyancy queries even if pose, clock and region match.
- [`WaterThread`](water.md#live-simulation-thread) schedules a client's fixed ticks on a dedicated CPU thread. Its callback owns the whole interacting body set so that contacts and buoyancy read the same pose.
- For worlds stepped directly, `WaterThread::serve` can prepare the next buoyancy queries. Cloning `Water` shares the regions. Adding a region gives that copy its own geometry and clears its connection to the worker. Colour and clarity remain independent.
- `WindSea::waves(depth)` builds the [wind-driven ocean](water.md#wind-at-sea) once. Pass the result to `Water::add_ocean`. Run `cargo test -p genos-physics --test water wind_and_fetch` to check direction, height, speed and the steepness limit.
- `Water::appearance(sample.region)` returns the [scattering color and clarity](scene.md#water-regions) of the sampled region. `Water::set_appearance` rejects an unknown index or invalid value and preserves the previous appearance. `Water::same_columns` compares the geometry, flow and waves that affect physics. Appearance changes leave the water samples and hull forces unchanged. Run `cargo test -p genos-physics --test water appearance` to check the limits and wave samples.
- Contact is in `src/contact.rs`. The pair list comes from `src/broadphase.rs`. Debris-debris pairs are dropped by the layer table.
- `src/explosion.rs` distributes a single radial impulse to a world or a collection of game-owned bodies.
- `src/point.rs` accepts contact points from a caller. It shares the impulse and rotation calculations in `src/solver.rs` with `step`.
- Islands and sleep are in `src/island.rs`.
- Speculative contacts, the GJK gap, and swept time of impact are in `src/ccd.rs`.
- Hot-swap, `apply_damage`, debris sleep, and the debris cull are in `src/destruction.rs`.
- The cook is `crates/fracture`, package `genos-fracture`. `cook`, `Asset`, and `CookRequest` are re-exported from this crate. See [fracture.md](fracture.md).
- Mesh build is in `src/mesh.rs`.
- `GRAVITY` is `(0, -9.81, 0)`.
- `World.bodies` is a `Vec`. The crate does not cap the body count.
- `MAX_HULL_VERTS` is 12. `MAX_MESH_PIECES` is 6.

## Game use

Create a world with `World::new(GRAVITY)`. Insert each body with `World::insert`. Call `step(&mut world, dt)`. The world is updated in place. Read `position`, `orientation`, and `velocity` on `bodies[..count]`.

After contact and any origin or destruction changes, a live world sends its final hull poses, boxes, origin and water time to the water worker. The worker samples the 16 columns per box. The next step uses those samples only if every input still matches. A busy worker, a missing result or a changed input makes the solver sample inline without waiting. Drag and contact always use the current velocities, including a new thrust impulse. No worker advances a direct caller's clock. The queue holds one pending and one finished batch. A headless world with its own regions has no worker.

Run `cargo test -p genos-physics --test buoyancy live_queries` to compare all bodies and water loads with a serial world after steering impulses, teleportation, rebasing, time changes, volume edits, rotation and a new lake. `WaterThread::buoyancy_batches` reports how many batches completed and how many the solver used.

Emit one `Explosion::new(center, radius, impulse_ns)` on the tick of a rupture. Supply world metres and an impulse in N·s (force integrated over time). Call `world.explode(&blast, &[source])` to keep the source body's existing momentum. A live dynamic body in range takes the impulse at its centre of mass and wakes. Each body gets a velocity change equal to the impulse divided by its mass. Strength drops linearly from the core to zero at the outer radius. Use `with_core_radius` for a full-strength inner region or `with_reflection` for a second impulse along a surface normal. Only reflection contributes at the exact origin.

For game-owned assemblies, implement `ExplosionTarget` and call `blast.apply(targets, excluded)` with a keyed iterator of mutable targets. Pass each independently moving body once. The exclusion list can identify a single body or a group. Each call returns the number pushed. The query uses centre distance. The caller supplies any shielding exclusions and handles damage separately.

For contacts from a terrain query, use `genos_physics::point::Contact` outside `step`. Measure each arm from its body's center of mass to the contact in world axes. Compute the offset before narrowing a wide position to `f32`. For a static plane, use `Vec3::ZERO` as its arm.

1. Set friction and restitution on the bodies. Point the unit normal from B to A.
2. Create each contact with `Contact::new(&a, &b, arm_a, arm_b, normal)` before the first velocity iteration. The contact stores the rebound speed and friction coefficient.
3. For each iteration, call `contact.solve(&mut a, &mut b)` once per contact in a fixed order. Reuse the same contacts until the next time step.
4. Read the net impulse in N·s from `contact.normal_impulse`. The separate `Body::normal_impulse` belongs to `step`.

The point solver changes linear and angular velocity. Static, sleeping and inactive bodies act as fixed supports. The caller handles penetration correction, translation and sleep. `Body::advance_rotation(dt)` advances angular velocity and orientation for `dt` seconds without translation.

For an attachment, `Body::velocity_at(arm)` includes rotation. `Body::inverse_effective_mass(arm, direction)` gives the speed change along a unit direction per N·s in that direction. `Body::apply_impulse(arm, impulse)` applies a world impulse in N·s at that attachment.

For pneumatic contacts, call `genos_physics::tyre::Tyre::capacity` with a wheel's positive normal load in newtons, the dry surface coefficient, water depth in mm and speed in m/s. Both axes share `limit_n`. The tyre's reference load sets the scale. With positive sensitivity, increasing normal load gives diminishing returns until the configured saturation load. The suspension still carries the full load. Run `cargo test -p genos-physics --lib tyre::tests` to check unequal loads, saturation, zero contact and grip recovery.

The curve approximates [measured load sensitivity](https://www.mdpi.com/2076-3417/15/22/12269). The water term follows the [observed effects of pressure, tread, load and film depth](https://ntrs.nasa.gov/citations/19740003931). Its lift fraction estimates how much load the water carries. The coefficients are tuning inputs for games. This approximation has no fluid flow, heat, wear, tyre failure or soil deformation.

For a character, set `motor` and write the desired horizontal velocity in `wish`. Use `Body::capsule`, `Body::cuboid`, or `Body::mesh`. Build a mesh with `Shape::from_triangles` or `Body::mesh`. `contact_faces` reports the reduced face count.

For a bullet whose gap at the start of the step is inside the margin, set `motion` to `MotionQuality::Speculative`. `World.speculative_margin` is the cap, 0.25 m unless a caller changes it. For a ship, set `motion` to `MotionQuality::Swept`. `World.swept_pair_cap` is the pair cap, 8 unless a caller changes it. `step_stats.ccd_applied` is true when any body is speculative or swept. `step_stats.toi_failed`, `toi_deferred`, `pair_slices`, and `dynamic_pair_impulses` are the counters for that step.

The [editor rolling tyre](editor/README.md#rolling-tyres) uses
`tyre::Response::step` on one contact per wheel. The two-load parameter
format follows [TMeasy](https://api.projectchrono.org/wheeled_tire.html).
This approximation uses a rational rise and smooth fall on each axis,
then scales both forces into one friction circle. A bounded implicit
solve balances spin against contact torque. At brake lock the friction
opposes travel. A wheel in the air keeps its spin and exerts no force.
Run `cargo test -p genos-physics --lib tyre::` for the load sweep,
combined force limit and forward and reverse lock recovery. This is local
preview state. The separate `Vehicle` payload and network contract are unchanged.

For a wheeled chassis, insert one dynamic body and push a `Vehicle` whose `chassis` is that index. Set `ground` to `GroundContact::Wheeled` with four `Wheel` rays. `direction` is in the chassis frame. `step` casts each ray against a plane or a box, excluding the chassis, and pushes a spring-damper along the ray. It does not set `Body.spring` or `Body.motor`. `step_stats.wheel_rays` is the cast count. A sleeping chassis casts 0. `chassis_rest_world` is the 1 200 kg fixture.

For an aircraft, set `aircraft` and leave `ground` and `space` empty. Forward is local +X. `q = 0.5 * air_density * speed * speed`. Lift is `cl * q * wing_area` along world +Y. Drag is `cd * q * wing_area` with `cd = cd0 + induced * cl * cl`, along `-velocity`, and it is zero when that speed is zero. Thrust is `throttle * thrust_max` along local +X. All three act at the centre of mass, so the aircraft adds no torque. The ADR's `speed = |v|` is the chassis velocity from before this step's gravity increment. `apply_forces` has already added `gravity * dt` when the sample runs, so the code subtracts that increment. The trim identity uses that pre-increment speed. The thruster and the ground push run after that sample, so neither is part of `|v|`. A sleeping chassis with finite fields and a positive throttle whose thrust is a finite non-zero force wakes, with the rest of its island, before gravity, so the ignition step integrates both. A closed, zero, negative, or non-finite throttle leaves the sleeper asleep and does not hold an awake chassis. `Body.motor` stays unset. `aero_trim_world` stores the `f32` trim where lift equals weight and thrust equals drag at 50 m/s.

For gear on that aircraft, set both `aircraft` and `ground`. Force order is aircraft, then space, then ground. `gear_miss_world` is the A1 aircraft with four rays of `max_length` 0.5 and no plane, so the pose matches the aircraft and `wheel_rays` is 4. `gear_plane_world` is the 1 000 kg chassis on the G1 plane at 20 m/s, with `sleep_time` 10. `cl` stays the A1 constant and `thrust_max` is the drag at 20 m/s. The springs carry the weight the wing does not. The 0.02 m height window also contains that chassis with the wing off. `a_lifting_wing_holds_the_gear_above_the_wing_off_chassis` matches the lifting rest and the wing-off rest to the damper equilibrium after gravity and lift. An idle space payload does not change that chassis. A live thruster does.

For a spacecraft, set `space` to a `SpaceCraft` with `count` live `Thruster`s. Force is `throttle * max_force` along the chassis-frame direction, rotated into the world. Torque is `r × F` at the chassis origin. The chassis integrates that wrench, then the existing gyroscopic step runs. Gravity stays `World.gravity`. The S1 fixture sets gravity to zero. A thruster with `throttle > 0` keeps the chassis awake the way a motor does, and it does not set `Body.motor`. A chassis that is already asleep wakes, with the rest of its island, when a live thruster has `throttle > 0` and a finite non-zero force. The wake runs before gravity and before the wrench, so that step integrates both. A closed, zero, or non-finite thruster leaves the sleeper asleep. `thruster_world` is the 1 000 kg offset fixture.

For a wide orbit, set `SpaceCraft.orbit`. The linear state is `f64` position, `f64` velocity, and `GM`. Velocity Verlet advances it with `a = -GM r / |r|³` plus the live thrusters' world force over mass. Uniform `World.gravity` is not added to that chassis and is not cleared for any other body. The gyroscopic step still owns the torque. After that step, and again after contact, the chassis linear pose and linear velocity are the wide state minus `World.origin`, narrowed to `f32`. A subnormal metre becomes zero. A contact does not keep a second linear pose. A sleeping chassis is not advanced. A non-finite `GM` leaves the wide state unchanged and the pose is still rewritten from it, so the `f32` step does not walk off. `World::shift_origin` rebases `f32` poses, rewrites orbit poses from the wide state, and refits the trees. The wide state stays absolute. `circular_orbit_world` is the 1 000 kg circular fixture at `1e7` m with `GM = 3.986e14`. `genos-math` stays `f32`.

A wheel with `radius > 0` also applies a slip force in the contact plane at the ray hit, after the spring, in wheel index order. Longitudinal slip is `(omega * radius - forward speed) / max(planar speed, slip_denom)`. Forward is local +X projected onto the plane. Lateral slip is the angle from the direction of travel, `atan2(lateral speed, |forward speed|)`, so straight reverse at zero sideslip has no lateral force. The force opposes sideslip in both directions. The curve rises from 0 to `mu_peak` at `slip_peak` and falls to `mu_slide` at slip 1. `|force|` is capped by the spring load. `step_stats.tyre_contacts` counts wheels that applied a slip force. Radius 0 applies none. `locked_wheel_world` is the 10 m/s locked-wheel fixture.

A ground payload with a `Drive` integrates `omega` after that force. The torque curve is a table of `(rpm, N·m)`, linearly interpolated, held at the end samples outside the table. `gear` indexes `ratios`, which include a negative reverse, then `final_drive`. Engine speed is the mean `omega` of the driven wheels through that ratio. The open differential writes an equal share of the axle torque to each driven wheel with positive inertia. The tyre reaction is `-(slip force along the heading) * radius`. When that drive force fits in the rising part of the curve, the reaction slope is integrated implicitly so a `1/60` step cannot jump past the spin where drive and tyre balance, and the chassis slip force is evaluated at that updated spin. A wheel with no contact, or a demand past the grip, takes one explicit step. The clutch engages only when its bits are `1.0`; any other value passes no axle torque. `step_stats.drive_wheels` counts driven wheels that received a non-zero share. No drive block leaves `omega` as the game wrote it. `first_gear_world` is throttle 1, gear 0, ratio 3, 200 N·m from 0 rpm to 5 000 rpm.

For a breakable, cook the asset, then `spawn_breakable(&mut world, asset, debris_budget)`. `apply_damage(&mut world, breakable, bond, amount)` subtracts health and swaps when the bond reaches 0. `destruction_report` returns `bonds_broken`, `debris_alive`, `debris_asleep`, and `floor_penetration_m`. `allows_slice` stays false. `intact_body` and `chunk_body` are the body indices.

After `step`, `change_records` holds this tick's chunk records in `(breakable, chunk)` order: spawned, moved, slept, or culled. Empty bounds are the zero vector on both corners. `emit_change_records` defaults to true. A headless server sets it false and the list stays empty. `CHANGE_RECORDS_AWAIT_LIGHTING` is true. Lighting does not read the records. `gi_cache_dirty` stays false, so a break does not mark a global stillness hash.

## Limits

There is no island solver. A body with no aircraft payload has no air drag. G1 is the wheeled ground payload from [ADR 0040](../adr/0040-vehicle-domains.md): four rays and an explicit spring-damper on one chassis. P28 adds the plan's three-point slip curve on the same ray, as an explicit force, not a contact row. P29 adds the plan's gearbox and open differential on that chassis: the clutch is 0 or 1, and the differential writes equal torque. A1 is the aircraft payload on that same record: steady lift, drag, and thrust at the centre of mass. T1 sets those two payloads on one chassis. S1 is the space payload on that same chassis: at most eight thrusters, force and torque. S2 is one wide orbit on that space payload. It is not a gravity source, and `genos-math` stays `f32`. The ADR stays proposed. Vehicle payloads omit steering, anti-roll, Pacejka, a limited-slip differential and wide positions for every body. [Buoyancy](water.md) applies to bodies with displacement boxes. A mesh or a hull is a miss for a wheel ray. A miss stores `max_length` and applies no force. An empty vehicle list does no vehicle work and does not allocate. A large `dt` drifts from `½gt²`. A sleeping body is not integrated. A hull's inertia is the volume integral of its tetrahedra about the local origin. Position correction does not rotate.

`Discrete` still tunnels when the travel is longer than the body. `Speculative` does not cover a gap larger than the margin, so a ship at 3 000 m/s has to be `Swept`. With protection on, the metrics fixture marks the bullet speculative and both ships swept, and `tunnel_count` is 0. With protection off, the same speeds still tunnel and store no ship contact. A pair that hits the 16-advance cap counts in `toi_failed` and in `tunnel_count`. A pair past the cap counts in `toi_deferred` and can still tunnel. The knobs are `World.speculative_margin` and `World.swept_pair_cap`. The probe is `cargo test -p genos-physics --test metrics -- --fixture good` and `--fixture bad`. `ccd_in_step` is true when a body asked for speculative or swept collision. `--fixture spin` is one step of a long thin box, half extents `(0.02, 1.5, 0.02)` m, spinning a quarter turn about Z beside a block. `tunnel_count` is 1 when that block is still at rest. The closing bound's `|ω| r` term is what strikes it. `--fixture wide` is the same swept ships with centres 40 m apart, one step and no gravity. The 36 m gap needs more than one radius slice, so a time-of-impact cap of 1 counts in `tunnel_count`. `--fixture rotor` flies a 3 kg cube, half extents 1 m, at 2 rad/s about Z with no gravity. `rotational_energy_j` is `1/2 Izz ωz²` from that size and mass, 4 J.

A mesh collider is a few convex pieces, not the source triangles. Two concave meshes do not get a triangle-versus-triangle test. The piece count stops at 6. A very thin sheet can be missed by the voxel sample.

The camera calls this step from the scene crate. Lights have no collider.

`debug/physics` (`genos-physics`) is the debug binary: headless, stats only, with the ship lanes, hull edge contacts, resting pile, 10k static grid, `chassis_rest`, `locked_wheel`, `first_gear`, `aero_trim`, `gear_miss`, `gear_plane`, `thruster`, and `orbit` scenes, per-step JSON stats, bitwise replay, checkpoint restore, and the `physics_*` MCP commands. See [debug/physics/README.md](../../debug/physics/README.md). The destruction metrics probe is `cargo test -p genos-physics --test metrics`. `--fixture broken` is the overhang: seam broken at step 30, 90 steps, `debris_budget` 8. `--fixture budget` is that overhang with 12 children per chunk and `debris_budget` 1. After it settles, `debris_alive` is at most 1 and `debris_asleep` is at least 1. The ship fixtures do not print the destruction rows.

| Failure | Tunable | Probe |
|---|---|---|
| Spin bound drops the angular radius term | closing bound | `--fixture spin` `tunnel_count` |
| Time-of-impact cap is 1 | 16 advances | `--fixture wide` `tunnel_count` |
| Rotational energy drops out | box mass and half extents | `--fixture rotor` `rotational_energy_j` |
| Bond stays whole | `health_per_area`, the `apply_damage` amount | `bonds_broken` on `--fixture broken`. `an_undamaged_breakable_stays_one_body` stays at 0. |
| Supported branch spawns | support flags, the world bond | `apply_damage_spawns_only_the_unsupported_children` |
| Debris falls through the floor | contact, the debris pair filter | `floor_penetration_m` `<=0` |
| Debris ignores sleep or the budget | 0.1 s, 0.4 m/s, `debris_budget` | `--fixture budget` `debris_alive` `<=1` and `debris_asleep` `>=1`. `debris_sleeps_and_the_budget_keeps_the_largest` keeps the largest of 12. |
| `step` slices | `allow_slice` | `allows_slice` is false |
| A cull moves later bodies | tombstone in place | culled presence is `Culled`; the index stays |
| A break dirties the whole GI cache | `emit_change_records` | `a_break_emits_local_bounds_and_does_not_mark_gi_dirty`. The server probe is `the_server_emits_no_change_records`. |
| A filtered layer still solves | `World::set_layer_pair`, object layer | `pair_tests` on `debug/physics --scene layer_filter` and `a_filtered_pair_never_reaches_the_contact_count` |
| A static enters the dynamic tree | broadphase layer | `in_dynamic_tree` on `static_grid_10k`; `a_dynamic_sphere_among_ten_thousand_statics_tests_a_handful_of_pairs` |
| Batch insert diverges | `insert_many`, `refit` | `ten_thousand_batch_matches_one_by_one_positions` |
| One body in a pile wakes alone | `sleep_linear` 0.12, `sleep_angular` 0.25, `sleep_time` 0.5 | `solver_bodies`, `sleeping` on `debug/physics --scene sleep_island` and `two_piles_sleep_on_their_own_and_a_touch_wakes_one` |
| A box past an edge does not tip | contact point, inverse inertia | `a_box_past_the_edge_tips_and_one_over_the_ledge_stays` |
| A blast moves its source or leaves nearby bodies still | centre, radius, radial impulse, core, reflected impulse, exclusions, body mass | `cargo test -p genos-physics --test explosion` checks velocities, sleep and exclusions. `cargo run -p genos-physics-debug -- --scene explosion --steps 1` reports 12.5 m/s peak speed and 175.78125 J linear energy. Replace `--steps 1` with `--replay` to compare 30 steps. |
| A terrain contact loses torque far from the origin | arm, orientation, mass | `cargo test -p genos-physics --lib point::tests` checks an offset of 0.1 m at 17 km. The hit transfers 36 J to rotation. |
| A contact holds a body down or adds bounce at low speed | support mass, friction, restitution | `a_contact_releases_its_load_when_another_impulse_lifts_the_body`, `friction_limits_sliding_without_a_low_speed_bounce`, `an_elastic_hit_transfers_momentum_to_a_movable_support` |
| Crossed hull edges stay overlapped | edge point, separating-axis depth, slop 1 mm, 80% correction, four passes | `a_thin_edge_overlap_still_separates_along_x`, `a_few_ulps_of_yaw_still_separates_a_crossed_edge_overlap`, and `a_static_hull_stays_and_the_dynamic_edge_takes_the_correction`. `the_same_yaw_with_a_gap_does_not_move` stays put. `a_negligible_push_fails_the_separation_check` rejects a 1e-8 nudge. |
| Spin on a floor does not slow | tangent rows, `friction` | `a_spinning_box_on_the_floor_slows_down` |
| A hull pile jitters or never sleeps | 0.5 s, 0.12 m/s, 0.25 rad/s | `a_hull_pile_settles_and_sleeps_without_jitter`. `sleeping_bodies` on the debug step line |
| Mechanical energy grows | implicit gyroscopic step, split position correction | `mechanical_energy_does_not_grow_over_six_hundred_steps` |
| A resting stack walks off | four narrow-phase passes, centre projection | `a_resting_stack_stays_put` |
| The chassis rests at the wrong height | `hz`, wheel rest length, mass | `a_chassis_rests_on_four_springs`, `debug/physics --scene chassis_rest` |
| A parked chassis keeps casting | `sleep_time` 0.5 s | `a_parked_chassis_sleeps_and_stops_casting`, `wheel_rays` |
| A wheel ray is treated as swept collision | `MotionQuality::Discrete` | `ccd_applied`, `toi_failed`, `pair_slices` on the G1 fixture |
| A miss or a mesh still pushes | `max_length`, shape | `a_ray_that_misses_matches_free_fall`, `a_mesh_under_the_wheels_is_a_miss` |
| Two runs diverge | wheel index order | the second world in `a_chassis_rests_on_four_springs` and in `a_locked_wheel_slows_the_car_and_a_free_wheel_rolls` |
| A locked wheel does not slow the chassis | `mu_peak`, `mu_slide`, `slip_peak`, `radius`, `omega`, `slip_denom` | `a_locked_wheel_slows_the_car_and_a_free_wheel_rolls`, `debug/physics --scene locked_wheel`, `tyre_contacts` |
| A free wheel or a zero curve is braked | `omega = forward speed / radius`, `mu_peak` 0 and `mu_slide` 0 | the free-wheel and zero-mu runs in that test. The zero-mu run keeps `tyre_contacts` at 0 |
| Straight reverse gains a lateral speed | slip angle `atan2(lateral, |forward|)` | `a_matched_roll_in_reverse_stays_straight_and_sideslip_restores`. One matched-roll step keeps `velocity.z` at 0. A reverse sideslip with the curve on decays; the zero curve does not |
| First gear does not move the chassis | `throttle`, `gear`, `ratios`, `final_drive`, the torque table | `first_gear_drives_forward_and_an_open_diff_spins_the_free_wheel`, `debug/physics --scene first_gear`, `drive_wheels` |
| Wheel spin flips sign under throttle | implicit grip slope, `inertia`, `slip_peak` | `wheel_spin_stays_in_the_slip_band_without_sign_flips`. `|d omega|` stays under 2 rad/s and the final spin stays inside `slip_peak` of road speed |
| An open clutch or a free wheel still takes drive torque | `clutch` 0, the airborne wheel's ray | the open-clutch run keeps `drive_wheels` at 0. The airborne driven wheel's `omega` exceeds the grounded driven wheel's |
| Trim drift or a surprise moment | `cl`, `thrust_max`, `induced` | `a_trimmed_aircraft_holds_altitude_and_speed`, `debug/physics --scene aero_trim` |
| A non-finite wing field poisons the chassis | aircraft fields | `a_non_finite_aircraft_field_matches_a_body_with_no_aircraft` |
| A 1 N thrust under the sleep gate falls asleep, or zero thrust holds the chassis awake | `throttle`, `thrust_max` | `throttle_above_zero_holds_the_chassis_awake` |
| A sleeping aircraft never ignites | finite `throttle > 0`, non-zero `thrust_max` | `an_asleep_aircraft_ignites_at_one_newton_and_at_one_meganewton`, `a_parked_aircraft_ignites_when_the_throttle_opens`, `an_ignition_in_gravity_includes_the_first_fall` |
| Opening thrust leaves a parked ground chassis at 0 rays | wheel rays, aircraft throttle | `a_parked_ground_chassis_casts_again_when_aircraft_thrust_opens` |
| Ignition wakes another island | island id | `an_ignition_wakes_its_island_and_leaves_another_asleep` |
| A non-finite coefficient or `+Inf` throttle wakes or holds | `induced`, `throttle` | `a_non_finite_or_zero_actuation_does_not_wake_or_hold` |
| Gear that misses still pushes | `max_length` | `a_gear_that_misses_matches_the_aircraft`, `debug/physics --scene gear_miss` |
| Gear and wing settle at the wrong height or speed | `cl`, `hz`, mass, forward speed | `a_gear_on_the_plane_shares_the_weight`, `debug/physics --scene gear_plane` |
| A wing-off gear still passes that height window | `cl` | `a_lifting_wing_holds_the_gear_above_the_wing_off_chassis` |
| A spring impulse changes the aircraft sample | force order | `a_ground_push_does_not_change_the_airspeed_sample` |
| An idle thruster changes the landing chassis, or a live one does not | space payload | `an_idle_space_payload_matches_the_landing_body_and_a_live_one_adds_thrust` |
| A thruster misses force or torque | `max_force`, local position | `a_thruster_in_zero_gravity_matches_force_and_torque`, `debug/physics --scene thruster` |
| Open throttles fall asleep | `throttle > 0` | `cancelling_thrusters_stay_awake` |
| A sleeping thruster never ignites | finite `throttle > 0` and non-zero force | `an_asleep_chassis_with_an_open_thruster_wakes_and_moves`, `a_parked_spacecraft_wakes_when_the_throttle_opens`, `an_ignition_in_gravity_keeps_the_fall` |
| A sub-threshold thrust stays asleep | 0.25 m/s speed wake, `sleep_linear` 0.12 | `a_thrust_under_the_speed_wake_still_wakes` |
| A closed thruster wakes a sleeper | `throttle`, `max_force` | `a_thruster_that_cannot_push_leaves_the_sleeper_asleep` |
| Space clears gravity | `World.gravity` | `space_thrust_keeps_world_gravity` |
| An orbit leaves its radius | `GM`, wide position | `a_circular_orbit_at_1e7_metres_keeps_its_radius`, `debug/physics --scene orbit` `orbit_radius_m` |
| A coast is counted as circular | `GM = 0` | `a_zero_gm_coast_leaves_the_circular_radius` |
| The helper pulls another body | no orbit on that body | the second body in `a_circular_orbit_at_1e7_metres_keeps_its_radius` |
| The `f32` pose is not the orbit | `World::shift_origin` | unshifted pose error above 0.05 m, then the chassis pose at the origin bits |
| Uniform gravity is added to the orbit | `World.gravity` | `an_orbit_leaves_uniform_gravity_on_a_body_with_no_orbit` |
| A thruster's force misses the wide step | `max_force`, local position | `a_centre_thruster_changes_linear_momentum`, `an_offset_thruster_keeps_torque_and_force` |
| A contact keeps a second linear pose | publish after contact | `a_contact_does_not_keep_the_chassis_off_the_orbit` |
| A sleeping orbit still moves | `Body.sleeping` | `a_sleeping_orbit_does_not_move` |
| A non-finite `GM` poisons the wide state or the pose takes the `f32` kick | `Orbit.gm` | `a_non_finite_gm_leaves_the_wide_position` |
| The orbit step allocates | inline `WidePos` | `orbit_allocs=0` in `cargo test -p genos-physics --test bench` |

## Plan

The next pipeline is [physics/plan.md](physics/plan.md). That file is a plan. G1, P28's simplified slip curve, P29's gearbox and open differential, A1, T1, and S1 are trials in this step. S2 is the private orbit helper in this step. It is not the gravity field. [ADR 0040](../adr/0040-vehicle-domains.md) stays proposed.

Continuous collision and destruction are decided in [physics-ccd-destruction-design.md](physics-ccd-destruction-design.md) and [ADR 0016](../adr/0016-physics-ccd-destruction.md). That decision is accepted. Speculative contacts, swept time of impact, and the fracture hot-swap are in this step. `slice_chunk` is not.

## Networking

The step does not replicate. Gameplay networking waits ([Architecture](../architecture.md)). The contract the pipeline will meet:

- Replicated state: the sleep bit on a dynamic body, with the quantized pose when the body is awake. An asleep body with an unchanged sleep bit sends nothing. Island ids and tree nodes stay local. The `.gfract` content hash when the client has the file, otherwise the seeds, child counts, interior material, support flags, and spawn pose. Then `BondBreak { breakable, bond, amount_milli, tick }` in tick order. Awake chunk poses use the same quantized body record as any dynamic body. A slice, when allowed, replicates the plane. Asleep debris and the generated vertices stay local. Gravity sources (`GM`, clamp, influence, attachment) replicate only when that world has opted into the field. A uniform-gravity world sends the static vector and no source block. Scene-script gravity volumes stay local, like walls.
- Authority: the server runs `step` and is the only side that decides a bond broke. Clients apply the server's `BondBreak` through `apply_damage`. They do not accept one another's breaks. The server owns body state. The owning client sends input for the view body.
- Prediction / rollback: none for a breakable or a chunk. The owned view body stays the only predicted body. A client that sees a chunk pose before it has spawned that chunk applies `break_baseline` first.
- Determinism: one process, `step` on one thread, fixed `1/60` s, the same `.gfract` bytes, seed order, and bond order. `step_parallel` may run on the server only after it hash-matches `step`. The wire compares quantized poses and bond ids. Cross-platform bit identity is not required.
- Headless server: `step` and the sim subset. No window, no Vulkan device. The server sets `emit_change_records` false and builds no change records. The client builds them after the step. Lighting does not consume them yet.

Vehicle contract, copied from ADR 0040. The codec is not in this step. Gameplay networking still waits.

- Replicated state: the chassis uses the same quantized pose and velocity as any dynamic body. G1 adds each wheel's suspension length as `i16`. A1 adds throttle as `i16`. S1 adds each thruster throttle as `i16`. S2 keeps the wide position, the wide velocity, `GM`, and the origin local. Contact scratch, slip, the lift sample, and the thruster force stay local. P28 stores wheel `omega` on the wheel. The slip ratio, the slip angle, and the slip force stay local. P29 stores `gear` as `i8` and derives engine rpm from the driven wheels. The torque table stays local. This stage does not quantize `omega`, `gear`, or rpm. Sea is absent, so draft and drag are not on the wire.
- Authority: the server runs `step` and owns the chassis pose. The owning client sends input. Clients do not accept one another's vehicle state.
- Prediction / rollback: none. A driven chassis is interpolated. Predicting it would roll back contacts with the world.
- Determinism: one process, `step` on one thread, fixed `1/60` s, aircraft then space then ground. Two runs match bits. The wire compares quantized values. Cross-platform bit identity is not required.
- Headless server: the same `step`, no window and no Vulkan device. `debug/physics` is already that path.

## Decisions

- [ADR 0007](../adr/0007-native-calls-go-to-the-system-and-vulkan.md) keeps this step in the repository. There is no physics middleware crate.
- [ADR 0033](../adr/0033-physics-scale-broadphase-and-sleep.md) is the layered broadphase and island sleep. Departures from the AABB-tree paper and from Box2D's rotations are in that ADR.
- [ADR 0034](../adr/0034-rotational-contact-solver.md) is the rotational contact solver. Joints, rolling friction, and a full island solver stay out of that decision. It does not define a vehicle.
- [ADR 0040](../adr/0040-vehicle-domains.md) is the vehicle proposal: ground, aircraft, and space payloads on one chassis body. Status is proposed. G1, the wheeled ground payload, P28's three-point slip curve, P29's gearbox and open differential, A1, steady aircraft lift, drag, and thrust, T1, gear on that aircraft, S1, the thruster force, and S2, the wide orbit, are in this step as trials. [Sea buoyancy](water.md) uses displacement boxes on the chassis.
- [ADR 0016](../adr/0016-physics-ccd-destruction.md) is the continuous-collision and destruction decision. The departures from that design's papers are named in [the design](physics-ccd-destruction-design.md). This step adds these: supported chunks stay in the intact static body, culled debris are tombstoned, the intact contact impulse hits the largest seam, and a world bond's health is `health_per_area * 10`.

### Material at a solid impact

Pass the triangle ID in `Trace::stopped_by` to `Obstacles::solid_material` on the same obstacle set. The result is the glTF primitive's material name when available. Use it for impacts on solids such as roofs above a road. Ground tags and wheel contacts remain independent. Run `cargo test -p genos-terrain --test solid_material` to check multiple models and unnamed triangles after the tree build.
