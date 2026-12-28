# B15 low-poly head budget

The complete base mesh can use up to **10,000 quads** (20,000 triangles
after triangulation). Count the scalp, neck, both ears and their roots,
globes, sockets, nasal passages and mouth interior. Count before preview
subdivision. Keep [B14](dunlin-b14.md) at 4,092 quads as the control.
That leaves 5,908 additional quads for B15.

Spend the first increase on the ear rim, inner cartilage, bowl, lobe and
attachment to the skull. Then refine the lower lids, diagonal cheek flow
and lip corners. Check each change in matched views and poses before
allocating more faces. Leave unused capacity when detail stops helping.

## Acceptance checks

- Run the native mesh check with a 20,000-triangle limit on every B15
  target. Verify the quad count separately. Keep the B13 and B14 tests
  at their original budgets.
- Run the [ear comparison](dunlin-b10.md) separately from the facial
  depth check. With the B10 registration, B14 scored 7.46 mm front
  oblique, 8.09 mm below and 7.40 mm rear oblique. It missed 2,340 of
  6,384 front-oblique rays. Require lower error with no additional
  misses in each view. Inspect both ears and the rear attachment.
- Repeat the [B14 pose checks](dunlin-b14.md#measurements) at the same
  jaw gap. Compare eye closure, corner stretch, intersections and visible
  folds on the cage and after one subdivision. Report face and ear scores
  separately. Neither score measures the complete head.
