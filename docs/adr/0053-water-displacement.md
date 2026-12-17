# 0053. Apply water forces to rigid bodies

Status **Proposed**. The implementation is a trial. [ADR 0040](0040-vehicle-domains.md#sea) left sea open.

## Context

A boat needs a draft, a response to uneven deck loads and contact with other bodies.
A bridge can be directly above a navigable channel. A ground hit cannot identify its surface.
[W10](../systems/world/plan.md#w10-water-roads-and-weather-hooks) reserves water content.
[ADR 0019](0019-reflections.md) specifies Gerstner waves and a shore limit.

## Proposal

Use a shared world-space column query in the headless physics crate.
A level and a positive depth define a fixed bed. Ocean displacement changes the column height.
Channel point order sets the direction of flow. Content supplies the depth independently of the collision scene.

Let a game attach one or more disjoint, sealed boxes to a dynamic body.
The existing collider still owns mass, inertia and contact.
Each box uses two-point Gauss quadrature on each half of both horizontal axes.
Clip each of the 16 local Y columns to the water interval sampled at its midpoint.
This integrates a level upright box exactly. It approximates a tilted box on a curved surface.
Apply the displaced water's weight at each wet centroid. Sum the forces and moments from one pose.

The reference in ADR 0040 uses quadratic drag at the center of mass.
This trial uses velocity relative to water at each wet centroid, including angular velocity.
Scale drag area by the wet fraction. Add vertical damping proportional to displaced mass to settle small oscillations.
Limit each drag impulse to its share of the impulse that stops relative motion along the force.
These changes produce angular drag. They preserve the reference box's linear results at 60 Hz.

The [point solver](0034-rotational-contact-solver.md) resolves a supported load before the position update.
Recheck the previous candidate pairs against live shapes and layers. Only dynamic pairs with a wet body qualify.
Keep that contact awake. The regular contact pass still handles new impacts.
Without the early solve, a crate drifts down the tilted deck each tick or sleeps in midair.

## Limits

Fresh water has density 1,000 kg/m³. Gravity points down the Y axis.
The bed clips displacement. A game supplies a collision shape for grounding.
The boxes describe displaced volume, so a flooded hull needs a change to its boxes.
No hull pressure mesh, fluid grid, planing, engine, rudder or swimming controller is part of this trial.
See [Water](../systems/water.md) for the public calls, checks and networking contract.
