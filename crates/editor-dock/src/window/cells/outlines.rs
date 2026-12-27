use super::{group_color, spacing_m, Editor, Marks, Vec3, DETAIL_M, MARK};
use genos_gizmo::{Picture, Stroke};

const EDGE_SAMPLES: u16 = 8;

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

    fn note_grid(&self, grid: &mut Marks, picture: Picture) -> Marks {
        let ws = &self.workspace;
        let mut annotated = Marks::default();
        if !ws.note_mode() {
            return annotated;
        }
        let Some(group) = ws
            .active_group
            .as_ref()
            .and_then(|name| ws.groups.get(name))
        else {
            return annotated;
        };
        grid.detail.clone_from(&group.cells.detail);
        // Aim at the view centre on the sea-level plane, or below the eye
        // for a level or upward camera. Limit the cost of large regions.
        let focus = if picture.forward.y < -0.01 {
            picture.eye + picture.forward * (-picture.eye.y / picture.forward.y).max(0.)
        } else {
            picture.eye
        };
        let mut nearest: Vec<_> = group.cells.regional.iter().copied().collect();
        let spacing = spacing_m(group.cell_m);
        nearest.sort_by_cached_key(|cell| {
            let [x, z] = genos_terrain::cell_origin_m(*cell, spacing);
            (x + group.cell_m * 0.5 - focus.x)
                .hypot(z + group.cell_m * 0.5 - focus.z)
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
        annotated.detail.extend(
            group
                .notes
                .keys()
                .filter(|c| grid.detail.contains(*c))
                .copied(),
        );
        annotated
    }

    fn cell_layers<'a>(
        &'a self,
        world: &'a Marks,
        annotated: &'a Marks,
    ) -> (Vec<(&'a Marks, [f32; 3])>, usize) {
        let mut layers = vec![(&self.workspace.marked, MARK)];
        let mut visible = self.workspace.visible_groups.iter().collect::<Vec<_>>();
        visible.sort_by_key(|(_, slot)| **slot);
        for (name, slot) in visible {
            if let Some(group) = self.workspace.groups.get(name) {
                layers.push((&group.cells, group_color(*slot)));
            }
        }
        let notes_index = layers.len();
        layers.push((annotated, [0.25, 1., 0.48]));
        layers.push((world, [0.88, 0.91, 0.96]));
        (layers, notes_index)
    }

    pub(in crate::window) fn cell_strokes(
        &mut self,
        height: &dyn Fn(Vec3) -> Option<f32>,
    ) -> Vec<Stroke> {
        let mut in_view = Marks::default();
        let strokes = self.project_cells(height, &mut in_view);
        self.workspace.world_grid.in_view = in_view;
        self.workspace.world_grid.focus = self
            .workspace
            .cell_m
            .and_then(|_| focus_ground(self.picture(), height));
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
        let eye_y = self.camera().eye().y;
        let ground = |point: Vec3| height(Vec3::new(point.x, eye_y, point.z));
        let mut strokes = Vec::new();
        let mut world = self.world_grid();
        let annotated = self.note_grid(&mut world, picture);
        let (layers, notes_index) = self.cell_layers(&world, &annotated);
        // Reserve the true grid for the selection and paint it last.
        for i in (0..layers.len()).rev() {
            let (marks, color) = layers[i];
            for detail in [false, true] {
                let grid: fn(&Marks) -> &super::Indices = if detail {
                    |m| &m.detail
                } else {
                    |m| &m.regional
                };
                let size = if detail { DETAIL_M } else { cell_m };
                let cells = grid(marks);
                let seen = if detail {
                    &mut in_view.detail
                } else {
                    &mut in_view.regional
                };
                let prior_groups = if i == 0 || i >= notes_index {
                    &[][..]
                } else {
                    &layers[1..i]
                };
                for &[x, z] in cells {
                    let [x0, z0] = genos_terrain::cell_origin_m([x, z], spacing_m(size));
                    if !detail && i >= notes_index && self.ungrouped([x, z]) {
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
                        let rank = prior_groups
                            .iter()
                            .filter(|(other, _)| {
                                let prior = grid(other);
                                prior.contains(&[x, z]) || (internal && prior.contains(&neighbor))
                            })
                            .count();
                        let style = Edge {
                            color,
                            width: if i == notes_index {
                                3.5
                            } else if i >= notes_index {
                                1.
                            } else if i == 0 {
                                2.
                            } else if internal {
                                1.5
                            } else {
                                4.
                            },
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
        let mut prev: Option<[f32; 2]> = None;
        let mut shift = [0., 0.];
        for sample in 0..=steps {
            let along = f32::from(sample) / f32::from(steps);
            let x = from[0] + (to[0] - from[0]) * along;
            let z = from[1] + (to[1] - from[1]) * along;
            let y = height(Vec3::new(x, 0., z)).unwrap_or(0.);
            let Some(pixel) = picture.project(Vec3::new(x, y, z)) else {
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
    let y = height(Vec3::new(x, 0., z)).unwrap_or(0.);
    let Some(p) = picture.project(Vec3::new(x, y, z)) else {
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
        let ground = height(Vec3::new(p.x, ray.origin.y, p.z))?;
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
