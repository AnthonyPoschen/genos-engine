# Suspended props

A released prop can swing against equipment and stay within reach of the hand. The game supplies the rest pose and contact shapes.

## Game use

Use `genos_scene::suspended::Suspended::new` with the prop's pose and linear velocity at release.
Set `angular_velocity` in radians per second if the prop turns at release.
Keep this state per prop. A copy captures the pose and both velocities for replay.

Call `step` once per animation update. Supply elapsed seconds, a target pose, gravity minus parent acceleration and a `Suspension`.
Read `pose` before computing grip positions for hand IK. All distances use meters.
All frames have unit scale. Positions and velocities use the animated parent's frame except where specified.

| Input | Effect |
| --- | --- |
| `anchor`, `mount`, `length` | The tether pulls when the distance from the anchor to the prop's local mount exceeds the length. |
| `travel`, `angle` | Maximum displacement on each axis and maximum turn in radians from the target. |
| `stiffness`, `damping` | The spring pulls toward the target. Higher damping reduces swing. Start with 100 per second squared and 16 per second. |
| `spheres`, `boxes` | Spheres in the prop's frame contact axis-aligned boxes in the parent's frame. Supply ordered box bounds. |
| `ground` | An optional plane supports the spheres. Its unit normal points toward clear space. Its offset is the signed distance along that normal. |

## Limits

The solver caps elapsed time at 100 ms and divides it into steps of at most 1/120 second.
Each step uses a damped spring and up to four passes over the constraints.
The radius of the prop determines an approximate moment of inertia.
Each contact moves and turns the prop and removes inward velocity at the contact point.
The prop exerts no force on the character.

Start clear of obstacles. Contacts use discrete samples and the nearest face inside a box.
Fast travel can miss thin obstacles. Conflicting constraints can leave gaps or penetration.
Contacts take precedence over the travel limits and tether in the last pass.

## Probe

Run `cargo run -q -p genos-animation-debug -- --suspended`.
A 2-second release at 60 Hz exercises a tether, a box under one tip and a support plane.
The reference run reached 0.09939 m of lateral travel and settled at 0.00017 m/s.
The difference in tip depth was 0.03730 m. The tether stretch and final contact gaps were below 0.00001 m.

| Probe | Failure to check |
| --- | --- |
| `peak_x_m`, `speed_m_s` | Excess travel or persistent swing after release |
| `stretch_m` | Peak tether extension past its limit |
| `box_gap_m`, `floor_gap_m` | Positive separation or negative penetration at rest |
| `tip_delta_z_m` | A flat prop despite an obstacle at one end |

## Networking

- Replicated state. The prop adds no replicated state.
- Authority. Each client owns the visual pose. The server retains gameplay authority.
- Prediction / rollback. The visual pose needs no rollback.
- Determinism. The same inputs, time steps and contact order reproduce the pose in one process.
- Headless server. The server can skip the visual solver.
