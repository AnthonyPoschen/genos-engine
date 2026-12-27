use super::{group_color, spacing_m, Editor, Marks, Vec3, DETAIL_M, MARK};
use genos_gizmo::{Picture, Stroke};

const EDGE_SAMPLES: u16 = 8;

impl Editor {
    pub(in crate::window) fn cell_strokes(
        &self,
        height: &dyn Fn(Vec3) -> Option<f32>,
    ) -> Vec<Stroke> {
        let Some(cell_m) = self.workspace.cell_m else {
            return Vec::new();
        };
        if self.workspace.marked.is_empty() && self.workspace.visible_groups.is_empty() {
            return Vec::new();
        }
        let picture = self.picture();
        let eye_y = self.camera().eye().y;
        let ground = |point: Vec3| height(Vec3::new(point.x, eye_y, point.z));
        let mut strokes = Vec::new();
        let mut layers = vec![(&self.workspace.marked, MARK)];
        let mut visible = self.workspace.visible_groups.iter().collect::<Vec<_>>();
        visible.sort_by_key(|(_, slot)| **slot);
        for (name, slot) in visible {
            if let Some(group) = self.workspace.groups.get(name) {
                layers.push((&group.cells, group_color(*slot)));
            }
        }
        // Reserve the true grid for the selection and paint it last.
        for detail in [false, true] {
            let grid: fn(&Marks) -> &super::Indices = if detail {
                |m| &m.detail
            } else {
                |m| &m.regional
            };
            let size = if detail { DETAIL_M } else { cell_m };
            for i in (0..layers.len()).rev() {
                let (marks, color) = layers[i];
                let cells = grid(marks);
                for &[x, z] in cells {
                    let [x0, z0] = genos_terrain::cell_origin_m([x, z], spacing_m(size));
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
                        let rank = layers[..i]
                            .iter()
                            .skip(1) // Yellow marks are a highlight, not a group.
                            .filter(|(other, _)| {
                                let prior = grid(other);
                                prior.contains(&[x, z]) || (internal && prior.contains(&neighbor))
                            })
                            .count();
                        let style = Edge {
                            color,
                            width: if i == 0 {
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
                        style.draw(
                            &mut strokes,
                            picture,
                            corners[edge],
                            corners[(edge + 1) % 4],
                            steps,
                            &ground,
                        );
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
