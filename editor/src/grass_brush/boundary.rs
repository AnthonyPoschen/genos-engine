//! Editable world XZ outlines. Picking and drawing use the same projected segments.
use super::{Point, ScreenLine, LiveScene, Picture, Vec3, Brush, EditorInput, Pixel, hit, Mode, Grass};

#[derive(Clone, Copy)]
pub(super) struct Pick {
    pub edge: usize,
    pub point: Point,
    pub corner: Option<usize>,
}
pub(super) struct Drag {
    pick: Pick,
    anchor: Point,
    start: Vec<Point>,
}
#[derive(Default)]
pub(super) struct Boundary {
    pub lines: Vec<ScreenLine>,
    pub popup: Option<(Point, Pick)>,
    pub drag: Option<Drag>,
    pub hover: Option<usize>,
    cursor: Option<Point>,
}

fn circle([x, z]: Point, r: f32) -> Vec<Point> {
    (0..16u16)
        .map(|i| {
            let (s, c) = (f32::from(i) * std::f32::consts::TAU / 16.).sin_cos();
            [x + c * r, z + s * r]
        })
        .collect()
}
fn distance(a: Point, b: Point) -> f32 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}
fn lerp(a: Point, b: Point, t: f32) -> Point {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
}
fn closest(a: Point, b: Point, p: Point) -> f32 {
    let v = [b[0] - a[0], b[1] - a[1]];
    (((p[0] - a[0]) * v[0] + (p[1] - a[1]) * v[1]) / (v[0] * v[0] + v[1] * v[1]).max(0.0001))
        .clamp(0., 1.)
}
fn projected(live: &LiveScene, pic: Picture, [x, z]: Point) -> Option<Point> {
    let y = live.terrain_height(Vec3::new(x, pic.eye.y, z))?;
    let p = pic.project(Vec3::new(x, y + 0.05, z))?;
    Some([p.x, p.y])
}
fn segments(
    live: &LiveScene,
    pic: Picture,
    points: &[Point],
    spacing: f32,
    mut visit: impl FnMut(usize, Point, Point, Point, Point),
) {
    if points.len() < 2 {
        return;
    }
    for (i, &a) in points.iter().enumerate() {
        let b = points[(i + 1) % points.len()];
        let mut count = 1u16;
        while count < 32 && f32::from(count) * spacing < distance(a, b) {
            count *= 2;
        }
        let mut last = a;
        let mut prev = projected(live, pic, a);
        for j in 1..=count {
            let next = lerp(a, b, f32::from(j) / f32::from(count));
            let pos = projected(live, pic, next);
            if let (Some(x), Some(y)) = (prev, pos) {
                visit(i, last, next, x, y);
            }
            prev = pos;
            last = next;
        }
    }
}
fn pick(live: &LiveScene, pic: Picture, points: &[Point], mouse: Point) -> Option<Pick> {
    let mut best = 10.;
    let mut result = None;
    for (i, &point) in points.iter().enumerate() {
        if let Some(pos) = projected(live, pic, point) {
            let d = distance(mouse, pos);
            if d < best {
                best = d;
                result = Some(Pick {
                    edge: i,
                    corner: Some(i),
                    point,
                });
            }
        }
    }
    if result.is_some() {
        return result;
    }
    segments(live, pic, points, 3., |edge, a, b, x, y| {
        let t = closest(x, y, mouse);
        let d = distance(lerp(x, y, t), mouse);
        if d < best {
            best = d;
            result = Some(Pick {
                edge,
                corner: None,
                point: lerp(a, b, t),
            });
        }
    });
    result
}
impl Drag {
    fn moved(&self, p: Point) -> Vec<Point> {
        let mut points = self.start.clone();
        let i = self.pick.edge;
        let j = (i + 1) % points.len();
        for k in [i, j] {
            for axis in 0..2 {
                points[k][axis] += p[axis] - self.anchor[axis];
            }
            if self.pick.corner.is_some() {
                break;
            }
        }
        points
    }
}

impl Brush {
    fn layers_at(&mut self, point: Point) {
        self.reset();
        self.panel.point = Some(point);
        self.panel.polygons = false;
        self.panel.offset = 0;
    }
    fn outline(&self) -> Vec<Point> {
        if self.draft.polygon.is_empty() && self.draft.id.is_some() {
            circle(self.draft.stroke.center, self.draft.stroke.radius)
        } else {
            self.draft.polygon.clone()
        }
    }
    pub(super) fn edit_corner(&mut self, add: bool) -> Result<(), String> {
        let Some((_, hit)) = self.boundary.popup.take() else {
            return Ok(());
        };
        let mut points = self.outline();
        let j = (hit.edge + 1) % points.len();
        if add {
            if points.len() >= 256 {
                return Err("Maximum 256 corners".into());
            }
            let p = if hit.corner.is_some() {
                lerp(points[hit.edge], points[j], 0.5)
            } else {
                hit.point
            };
            points.insert(hit.edge + 1, p);
        } else {
            if points.len() <= 3 {
                return Err("A zone needs three corners".into());
            }
            let nearest = if distance(points[j], hit.point) < distance(points[hit.edge], hit.point)
            {
                j
            } else {
                hit.edge
            };
            points.remove(hit.corner.unwrap_or(nearest));
        }
        self.draft.polygon = points;
        self.dirty = true;
        self.note.clear();
        Ok(())
    }
    pub(super) fn on_ground(
        &mut self,
        live: &mut LiveScene,
        p: &mut EditorInput,
        pic: Picture,
        prev: [bool; 3],
    ) -> Result<(), String> {
        let mouse = [p.x, p.y];
        let ray = pic.ray(Pixel::new(p.x, p.y));
        let pos = hit(ray, |v| {
            live.terrain_height(Vec3::new(v.x, ray.origin.y, v.z))
        });
        self.boundary.cursor = pos.map(|v| [v.x, v.z]);
        let click = p.buttons[0] && !prev[0];
        let right = p.buttons[1] && !prev[1];
        if self.mode == Mode::Paint {
            if p.ctrl {
                let s = &mut self.draft.stroke;
                let old = s.length[1];
                s.length[1] = (old + p.wheel * 0.05).clamp(0.05, 20.);
                s.length[0] *= s.length[1] / old;
            } else if p.wheel != 0. {
                let r = &mut self.draft.stroke.radius;
                *r = (*r + p.wheel * 0.1).clamp(0.1, 512.);
            }
            p.wheel = 0.;
            if let Some(v) = pos {
                if p.buttons[0]
                    && self
                        .last
                        .is_none_or(|q| (q - v).length() > self.draft.stroke.radius * 0.32)
                {
                    let stamp = self.draft.json(Some([v.x, v.z]), p.shift)?;
                    let previous = if self.last.is_none() {
                        live.terrain_grass().map(Grass::to_json)
                    } else {
                        None
                    };
                    live.paint_flora_json(&stamp)?;
                    if previous.is_some() {
                        self.undo = previous;
                    }
                    self.last = Some(v);
                    self.note.clear();
                }
            }
            return Ok(());
        }
        let grass = live.terrain_grass().ok_or("No terrain")?;
        self.boundary.hover = self
            .boundary
            .cursor
            .and_then(|point| {
                (0..grass.strokes().len())
                    .rev()
                    .find(|&i| grass.contains_point(i, point))
            })
            .filter(|&i| grass.strokes()[i].density > 0);
        if click && p.shift && self.mode == Mode::Select {
            if self.dirty {
                return Err("Apply or cancel before changing zones".into());
            }
            let point = self.boundary.cursor.ok_or("Aim at loaded terrain")?;
            self.layers_at(point);
            return Ok(());
        }
        if let Some(drag) = &self.boundary.drag {
            if let Some(xz) = self.boundary.cursor {
                if distance(xz, drag.anchor) > 0.02 || self.dirty {
                    self.draft.polygon = drag.moved(xz);
                    self.dirty = true;
                }
            }
            return Ok(());
        }
        if !click && !right {
            return Ok(());
        }
        let points = self.outline();
        if points.len() >= 2 {
            if let Some(hit) = pick(live, pic, &points, mouse) {
                if right {
                    p.buttons[1] = false;
                    self.boundary.popup =
                        Some(([p.x.min(pic.width - 205.), p.y.min(pic.height - 88.)], hit));
                } else if let Some(anchor) = self.boundary.cursor {
                    self.boundary.drag = Some(Drag {
                        pick: hit,
                        anchor,
                        start: points,
                    });
                }
                return Ok(());
            }
        }
        if !click {
            return Ok(());
        }
        if self.mode == Mode::Draw {
            let point = self.boundary.cursor.ok_or("Aim at loaded terrain")?;
            if self.draft.polygon.len() >= 256 {
                return Err("Maximum 256 corners".into());
            }
            if self.draft.polygon.is_empty() {
                self.draft.stroke.center = point;
            }
            self.draft.polygon.push(point);
            self.dirty = true;
            self.note.clear();
        } else if self.dirty {
            self.note = "Apply or cancel before changing zones".into();
        } else if let Some(i) = self.boundary.hover {
            let point = self.boundary.cursor.ok_or("Aim at loaded terrain")?;
            if grass.is_plant_layer(i)
                || (0..i).any(|id| grass.strokes()[id].density > 0 && grass.contains_point(id, point))
            {
                self.layers_at(point);
            } else {
                self.panel.point = None;
                self.select(grass, i);
            }
        } else {
            self.panel.point = None;
            self.panel.offset = 0;
            self.reset();
        }
        Ok(())
    }
    pub(super) fn outlines(&mut self, live: &LiveScene, pic: Picture) {
        let Some(grass) = live.terrain_grass() else {
            return;
        };
        let points = if self.mode == Mode::Paint {
            self.boundary
                .cursor
                .map_or_default(|p| circle(p, self.draft.stroke.radius))
        } else {
            self.outline()
        };
        let altitude = (pic.eye.y - live.terrain_height(pic.eye).unwrap_or(pic.eye.y)).abs();
        let reach = 160. + 3. * altitude;
        let lines = &mut self.boundary.lines;
        if self.mode == Mode::Select {
            // Spend the line budget on readable areas before tiny brush stamps.
            let mut visible = Vec::new();
            for (i, s) in grass.strokes().iter().enumerate().rev() {
                if self.draft.id == Some(i) || s.density == 0 {
                    continue;
                }
                let hover = self.boundary.hover == Some(i);
                if !hover
                    && (!self.panel.show
                        || self.panel.polygons && grass.polygon(i).is_none()
                        || self
                            .panel
                            .point
                            .is_some_and(|p| !grass.contains_point(i, p))
                        || s.radius < altitude * 0.016
                        || distance(s.center, [pic.eye.x, pic.eye.z]) > s.radius + reach)
                {
                    continue;
                }
                visible.push((i, hover, s));
            }
            visible.sort_unstable_by(|a, b| {
                b.1.cmp(&a.1)
                    .then_with(|| b.2.radius.total_cmp(&a.2.radius))
            });
            for (i, hover, s) in visible {
                if lines.len() > 1500 {
                    break;
                }
                let poly = grass
                    .polygon(i)
                    .map_or_else(|| circle(s.center, s.radius), <[Point]>::to_vec);
                segments(
                    live,
                    pic,
                    &poly,
                    (altitude * 0.11).max(8.),
                    |_, _, _, a, b| {
                        if a[0].max(b[0]) < 0.
                            || a[1].max(b[1]) < 0.
                            || a[0].min(b[0]) > pic.width
                            || a[1].min(b[1]) > pic.height
                        {
                            return;
                        }
                        lines.push(ScreenLine {
                            a,
                            b,
                            color: if hover {
                                [1., 0.78, 0.33]
                            } else {
                                [0.32, 0.67, 0.68]
                            },
                            width: if hover { 2. } else { 1. },
                        });
                    },
                );
            }
        }
        let color = [0.36, 1., 0.84];
        segments(live, pic, &points, 3., |_, _, _, a, b| {
            lines.push(ScreenLine {
                a,
                b,
                color,
                width: 3.,
            });
        });
        if self.mode != Mode::Paint {
            for point in points {
                if let Some([x, y]) = projected(live, pic, point) {
                    lines.push(ScreenLine {
                        a: [x - 6., y],
                        b: [x + 6., y],
                        color: [0.05, 0.12, 0.17],
                        width: 12.,
                    });
                    lines.push(ScreenLine {
                        a: [x - 4., y],
                        b: [x + 4., y],
                        color,
                        width: 8.,
                    });
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn moving_closing_edge_carries_both_ends_but_a_vertex_moves_alone() {
        let mut d = Drag {
            anchor: [2., 2.],
            start: vec![[0., 0.], [4., 0.], [4., 4.], [0., 4.]],
            pick: Pick {
                edge: 3,
                point: [0., 2.],
                corner: None,
            },
        };
        assert_eq!(
            d.moved([1., 3.]),
            [[-1., 1.], [4., 0.], [4., 4.], [-1., 5.]]
        );
        d.pick.corner = Some(3);
        assert_eq!(d.moved([2., 3.]), [[0., 0.], [4., 0.], [4., 4.], [0., 5.]]);
    }
}
