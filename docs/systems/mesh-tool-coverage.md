# Mesh tool coverage

How many of the mesh operators we may need are implemented in the kernel (`crates/meshkernel/src/document.rs`, about 125 command and selection names). The list covers Blender Edit Mode operators, modifiers we'd want as one-shot operators, sculpt brushes and tools, and needs from our modelling retros.

Status: **done** (a command does it), **partial** (part of it, or by a workaround), **missing**. Priority per subject: H high, M medium, L low. Subjects: the Marine, then the generic test subjects (body, face, car, tree, gecko, fan, spaceship).

The `mesh-editing` skill uses this catalogue as its map from detail type to tool: find the detail's operator here and use its command.

## Selection

| Operator | Status | Command | Marine | Body | Face | Car | Tree | Gecko | Fan | Ship | Note |
|---|---|---|---|---|---|---|---|---|---|---|---|
| Select all / none / by id | done | `select by all, none, ids` | H | H | H | H | H | H | H | H |  |
| Box / sphere / ellipsoid region | done | `select by box, sphere (radius [rx,ry,rz])` | H | H | H | H | H | H | H | H |  |
| By normal (facing) | done | `select by normal` | H | M | H | H | M | M | H | H | intersect with a region |
| Edge loop / edge ring | done | `select by loop, ring` | H | H | H | H | M | H | H | H |  |
| Grow / shrink / linked | done | `select by grow, shrink, linked` | H | H | H | H | H | H | H | H |  |
| Boundary (open border) / non-manifold | done | `select_boundary, select by boundary, non_manifold` | M | M | H | M | L | M | M | M |  |
| Outline of a face patch / nearest outline loop | done | `select_outline, select_outline_loop` | H | M | H | H | M | M | H | H |  |
| Shortest path | done | `select by path` | M | M | M | M | L | L | M | M |  |
| Mirror selection | done | `select by mirror` | H | H | H | H | L | H | M | H |  |
| Part / object / material / bone / UV island | done | `select by part, object, material, bone, uv_island` | H | H | M | H | M | H | M | H |  |
| Saved selections | done | `selection_save, selection_load` | H | H | H | H | M | H | H | H |  |
| Select sharp edges (by angle) | missing |  | H | L | L | H | L | L | H | H | for bevels and panel seams |
| Select similar (normal, area, length) | missing |  | M | L | L | M | L | L | M | M |  |
| Select random / checker deselect | missing |  | L | L | L | L | M | L | L | M | greeble scatter, bark |
| Invert selection | partial | `select op subtract from all` | M | M | M | M | M | M | M | M | two calls |

## Edit Mode: mesh operators

| Operator | Status | Command | Marine | Body | Face | Car | Tree | Gecko | Fan | Ship | Note |
|---|---|---|---|---|---|---|---|---|---|---|---|
| Move / scale / rotate with proportional falloff | done | `select_move, select_scale, select_rotate` | H | H | H | H | H | H | H | H |  |
| Shear | done | `select_shear` | L | L | L | M | L | L | L | M |  |
| Randomize | done | `select_randomize` | L | L | L | L | M | L | L | L |  |
| To sphere / to cylinder | done | `select_to_sphere, select_to_cylinder` | M | M | M | M | M | M | H | M |  |
| Extrude region | done | `select_extrude (round_outline)` | H | H | H | H | H | H | H | H |  |
| Extrude along steps (limb) | done | `select_extrude_steps` | H | H | L | L | H | H | L | M |  |
| Extrude individual faces | done | `select_extrude_individual` | M | L | L | M | L | L | L | H | greebles |
| Inset (region / individual) | done | `select_inset_region, select_inset` | H | H | H | H | M | H | H | H |  |
| Bevel edges | done | `select_bevel` | H | L | L | H | L | L | H | H |  |
| Bevel vertices | missing |  | M | L | L | M | L | L | M | M |  |
| Loop cut (one / several) | done | `select_loop_cut, select_loop_cuts` | H | H | H | H | M | H | H | H |  |
| Knife / cut a line across faces | partial | `select_bisect (plane cut only)` | H | M | H | H | L | M | M | H | retro: panel lines, mouth line; needs a path knife |
| Bridge edge loops | done | `select_bridge` | H | H | H | M | M | H | M | H |  |
| Fill / grid fill | partial | `select_fill (n-gon only)` | M | M | M | M | L | M | M | M | grid fill missing |
| Delete / dissolve faces, edges | done | `select_delete, select_dissolve_faces, select_dissolve_edges` | H | H | H | H | M | H | H | H |  |
| Limited dissolve | missing |  | M | L | L | M | L | L | M | M |  |
| Merge (at centre) / weld by distance | partial | `select_merge, weld` | M | M | M | M | M | M | M | M | merge by distance on a selection missing |
| Duplicate / separate into part | done | `select_duplicate, select_separate` | H | M | M | H | M | M | H | H |  |
| Rip / split edges (edge split) | missing |  | M | L | M | M | L | L | M | M | hard edges, panel gaps |
| Edge slide / vertex slide | missing |  | M | L | M | M | L | L | L | M |  |
| Triangulate / tris to quads | done | `select_triangulate, select_tris_to_quads` | M | M | M | M | M | M | M | M |  |
| Subdivide selection (local) | done | `select_subdivide` | H | H | H | H | M | H | H | H |  |
| Poke faces | missing |  | L | L | L | L | L | L | L | M |  |
| Spin / screw (lathe) | missing |  | M | L | L | M | M | L | H | M | fan hub, wheels, barrels |
| Symmetrize | done | `symmetrize` | H | H | H | H | L | H | M | H |  |
| Shrink / fatten | done | `select_shrink_fatten` | M | M | M | M | M | M | M | M |  |
| Smooth vertices (laplacian, taubin, relax, to a scale, with fade) | done | `select_smooth` | H | H | H | H | H | H | H | H |  |
| Curve smooth an edge chain / round an outline | done | `select_smooth_curve, round_outline` | H | M | H | H | M | H | H | H |  |
| Variable rim profile around a loop | done | `select_loop_profile (relative)` | H | M | H | H | M | H | H | H | helix, arch lip, leaf edge |
| Recalculate normals / flip | done | `recalculate_normals, flip_faces` | M | M | M | M | M | M | M | M |  |
| Mark seams / unwrap / pack | done | `mark_seams, unwrap_uvs, pack_uvs, project_uvs` | M | M | M | M | M | M | M | M |  |
| Mark sharp / crease edges | missing |  | H | L | L | H | L | L | H | H | needed once subdivision surface exists |

## Modifiers as operators

| Operator | Status | Command | Marine | Body | Face | Car | Tree | Gecko | Fan | Ship | Note |
|---|---|---|---|---|---|---|---|---|---|---|---|
| Mirror | done | `symmetrize, mirror` | H | H | H | H | L | H | M | H |  |
| Array (linear) | done | `select_array` | H | L | L | M | M | L | H | H | rivets, vents, treads |
| Array along a curve / radial | missing |  | H | L | L | M | M | L | H | H | rivet rows on curved seams, fan blades |
| Boolean (union, difference, intersect) | missing |  | H | L | L | H | L | L | H | H | hard-surface cuts, vents, sockets |
| Solidify (thickness) | partial | `thicken_part` | H | L | L | H | M | L | H | H | whole part only; no selection or rim |
| Subdivision surface (with creases) | partial | `multires_add (no creases)` | H | H | H | H | M | H | H | H |  |
| Multires sculpt levels | done | `multires_add, multires_level, multires_apply, multires_info` | H | H | H | M | M | H | M | M |  |
| Remesh (voxel / quad) | missing |  | H | H | H | M | M | H | M | M | after booleans and heavy sculpt |
| Decimate | missing |  | M | M | M | M | H | M | M | M | LOD; tree foliage |
| Lattice / cage deform | missing |  | H | H | H | M | M | H | M | H | proportion changes on a whole part |
| Shrinkwrap (nearest, along a direction, with falloff) | done | `select_shrinkwrap` | H | H | H | M | M | H | M | M |  |
| Displace (by texture / noise) | missing |  | M | M | M | L | H | M | L | M | bark, skin pores, hull plating noise |
| Weighted normals (hard-surface shading) | missing |  | M | L | L | H | L | L | H | H |  |
| Skin (from a skeleton) | missing |  | M | M | L | L | H | H | L | L | branches, limbs |
| Curve to mesh / tube along a path | missing |  | M | L | L | M | H | M | M | M | cables, branches, pipes |
| Bend / twist / taper (simple deform) | missing |  | M | L | L | M | H | M | H | M | fan blades, branches |

## Sculpt brushes and tools

| Operator | Status | Command | Marine | Body | Face | Car | Tree | Gecko | Fan | Ship | Note |
|---|---|---|---|---|---|---|---|---|---|---|---|
| Draw | done | `brush_stroke kind draw (height)` | H | H | H | M | H | H | L | M |  |
| Inflate | done | `brush_stroke kind inflate` | M | H | H | L | M | H | L | L |  |
| Flatten | done | `brush_stroke kind flatten` | H | M | M | M | L | M | L | M |  |
| Pinch | done | `brush_stroke kind pinch` | H | M | H | M | L | M | L | M |  |
| Grab | done | `brush_stroke kind grab` | H | H | H | M | M | H | L | M |  |
| Crease | done | `brush_stroke kind crease` | H | M | H | M | M | H | L | M | lid creases, folds |
| Smooth | done | `brush_stroke kind smooth` | H | H | H | M | M | H | M | M |  |
| Clay | missing |  | H | H | H | L | M | H | L | L |  |
| Clay strips | missing |  | H | H | H | L | M | H | L | L | muscle and lip form |
| Layer (fixed height) | partial | `brush_stroke draw with height` | H | M | M | L | L | M | L | L | no per-stroke height cap |
| Scrape / fill | missing |  | H | M | M | M | L | M | L | M |  |
| Snake hook | missing |  | L | M | L | L | H | H | L | L | horns, branches, toes |
| Nudge / thumb / rotate | missing |  | L | M | M | L | L | M | L | L |  |
| Elastic deform | missing |  | M | M | M | L | L | M | L | L |  |
| Pose (rotate a limb by a pivot) | partial | `select_rotate with proportional` | H | H | L | L | M | H | L | L |  |
| Boundary brush | missing |  | M | L | L | L | L | L | L | L |  |
| Draw sharp | missing |  | H | M | H | L | M | M | L | M | wrinkles, panel lines |
| Trim (box / lasso / line project) | missing |  | H | M | L | M | L | L | M | H | hard-surface planes on sculpts |
| Mask paint / invert / blur / clear | done | `mask_paint, mask_invert, mask_blur, mask_clear, mask_selection` | H | H | H | M | M | H | M | M |  |
| Face sets | partial | `parts, saved selections` | M | M | M | L | L | M | L | L |  |
| Dynamic topology (dyntopo) | missing |  | H | H | H | L | M | H | L | L |  |
| Voxel remesh in sculpt | missing |  | H | H | H | L | M | H | L | L |  |
| Stroke spacing, falloff curve, strength by height | partial | `brush_stroke spacing, height` | H | H | H | M | M | H | M | M | no custom falloff curve |

## Retro needs and detail tools

| Operator | Status | Command | Marine | Body | Face | Car | Tree | Gecko | Fan | Ship | Note |
|---|---|---|---|---|---|---|---|---|---|---|---|
| Region focus beside the reference crop | done | `focus` | H | H | H | H | H | H | H | H |  |
| Per-region detail inventory | done | `region_set, region_tick, region_list` | H | H | H | H | H | H | H | H |  |
| Checkpoints, branch, revert, prune | done | `checkpoint, checkpoint_revert, checkpoint_prune, checkpoint_list` | H | H | H | H | H | H | H | H |  |
| Undo / redo by steps | done | `mesh_doc_undo steps, redo` | H | H | H | H | H | H | H | H |  |
| Probe the surface | done | `probe` | H | H | H | H | H | H | H | H |  |
| Feature close-up render | done | `render_view frame feature` | H | H | H | H | H | H | H | H |  |
| Reference scores and overlays | done | `reference_set, reference_score, reference_check, reference_detail` | H | H | H | M | M | H | M | M | landmark detector under validation elsewhere |
| Band / surface quality check | done | `surface_quality` | H | H | H | H | M | H | M | H |  |
| Panel line / seam groove along a path | missing |  | H | L | L | H | L | L | H | H | retro: seams; knife plus inset plus crease |
| Rivets / bolts stamped along a path | missing |  | H | L | L | M | L | L | M | H | retro: rivet rows; array along a curve |
| Greeble scatter on a region | missing |  | M | L | L | L | L | L | L | H |  |
| Stamp / alpha detail (pores, scales, bark) | missing |  | M | M | M | L | H | H | L | M | gecko scales, bark, skin pores |
| Cut-and-bridge opening (eye, mouth, nostril) | partial | `select_inset_region, select_extrude, select_bridge` | H | H | H | M | L | H | L | M | a single call that cuts and rims an opening is missing |
| Directional select by path on the surface (knife line) | missing |  | H | M | H | H | L | M | M | H | mouth line, panel lines |
| Relative-to-feature values | partial | `select_loop_profile relative` | H | H | H | H | H | H | H | H | other shaping tools still in world units |

## What the missing and partial tools solve

For each tool we lack or only half have: the modelling problem a human solves with it, and which of our own past struggles it would have made easier.

### Selection

- **Select sharp edges (by angle)** (missing): pick every hard edge of a hard-surface part at once, to bevel or crease it. *Our struggle:* Marine armour plates: hand-picking edges by box before bevels.
- **Select similar (normal, area, length)** (missing): grab all faces like the one you picked (every vent face, every tread) without boxing each.
- **Select random / checker deselect** (missing): break up a regular pattern: scatter greebles, thin out bark or scale bumps.
- **Invert selection** (partial): edit everything except a protected part in one step. *Our struggle:* two-call subtract-from-all around eye and ear edits.

### Edit Mode: mesh operators

- **Bevel vertices** (missing): round off a single corner (a box corner, a plate tip) without bevelling its edges.
- **Knife / cut a line across faces** (partial): cut a panel line, a mouth line or a clean seam across existing faces along any path, not just a plane. *Our struggle:* mouth line: the lips' slot was carved as a box, so the lip line came out rectangular with square corners.
- **Fill / grid fill** (partial): close a hole with clean quads that continue the surrounding flow. *Our struggle:* closing openings left n-gons that faceted when subdivided (nose underside).
- **Limited dissolve** (missing): strip needless edges from a flat or gently curved area before detailing.
- **Merge (at centre) / weld by distance** (partial): join a seam of near-coincident vertices in one region after a bridge or mirror. *Our struggle:* ear join seam needed a whole-mesh weld.
- **Rip / split edges (edge split)** (missing): open a gap along an edge: a panel gap, a lip parting, a clothing hem. *Our struggle:* lip line: closing the mouth needed a parting edge, not a hole.
- **Edge slide / vertex slide** (missing): move a loop along the surface without changing the shape, to place a crease or a lip border exactly. *Our struggle:* placing the vermilion border and lid crease moved the surface too.
- **Poke faces** (missing): add a centre vertex to raise a stud, rivet head or spike from one face.
- **Spin / screw (lathe)** (missing): make anything round from one profile: a fan hub, wheel, barrel, bolt thread.
- **Mark sharp / crease edges** (missing): keep chosen edges hard while the rest of the surface stays smooth under subdivision. *Our struggle:* faceting under the nose: smoothing could not keep the nostril rim sharp and the cheek soft.

### Modifiers as operators

- **Array along a curve / radial** (missing): repeat a part along a curve or around an axis: rivets on a curved seam, fan blades, teeth.
- **Boolean (union, difference, intersect)** (missing): cut a vent, socket or window into a part, or fuse two parts into one surface. *Our struggle:* neck: the neck stayed a separate flared collar instead of fusing under the jaw.
- **Solidify (thickness)** (partial): give a sheet a thickness with a rim: an ear, a fender, a leaf, a cloth panel. *Our struggle:* ears: thickening needed a whole part; the ear rim had to be built by hand.
- **Subdivision surface (with creases)** (partial): smooth a low-poly cage while keeping chosen edges crisp. *Our struggle:* faceting under the nose from the subdivided patches.
- **Remesh (voxel / quad)** (missing): rebuild even topology after booleans or heavy sculpting so detail can go anywhere. *Our struggle:* jagged inner ear folds and the faceted nose underside both came from uneven, stretched faces.
- **Decimate** (missing): cut a mesh's face count while keeping its shape (game LOD, foliage).
- **Lattice / cage deform** (missing): change a whole part's proportions smoothly with a few handles. *Our struggle:* head proportions: many overlapping proportional moves.
- **Displace (by texture / noise)** (missing): add fine surface detail from a pattern: pores, bark, hull plating noise.
- **Weighted normals (hard-surface shading)** (missing): make bevelled hard-surface parts shade flat on their faces and round on their bevels.
- **Skin (from a skeleton)** (missing): grow a tube body from a stick skeleton: branches, limbs, tails.
- **Curve to mesh / tube along a path** (missing): lay a cable, pipe, branch or hose along a curve.
- **Bend / twist / taper (simple deform)** (missing): bend, twist or taper a whole part in one move: fan blades, branches, horns.

### Sculpt brushes and tools

- **Clay** (missing): build up form in soft flat layers, like adding clay. *Our struggle:* lip and brow mass needed stacked proportional moves.
- **Clay strips** (missing): lay down muscle, lip and brow form in directional strips. *Our struggle:* full upper lip and brow ridge: point moves gave blobs, not strips with a direction.
- **Layer (fixed height)** (partial): raise an area to an exact height without stacking: a raised panel, a lip border. *Our struggle:* draw strokes stacked into ridges and bands.
- **Scrape / fill** (missing): level off peaks or fill hollows toward a plane, to clean a lumpy area. *Our struggle:* lumpy cheeks after many draw strokes.
- **Snake hook** (missing): pull out a long shape from the surface: horns, toes, branches, ear lobes. *Our struggle:* ear lobe had to be pulled with proportional moves.
- **Nudge / thumb / rotate** (missing): push the surface sideways along itself to adjust a lid or lip corner. *Our struggle:* lip corners: tucking needed a move into the head, not along it.
- **Elastic deform** (missing): grab and move a feature while the surroundings follow naturally, without tearing.
- **Pose (rotate a limb by a pivot)** (partial): bend a limb or finger at a joint with a smooth falloff.
- **Boundary brush** (missing): reshape an open border (a sleeve hem, a mouth rim) as a curve.
- **Draw sharp** (missing): cut a sharp thin line into the surface: wrinkles, lid creases, panel lines. *Our struggle:* lid creases and philtrum groove read soft or not at all.
- **Trim (box / lasso / line project)** (missing): slice a sculpt flat along a line or shape to get hard planes.
- **Face sets** (partial): group faces by part to hide, mask or select them quickly.
- **Dynamic topology (dyntopo)** (missing): add triangles only where the brush needs detail. *Our struggle:* tiny details (philtrum, cupid's bow) needed local subdivision first.
- **Voxel remesh in sculpt** (missing): reset topology mid-sculpt when faces get stretched. *Our struggle:* stretched faces under the nose and in the ear folds.
- **Stroke spacing, falloff curve, strength by height** (partial): shape the brush profile: sharp-edged, soft or flat-topped.

### Retro needs and detail tools

- **Panel line / seam groove along a path** (missing): cut an even-width groove along a path: hull panels, armour seams, a lip parting line. *Our struggle:* mouth line and any armour seam; no tool for a constant-width groove.
- **Rivets / bolts stamped along a path** (missing): place evenly spaced studs along a seam that follow the surface.
- **Greeble scatter on a region** (missing): cover a hard surface with small mechanical bits for scale.
- **Stamp / alpha detail (pores, scales, bark)** (missing): press a repeating pattern into the surface.
- **Cut-and-bridge opening (eye, mouth, nostril)** (partial): open an eye, mouth or nostril with a rim in one step. *Our struggle:* mouth came out a boxy slot; nostrils and eye openings took many calls each.
- **Directional select by path on the surface (knife line)** (missing): select the faces or edges under a drawn line: a lip line, a panel line. *Our struggle:* lip line: select by loop stops after one edge where the mouth's topology is irregular.
- **Relative-to-feature values** (partial): size every move from the feature rather than guessing millimetres. *Our struggle:* ear profile widths of 1 to 4 mm barely showed; philtrum moves too small.

## Totals

| | Done | Partial | Missing | Total |
|---|---|---|---|---|
| All operators | 53 | 12 | 36 | 101 |
| Marine priority H | 42 | 8 | 16 | 66 |

The biggest missing groups for the Marine and the spaceship are boolean, remesh, sharp-edge selection and marking, a path knife, panel lines and rivet rows along a path. For organic subjects they are clay and clay strips, dyntopo and voxel remesh, and snake hook.
