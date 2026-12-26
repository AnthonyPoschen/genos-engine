use super::Editor;
use genos_gizmo::{Picture, Pixel, Ray, Stroke};
use genos_json::{array, float, int, object, Value};
use genos_scene::Vec3;
use std::collections::BTreeSet;

const MARK_LIMIT: usize = 64;
const HIT_M: f32 = 80_000.;
const HIT_STEPS: u16 = 8192;
const EDGE_SAMPLES: u16 = 8;
const MARK: [f32; 3] = [1.0, 0.78, 0.2];

pub(super) fn marked_json(cell_m: Option<f32>, marked: &BTreeSet<[i32; 2]>) -> Value {
    object([
        (
            "cell_m",
            cell_m.map_or(Value::Null, |metres| float(f64::from(metres))),
        ),
        (
            "cells",
            array(
                marked
                    .iter()
                    .map(|[x, z]| array(vec![int(i64::from(*x)), int(i64::from(*z))]))
                    .collect(),
            ),
        ),
    ])
}

fn hit(ray: Ray, height: &dyn Fn(Vec3) -> Option<f32>) -> Option<Vec3> {
    let direction = ray.direction.normalize();
    let step = HIT_M / f32::from(HIT_STEPS);
    let mut previous = None;
    for i in 0..=HIT_STEPS {
        let mut point = ray.origin + direction * (f32::from(i) * step);
        let Some(y) = height(point) else {
            previous = None;
            continue;
        };
        if point.y > y {
            previous = Some(point);
        } else if let Some(mut above) = previous {
            for _ in 0..12 {
                let mid = above.lerp(point, 0.5);
                if mid.y > height(mid)? {
                    above = mid;
                } else {
                    point = mid;
                }
            }
            return Some(point);
        }
    }
    None
}

fn spacing_m(cell_m: f32) -> f32 {
    cell_m / f32::from(genos_terrain::CELL_M)
}

impl Editor {
    /// World width of one loaded terrain cell. `None` means the scene has no terrain grid.
    pub fn set_terrain_cells(&mut self, cell_m: Option<f32>) {
        let next = cell_m.filter(|metres| metres.is_finite() && *metres > 0.);
        if self.workspace.cell_m != next {
            self.workspace.marked.clear();
        }
        self.workspace.cell_m = next;
    }

    /// True while the Cells panel is open.
    #[must_use]
    pub fn cells_open(&self) -> bool {
        self.workspace.surface == super::workspace::Surface::Cells
    }

    /// True when the author has marked at least one terrain cell.
    #[must_use]
    pub fn has_marked_cells(&self) -> bool {
        !self.workspace.marked.is_empty()
    }

    pub(super) fn marked_cells_json(&self) -> Value {
        marked_json(self.workspace.cell_m, &self.workspace.marked)
    }

    pub(super) fn drive_cells(&mut self, args: &Value) -> Result<(), String> {
        if args.get("clear").and_then(Value::as_bool) == Some(true) {
            self.workspace.marked.clear();
        }
        if let Some(mark) = args.get("mark") {
            self.toggle_cell(cell_pair(mark)?)?;
        }
        if let Some(at) = args.get("at") {
            let [x, z] = xz_pair(at)?;
            self.mark_world(x, z)?;
        }
        if args.get("mark").is_none() && args.get("at").is_none() && args.get("clear").is_none() {
            self.show_surface("cells")?;
        }
        Ok(())
    }

    pub(super) fn mark_cell_click(
        &mut self,
        x: f32,
        y: f32,
        height: &dyn Fn(Vec3) -> Option<f32>,
    ) -> Result<(), String> {
        let ray = self.picture().ray(Pixel::new(x, y));
        let eye_y = ray.origin.y;
        let ground = |point: Vec3| height(Vec3::new(point.x, eye_y, point.z));
        let Some(point) = hit(ray, &ground) else {
            self.notify("No terrain");
            return Ok(());
        };
        self.mark_world(point.x, point.z)
    }

    fn mark_world(&mut self, x: f32, z: f32) -> Result<(), String> {
        let cell_m = self.workspace.cell_m.ok_or("no terrain cells")?;
        self.toggle_cell(genos_terrain::cell_at(x, z, spacing_m(cell_m)))
    }

    fn toggle_cell(&mut self, cell: [i32; 2]) -> Result<(), String> {
        if self.workspace.cell_m.is_none() {
            return Err("no terrain cells".into());
        }
        if !self.workspace.marked.remove(&cell) {
            if self.workspace.marked.len() >= MARK_LIMIT {
                return Err("cell marks are full".into());
            }
            self.workspace.marked.insert(cell);
        }
        Ok(())
    }

    pub(super) fn cell_strokes(&self, height: &dyn Fn(Vec3) -> Option<f32>) -> Vec<Stroke> {
        let Some(cell_m) = self.workspace.cell_m else {
            return Vec::new();
        };
        if self.workspace.marked.is_empty() {
            return Vec::new();
        }
        let picture = self.picture();
        let eye_y = self.camera().eye().y;
        let ground = |point: Vec3| height(Vec3::new(point.x, eye_y, point.z));
        let spacing = spacing_m(cell_m);
        let mut strokes = Vec::new();
        for cell in &self.workspace.marked {
            outline(&mut strokes, picture, *cell, spacing, cell_m, &ground);
        }
        strokes
    }
}

fn cell_pair(value: &Value) -> Result<[i32; 2], String> {
    let pair = value.as_array().ok_or("mark needs [x, z] cell indices")?;
    let x = pair
        .first()
        .and_then(Value::as_i64)
        .and_then(|n| i32::try_from(n).ok())
        .ok_or("mark needs [x, z] cell indices")?;
    let z = pair
        .get(1)
        .and_then(Value::as_i64)
        .and_then(|n| i32::try_from(n).ok())
        .ok_or("mark needs [x, z] cell indices")?;
    Ok([x, z])
}

fn xz_pair(value: &Value) -> Result<[f32; 2], String> {
    let pair = value.as_array().ok_or("at needs [x, z] world metres")?;
    let read = |i: usize| {
        pair.get(i)
            .and_then(Value::as_f64)
            .ok_or_else(|| "at needs [x, z] world metres".to_string())
            .and_then(super::px)
    };
    Ok([read(0)?, read(1)?])
}

fn outline(
    strokes: &mut Vec<Stroke>,
    picture: Picture,
    cell: [i32; 2],
    spacing_m: f32,
    cell_m: f32,
    height: &dyn Fn(Vec3) -> Option<f32>,
) {
    let [x0, z0] = genos_terrain::cell_origin_m(cell, spacing_m);
    let corners = [
        [x0, z0],
        [x0 + cell_m, z0],
        [x0 + cell_m, z0 + cell_m],
        [x0, z0 + cell_m],
    ];
    for edge in 0..4 {
        let from = corners[edge];
        let to = corners[(edge + 1) % 4];
        let mut prev = None;
        for sample in 0..=EDGE_SAMPLES {
            let along = f32::from(sample) / f32::from(EDGE_SAMPLES);
            let world_x = from[0] + (to[0] - from[0]) * along;
            let world_z = from[1] + (to[1] - from[1]) * along;
            let ground_y = height(Vec3::new(world_x, 0., world_z)).unwrap_or(0.);
            let Some(pixel) = picture.project(Vec3::new(world_x, ground_y, world_z)) else {
                prev = None;
                continue;
            };
            if let Some(from) = prev {
                strokes.push(Stroke {
                    a: from,
                    b: [pixel.x, pixel.y],
                    width: 2.0,
                    color: MARK,
                });
            }
            prev = Some([pixel.x, pixel.y]);
        }
    }
}
