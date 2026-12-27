use super::{group_color, spacing_m, Editor, Grid, Indices, Marks, Vec3, MARK};
use genos_gizmo::{Picture, Stroke};

const EDGE_SAMPLES: u16 = 8;

#[derive(Clone, Copy)]
struct Layer<'a> {
    marks: &'a Marks,
    color: [f32; 3],
    child: Option<&'a super::Group>,
}

impl Layer<'_> {
    fn indices(&self, grid: Grid) -> Option<&Indices> {
        match grid {
            Grid::Regional => Some(&self.marks.regional),
            Grid::Detail => Some(&self.marks.detail),
            Grid::Fine(n) => self.marks.fine.get(&n),
        }
    }
}

impl Editor {
    /// Set the origins and sizes of the regional terrain packs in cell units.
    pub fn set_terrain_bounds(&mut self, bounds: impl IntoIterator<Item = ([i32; 2], [u32; 2])>) {
        self.workspace.world_grid.bounds.clear();
        self.workspace.world_grid.bounds.extend(bounds);
    }

    fn world_grid(&self) -> Marks {
        let mut grid = Marks::default();
        if self.workspace.world_grid.shown {
            for &([x, z], [width, depth]) in &self.workspace.world_grid.bounds {
                for dz in 0..depth {
                    let Some(row) = z.checked_add_unsigned(dz) else {
                        break;
                    };
                    for dx in 0..width {
                        let Some(col) = x.checked_add_unsigned(dx) else {
                            break;
                        };
                        grid.regional.insert([col, row]);
                    }
                }
            }
        }
        grid
    }

    // Keep a fixed window around the terrain hit. A single 5120 m
    // region would otherwise need over 100,000 squares at 16 m.
    fn planning_grid(&self, grid: &mut Marks, picture: Picture, size: u16) -> Marks {
        let ws = &self.workspace;
        let mut annotated = Marks::default();
        let Some(width) = ws
            .cell_m
            .filter(|_| self.cells_open() && !ws.browsing_group())
        else {
            return annotated;
        };
        let focus = ws.focus_group().and_then(|name| ws.groups.get(name));
        let limit = if ws.note_mode() || ws.pending_parent().is_some() {
            focus
        } else {
            focus.and_then(|g| ws.groups.get(g.parent.as_ref()?))
        };
        let [x, z] = self.grid_focus(picture);
        let spacing = spacing_m(f32::from(size));
        let [cx, cz] = genos_terrain::cell_at(x, z, spacing);
        let squares = grid.fine.entry(size).or_default();
        for row in cz.saturating_sub(24)..=cz.saturating_add(24) {
            for col in cx.saturating_sub(24)..=cx.saturating_add(24) {
                let cell = [col, row];
                if limit.is_some_and(|g| !g.cells.contains_at(cell, size, width)) {
                    continue;
                }
                let packs = &ws.world_grid.bounds;
                if !packs.is_empty() {
                    let [left, top] = genos_terrain::cell_origin_m(cell, spacing);
                    let region = genos_terrain::cell_at(left, top, spacing_m(width));
                    if !packs.iter().any(|(origin, count)| {
                        (0..2).all(|i| {
                            region[i] >= origin[i] && region[i].abs_diff(origin[i]) < count[i]
                        })
                    }) {
                        continue;
                    }
                }
                squares.insert(cell);
                if ws.note_mode() && focus.is_some_and(|g| g.notes.contains_key(&(size, cell))) {
                    annotated.fine.entry(size).or_default().insert(cell);
                }
            }
        }
        annotated
    }

    fn grid_focus(&self, picture: Picture) -> [f32; 2] {
        self.workspace
            .world_grid
            .focus
            .or_else(|| {
                self.grid_point(picture.ray(genos_gizmo::Pixel::new(
                    picture.width / 2.,
                    picture.height / 2.,
                )))
            })
            .unwrap_or([picture.eye.x, picture.eye.z])
    }

    fn local_grid(&self, grid: &mut Marks, picture: Picture) -> Marks {
        let ws = &self.workspace;
        let mut annotated = Marks::default();
        if let Grid::Fine(size) = ws.grid {
            return self.planning_grid(grid, picture, size);
        }
        let Some(group) = ws.focus_group().and_then(|name| ws.groups.get(name)) else {
            return annotated;
        };
        if !ws.note_mode() {
            if ws.pending_parent().is_none() {
                return annotated;
            }
            if ws.grid == Grid::Regional {
                grid.regional.extend(&group.cells.regional);
                return annotated;
            }
        }
        grid.detail.clone_from(&group.cells.detail);
        let [fx, fz] = self.grid_focus(picture);
        let mut nearest: Vec<_> = group.cells.regional.iter().copied().collect();
        let spacing = spacing_m(group.cell_m);
        nearest.sort_by_cached_key(|cell| {
            let [x, z] = genos_terrain::cell_origin_m(*cell, spacing);
            (x + group.cell_m * 0.5 - fx)
                .hypot(z + group.cell_m * 0.5 - fz)
                .to_bits()
        });
        for cell in nearest.into_iter().take(9) {
            let [x, z] = genos_terrain::cell_origin_m(cell, spacing);
            let [x0, z0] = genos_terrain::cell_at(x, z, 1.);
            let [x1, z1] = genos_terrain::cell_at(x + group.cell_m, z + group.cell_m, 1.);
            for row in z0..z1 {
                for col in x0..x1 {
                    let [left, top] = genos_terrain::cell_origin_m([col, row], 1.);
                    if left >= x && top >= z {
                        grid.detail.insert([col, row]);
                    }
                }
            }
        }
        if ws.note_mode() {
            annotated
                .detail
                .extend(group.notes.keys().filter_map(|&(size, cell)| {
                    (size == genos_terrain::CELL_M && grid.detail.contains(&cell)).then_some(cell)
                }));
        }
        annotated
    }

    fn cell_layers<'a>(
        &'a self,
        world: &'a Marks,
        annotated: &'a Marks,
    ) -> (Vec<Layer<'a>>, usize) {
        let mut layers = vec![Layer {
            marks: &self.workspace.marked,
            color: MARK,
            child: None,
        }];
        let browsing = self
            .workspace
            .focus_group()
            .filter(|_| self.workspace.browsing_group());
        let mut visible = self.workspace.visible_groups.iter().collect::<Vec<_>>();
        visible.sort_by_key(|(_, slot)| **slot);
        for (name, slot) in visible {
            if self.workspace.focus_group() == Some(name) {
                continue;
            }
            if let Some(group) = self.workspace.groups.get(name) {
                layers.push(Layer {
                    marks: &group.cells,
                    color: group_color(*slot),
                    child: browsing
                        .filter(|parent| group.parent.as_ref() == Some(*parent))
                        .map(|_| group),
                });
            }
        }
        let notes_index = layers.len();
        layers.push(Layer {
            marks: annotated,
            color: [0.25, 1., 0.48],
            child: None,
        });
        layers.push(Layer {
            marks: world,
            color: [0.88, 0.91, 0.96],
            child: None,
        });
        (layers, notes_index)
    }

    pub(in crate::window) fn cell_strokes(
        &mut self,
        height: &dyn Fn(Vec3) -> Option<f32>,
    ) -> Vec<Stroke> {
        let mut in_view = Marks::default();
        self.workspace.world_grid.focus = self
            .workspace
            .cell_m
            .and_then(|_| focus_ground(self.picture(), height));
        let strokes = self.project_cells(height, &mut in_view);
        self.workspace.world_grid.in_view = in_view;
        strokes
    }

    fn project_cells(
        &self,
        height: &dyn Fn(Vec3) -> Option<f32>,
        in_view: &mut Marks,
    ) -> Vec<Stroke> {
        let Some(cell_m) = self.workspace.cell_m else {
            return Vec::new();
        };
        let picture = self.picture();
        let ground = |point: Vec3| outline_height(picture, point, height);
        let mut strokes = Vec::new();
        let mut world = self.world_grid();
        let annotated = self.local_grid(&mut world, picture);
        let (layers, notes_index) = self.cell_layers(&world, &annotated);
        let focus = self
            .workspace
            .focus_group()
            .and_then(|n| self.workspace.groups.get(n));
        // Draw the saved perimeter over other overlays but under working marks.
        for i in (0..layers.len()).rev() {
            if let (0, Some(group)) = (i, focus) {
                let browsing = self.workspace.browsing_group();
                let color = if browsing { MARK } else { [0.36, 1., 0.83] };
                perimeter(&mut strokes, picture, &ground, group, color, in_view, &[]);
                if browsing {
                    continue;
                }
            }
            let prior = if i == 0 || i >= notes_index {
                &[][..]
            } else {
                &layers[1..i]
            };
            let layer = layers[i];
            let color = layer.color;
            if let Some(group) = layer.child {
                perimeter(&mut strokes, picture, &ground, group, color, in_view, prior);
                continue;
            }
            for (grid, cells) in levels(layer.marks) {
                let size = grid.metres(cell_m);
                let seen = seen_cells(in_view, grid);
                for &[x, z] in cells {
                    let [x0, z0] = genos_terrain::cell_origin_m([x, z], spacing_m(size));
                    if grid == Grid::Regional && i >= notes_index && self.ungrouped([x, z]) {
                        let mid = [x0 + size * 0.5, z0 + size * 0.5];
                        unassigned(&mut strokes, picture, mid[0], mid[1], &ground);
                    }
                    let corners = [
                        [x0, z0],
                        [x0 + size, z0],
                        [x0 + size, z0 + size],
                        [x0, z0 + size],
                    ];
                    for (edge, [dx, dz]) in
                        [[0, -1], [1, 0], [0, 1], [-1, 0]].into_iter().enumerate()
                    {
                        let neighbor = [x.saturating_add(dx), z.saturating_add(dz)];
                        let internal = cells.contains(&neighbor);
                        if internal && (dx < 0 || dz < 0) {
                            continue;
                        }
                        // A touching group across a perimeter shares no land.
                        let rank = prior
                            .iter()
                            .filter(|layer| {
                                layer.indices(grid).is_some_and(|prior| {
                                    prior.contains(&[x, z])
                                        || (internal && prior.contains(&neighbor))
                                })
                            })
                            .count();
                        let style = Edge {
                            color,
                            width: stroke_width(i, notes_index, internal),
                            offset: 4. * crate::widgets::px(rank),
                        };
                        let steps = if rank == 0 && picture.parallel_half > size * 8. {
                            1
                        } else {
                            EDGE_SAMPLES
                        };
                        let before = strokes.len();
                        style.draw(
                            &mut strokes,
                            picture,
                            corners[edge],
                            corners[(edge + 1) % 4],
                            steps,
                            &ground,
                        );
                        if strokes.len() != before {
                            seen.insert([x, z]);
                            if internal {
                                seen.insert(neighbor);
                            }
                        }
                    }
                }
            }
        }
        strokes
    }
}

// Screen-space strokes lack depth testing. Past the sea tangent,
// keep only samples above its sightline so peaks can rise over the horizon.
fn outline_height(picture: Picture, p: Vec3, height: &dyn Fn(Vec3) -> Option<f32>) -> Option<f32> {
    let eye = picture.eye;
    if picture.parallel() {
        return Some(height(Vec3::new(p.x, eye.y, p.z)).unwrap_or(0.));
    }
    let dx = p.x - eye.x;
    let dz = p.z - eye.z;
    let drop = super::drop_m(dx, dz);
    let y = height(Vec3::new(p.x, eye.y, p.z)).unwrap_or(0.) - drop;
    let r = super::RADIUS_M;
    if eye.y > 0. && drop > eye.y / (1. + eye.y / r) {
        let slope = (eye.y * (2. * r + eye.y)).sqrt() / r;
        if y < eye.y - slope * (dx * dx + dz * dz).sqrt() {
            return None;
        }
    }
    Some(y)
}

fn levels(marks: &Marks) -> impl Iterator<Item = (Grid, &Indices)> {
    [
        (Grid::Regional, &marks.regional),
        (Grid::Detail, &marks.detail),
    ]
    .into_iter()
    .chain(marks.fine.iter().map(|(&n, cells)| (Grid::Fine(n), cells)))
    .filter(|(_, cells)| !cells.is_empty())
}

fn seen_cells(marks: &mut Marks, grid: Grid) -> &mut Indices {
    match grid {
        Grid::Regional => &mut marks.regional,
        Grid::Detail => &mut marks.detail,
        Grid::Fine(size) => marks.fine.entry(size).or_default(),
    }
}

fn stroke_width(i: usize, notes_index: usize, internal: bool) -> f32 {
    if i == notes_index {
        3.5
    } else if i >= notes_index {
        1.
    } else if i == 0 {
        2.
    } else if internal {
        1.5
    } else {
        4.
    }
}

fn perimeter(
    strokes: &mut Vec<Stroke>,
    picture: Picture,
    ground: &dyn Fn(Vec3) -> Option<f32>,
    group: &super::Group,
    color: [f32; 3],
    in_view: &mut Marks,
    prior: &[Layer<'_>],
) {
    for (grid, marks) in levels(&group.cells) {
        let size = grid.metres(group.cell_m);
        let seen = seen_cells(in_view, grid);
        for &cell in marks {
            let origin = genos_terrain::cell_origin_m(cell, spacing_m(size));
            let before = strokes.len();
            let mut edge = None;
            for axis in 0..2 {
                for sign in [-1, 1] {
                    let mut adjacent = cell;
                    adjacent[axis] = adjacent[axis].saturating_add(sign);
                    if marks.contains(&adjacent) {
                        continue;
                    }
                    let mut start = origin;
                    if sign > 0 {
                        start[axis] += size;
                    }
                    exposed_segments(start, axis, sign, grid, group, |from, to| {
                        let style = edge.get_or_insert_with(|| {
                            let rank = prior
                                .iter()
                                .filter(|layer| match grid {
                                    Grid::Regional => layer.marks.regional.contains(&cell),
                                    Grid::Detail => {
                                        layer.marks.contains_at(cell, 256, group.cell_m)
                                    }
                                    Grid::Fine(m) => layer.marks.contains_at(cell, m, group.cell_m),
                                })
                                .count();
                            Edge {
                                color,
                                width: 4.,
                                offset: 4. * crate::widgets::px(rank),
                            }
                        });
                        // Clockwise winding offsets coincident outlines into the cell.
                        let (a, b) = if (axis == 0) == (sign > 0) {
                            (from, to)
                        } else {
                            (to, from)
                        };
                        style.draw(strokes, picture, a, b, EDGE_SAMPLES, ground);
                    });
                }
            }
            if strokes.len() != before {
                seen.insert(cell);
            }
        }
    }
}

// A shared edge can meet multiple smaller cells of different sizes.
// Remove the covered intervals in spatial order regardless of grid size.
fn exposed_segments(
    start: [f32; 2],
    axis: usize,
    sign: i32,
    grid: Grid,
    group: &super::Group,
    mut draw: impl FnMut([f32; 2], [f32; 2]),
) {
    let along = 1 - axis;
    let mut end = start;
    end[along] += grid.metres(group.cell_m);
    let mut cuts = Vec::new();
    for (other, cells) in levels(&group.cells) {
        let size = other.metres(group.cell_m);
        if grid == other || start[axis] % size != 0. {
            continue;
        }
        let spacing = spacing_m(size);
        let mut cell = genos_terrain::cell_at(start[0], start[1], spacing);
        if sign < 0 {
            cell[axis] = cell[axis].saturating_sub(1);
        }
        loop {
            let low = genos_terrain::cell_origin_m(cell, spacing)[along];
            if low >= end[along] {
                break;
            }
            if cells.contains(&cell) {
                cuts.push((low, low + size));
            }
            let Some(next) = cell[along].checked_add(1) else {
                break;
            };
            cell[along] = next;
        }
    }
    cuts.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
    let mut remaining = start;
    for (low, high) in cuts {
        if low > remaining[along] {
            let mut to = start;
            to[along] = low;
            draw(remaining, to);
        }
        remaining[along] = remaining[along].max(high);
    }
    if remaining[along] < end[along] {
        draw(remaining, end);
    }
}

struct Edge {
    color: [f32; 3],
    width: f32,
    offset: f32,
}

impl Edge {
    fn draw(
        &self,
        strokes: &mut Vec<Stroke>,
        picture: Picture,
        from: [f32; 2],
        to: [f32; 2],
        steps: u16,
        height: &dyn Fn(Vec3) -> Option<f32>,
    ) {
        // Large regional edges can straddle the camera. Sample the nearest
        // ones more closely so the last visible segment reaches the viewport.
        let steps = if !picture.parallel() && steps > 1 {
            let gap =
                |i: usize, p: f32| (p - p.clamp(from[i].min(to[i]), from[i].max(to[i]))).abs();
            let span = (from[0] - to[0]).abs().max((from[1] - to[1]).abs());
            if span > 256. && gap(0, picture.eye.x).max(gap(1, picture.eye.z)) < span {
                steps.max(256)
            } else {
                steps
            }
        } else {
            steps
        };
        let mut prev: Option<[f32; 2]> = None;
        let mut shift = [0., 0.];
        for sample in 0..=steps {
            let along = f32::from(sample) / f32::from(steps);
            let x = from[0] + (to[0] - from[0]) * along;
            let z = from[1] + (to[1] - from[1]) * along;
            let Some(pixel) =
                height(Vec3::new(x, 0., z)).and_then(|y| picture.project(Vec3::new(x, y, z)))
            else {
                prev = None;
                shift = [0., 0.];
                continue;
            };
            let next = [pixel.x, pixel.y];
            if let Some(a) = prev {
                // Clockwise edges put the cell on the right. Taper back to the
                // grid at corners so changes of overlap never break a junction.
                let mut end = [0., 0.];
                if self.offset > 0. && sample < steps {
                    let dx = pixel.x - a[0];
                    let dy = pixel.y - a[1];
                    let scale = (self.offset / dx.hypot(dy).max(0.01)).min(1.);
                    end = [-dy * scale, dx * scale];
                }
                let start = [a[0] + shift[0], a[1] + shift[1]];
                let finish = [pixel.x + end[0], pixel.y + end[1]];
                if !(0..2).any(|i| {
                    let limit = [picture.width, picture.height][i] + 2.;
                    (start[i] < -2. && finish[i] < -2.) || (start[i] > limit && finish[i] > limit)
                }) {
                    strokes.push(Stroke {
                        a: start,
                        b: finish,
                        width: self.width,
                        color: self.color,
                    });
                }
                shift = end;
            }
            prev = Some(next);
        }
    }
}

// A regional annotation counts even when its overlay is hidden.
fn unassigned(
    strokes: &mut Vec<Stroke>,
    picture: Picture,
    x: f32,
    z: f32,
    height: &dyn Fn(Vec3) -> Option<f32>,
) {
    let Some(p) = height(Vec3::new(x, 0., z)).and_then(|y| picture.project(Vec3::new(x, y, z)))
    else {
        return;
    };
    if p.x < 0. || p.y < 0. || p.x > picture.width || p.y > picture.height {
        return;
    }
    for [dx, dz] in [[4., 0.], [0., 4.]] {
        strokes.push(Stroke {
            a: [p.x - dx, p.y - dz],
            b: [p.x + dx, p.y + dz],
            width: 2.,
            color: [1., 0.42, 0.04],
        });
    }
}

// Find a terrain crossing even when one cell fills the viewport. Increasing
// the step with distance bounds the work for a camera looking out to sea.
fn focus_ground(picture: Picture, height: &dyn Fn(Vec3) -> Option<f32>) -> Option<[f32; 2]> {
    let ray = picture.ray(genos_gizmo::Pixel::new(
        picture.width / 2.,
        picture.height / 2.,
    ));
    let sample = |distance| {
        let p = ray.origin + ray.direction * distance;
        let ground = super::curved_height(ray.origin, p, height)?;
        Some((p, p.y - ground))
    };
    let mut previous = None;
    let mut distance: f32 = 0.;
    while distance < super::HIT_M {
        if let Some((_, delta)) = sample(distance) {
            if delta > 0. {
                previous = Some(distance);
            } else if let Some(mut near) = previous {
                let mut far = distance;
                for _ in 0..18 {
                    let mid = f32::midpoint(near, far);
                    if sample(mid)?.1 > 0. {
                        near = mid;
                    } else {
                        far = mid;
                    }
                }
                let (p, _) = sample(far)?;
                return Some([p.x, p.z]);
            }
        } else {
            previous = None;
        }
        distance += (distance * 0.125).max(32.);
    }
    None
}
