//! Bisect a triangle's hypotenuse at a shared sample. Both the render stream
//! and ground queries traverse this same sparse set of midpoints.
use super::{linear, Cell, Grid, CELL_M};
use genos_terrain::grade::{Grades, Modifier};
use std::collections::HashMap;

type Point = [u32; 2];
const SCALE: u32 = 256;
#[derive(Clone, Copy)]
struct Sample {
    height: f32,
    rgb: [f32; 3],
}
#[derive(Default)]
pub(super) struct Grading {
    samples: HashMap<Point, Sample>,
}
fn mid(a: Point, b: Point) -> Point {
    [a[0].midpoint(b[0]), a[1].midpoint(b[1])]
}
fn pos(p: Point) -> [f32; 2] {
    p.map(|v| v as f32 / SCALE as f32)
}
fn grid_index(v: f32) -> u16 {
    u16::try_from(genos_math::floor_i32(f64::from(v)).max(0)).unwrap_or(u16::MAX)
}
fn cell_index(v: f32) -> u16 {
    grid_index(v).min(CELL_M - 1)
}
fn corners(x: u16, z: u16) -> [[Point; 3]; 2] {
    let [u, v] = [x, z].map(|n| u32::from(n) * SCALE);
    let b = [u, v + SCALE];
    let c = [u + SCALE, v];
    [[[u, v], b, c], [[u + SCALE, v + SCALE], c, b]]
}

struct Builder<'a> {
    grid: &'a Grid,
    layers: Vec<&'a Modifier>,
    origin: [f32; 2],
    spacing: f32,
    offset: f32,
    result: Grading,
}

impl Builder<'_> {
    fn world(&self, p: Point) -> [f32; 2] {
        let [x, z] = pos(p);
        [
            self.origin[0] + x * self.spacing,
            self.origin[1] + z * self.spacing,
        ]
    }
    fn sample(&mut self, p: Point) -> Result<(), String> {
        if self.result.samples.contains_key(&p) {
            return Ok(());
        }
        if self.result.samples.len() >= 1_000_000 {
            return Err(
                "terrain modifier exceeds one million samples per cell, increase spacing".into(),
            );
        }
        let [x, z] = pos(p);
        let q = self.world(p);
        let mut height = self.grid.surface(x, z) + self.offset;
        let mut rgb = self.grid_color(x, z);
        for m in &self.layers {
            let w = m.weight(q);
            if w == 0. {
                continue;
            }
            height = m.graded_height(q, height, w);
            if let Some(color) = m.color {
                for (channel, v) in rgb.iter_mut().zip(color) {
                    *channel += w * (linear(v) - *channel);
                }
            }
        }
        self.result.samples.insert(
            p,
            Sample {
                height: height - self.offset,
                rgb,
            },
        );
        Ok(())
    }
    fn grid_color(&self, x: f32, z: f32) -> [f32; 3] {
        let [i, j] = [x, z].map(cell_index);
        let (u, v) = (x - f32::from(i), z - f32::from(j));
        let at = |x, z| {
            self.grid
                .tile
                .albedo(x, z)
                .map_or([0.4; 3], |rgb| rgb.map(linear))
        };
        let (a, s, t) = if u + v <= 1. {
            (at(i, j), u, v)
        } else {
            (at(i + 1, j + 1), 1. - v, 1. - u)
        };
        let b = at(i + 1, j);
        let c = at(i, j + 1);
        [0, 1, 2].map(|k| a[k] + s * (b[k] - a[k]) + t * (c[k] - a[k]))
    }
    fn split(&mut self, [a, b, c]: [Point; 3]) -> Result<(), String> {
        let [dx, dz] = [0, 1].map(|i| b[i].abs_diff(c[i]));
        let span = dx.max(dz);
        if span <= 1 {
            return Ok(());
        }
        let midpoint = mid(b, c);
        let q = self.world(midpoint);
        let size = self.spacing * span as f32 / SCALE as f32;
        let length = if dx == dz {
            size * std::f32::consts::SQRT_2
        } else {
            size
        };
        // A child's midpoint is half a child edge from its parent. A margin
        // above 1.21 lengths ensures the two neighbours reach the same edge.
        if !self.layers.iter().any(|m| {
            if size <= m.spacing {
                return false;
            }
            let distance = m.distance(q);
            let radius = 1.3 * length;
            distance.abs() <= radius
                || (size > m.falloff * 0.25 && distance >= 0. && distance <= m.falloff + radius)
        }) {
            return Ok(());
        }
        self.sample(midpoint)?;
        self.split([midpoint, a, b])?;
        self.split([midpoint, c, a])
    }
}

impl Grading {
    pub(super) fn build(
        grid: &Grid,
        cell: Cell,
        spacing: f32,
        offset: f32,
        grades: &Grades,
    ) -> Result<Self, String> {
        let origin = genos_terrain::cell_origin_m(cell, spacing);
        let mut b = Builder {
            grid,
            layers: Vec::new(),
            origin,
            spacing,
            offset,
            result: Self::default(),
        };
        let mut bounds = Vec::new();
        for m in &grades.modifiers {
            let mut lo = [f32::INFINITY; 2];
            let mut hi = [f32::NEG_INFINITY; 2];
            for p in &m.points {
                for i in 0..2 {
                    lo[i] = lo[i].min(p[i] - m.falloff);
                    hi[i] = hi[i].max(p[i] + m.falloff);
                }
            }
            let range = |i: usize| {
                let at = |v: f32| ((v - origin[i]) / spacing).clamp(-10., f32::from(CELL_M) + 10.);
                grid_index(at(lo[i]).floor() - 4.)..grid_index(at(hi[i]).ceil() + 4.).min(CELL_M)
            };
            let (x, z) = (range(0), range(1));
            if !x.is_empty() && !z.is_empty() {
                bounds.push((x, z, m));
            }
        }
        if bounds.is_empty() {
            return Ok(Self::default());
        }
        bounds.sort_by_key(|(_, _, m)| m.priority);
        for z in 0..CELL_M {
            if !bounds.iter().any(|(_, r, _)| r.contains(&z)) {
                continue;
            }
            for x in 0..CELL_M {
                b.layers.clear();
                for (u, v, m) in &bounds {
                    if u.contains(&x) && v.contains(&z) {
                        b.layers.push(*m);
                    }
                }
                if b.layers.is_empty() {
                    continue;
                }
                for triangle in corners(x, z) {
                    for p in triangle {
                        b.sample(p)?;
                    }
                    b.split(triangle)?;
                }
            }
        }
        eprintln!(
            "terrain grades: cell {cell:?}, {} layers, {} samples",
            bounds.len(),
            b.result.samples.len()
        );
        Ok(b.result)
    }

    pub(super) fn height(&self, x: f32, z: f32) -> Option<f32> {
        if self.samples.is_empty() {
            return None;
        }
        let [i, j] = [x, z].map(cell_index);
        let second = (x - f32::from(i)) + (z - f32::from(j)) > 1.;
        let [mut a, mut b, mut c] = corners(i, j)[usize::from(second)];
        let mut u = x - f32::from(i);
        let mut v = z - f32::from(j);
        if second {
            u = 1. - u;
            v = 1. - v;
        }
        // u weights c and v weights b. A midpoint becomes a vertex, so
        // carry its height with it as the triangle shrinks.
        let (mut ha, mut hb, mut hc) = (None, None, None);
        loop {
            let p = mid(b, c);
            if b[0].abs_diff(c[0]).max(b[1].abs_diff(c[1])) <= 1 {
                break;
            }
            let Some(sample) = self.samples.get(&p) else { break };
            if v >= u {
                (ha, hb, hc) = (Some(sample.height), ha, hb);
                (a, b, c) = (p, a, b);
                (u, v) = (v - u, 1. - u - v);
            } else {
                (ha, hb, hc) = (Some(sample.height), hc, ha);
                (a, b, c) = (p, c, a);
                (u, v) = (1. - u - v, u - v);
            }
        }
        let height = |key| self.samples.get(&key).map(|sample| sample.height);
        let h = ha.or_else(|| height(a))?;
        Some(h + u * (hc.or_else(|| height(c))? - h) + v * (hb.or_else(|| height(b))? - h))
    }
}

fn children(
    [a, b, c]: [Point; 3],
    samples: &HashMap<Point, Sample>,
    emit: &mut impl FnMut([Point; 3]),
) {
    let p = mid(b, c);
    if b[0].abs_diff(c[0]).max(b[1].abs_diff(c[1])) > 1 && samples.contains_key(&p) {
        children([p, a, b], samples, emit);
        children([p, c, a], samples, emit);
    } else {
        emit([a, b, c]);
    }
}

impl Grading {
    pub(super) fn emit(
        &self,
        origin: [u16; 2],
        width: u16,
        mut emit: impl FnMut([([f32; 2], f32, [f32; 3]); 3]),
    ) {
        if self.samples.is_empty() {
            return;
        }
        for z in origin[1]..origin[1] + width {
            for x in origin[0]..origin[0] + width {
                let triangles = corners(x, z);
                if !triangles
                    .into_iter()
                    .flatten()
                    .all(|p| self.samples.contains_key(&p))
                {
                    continue;
                }

                for tri in triangles {
                    children(tri, &self.samples, &mut |points| {
                        emit(points.map(|p| {
                            let s = self.samples[&p];
                            (pos(p), s.height, s.rgb)
                        }));
                    });
                }
            }
        }
    }
    pub(super) fn is_empty(&self) -> bool {
        self.samples.is_empty()
    }
    pub(super) fn covers(&self, x: u16, z: u16) -> bool {
        !self.samples.is_empty()
            && corners(x, z)
                .into_iter()
                .flatten()
                .all(|p| self.samples.contains_key(&p))
    }
}

use super::{Stream, TerrainVertex, World};
use std::sync::Arc;
impl Grading {
    pub(super) fn append(
        &self,
        [sx, sz]: [u16; 2],
        width: u16,
        [ox, oy, oz]: [f32; 3],
        spacing_m: f32,
        textured: bool,
        vertices: &mut Vec<TerrainVertex>,
        indices: &mut Vec<u32>,
        low: &mut f32,
        high: &mut f32,
    ) {
        let mut cache = std::collections::HashMap::new();
        let mut extra = Vec::new();
        self.emit([sx, sz], width, |tri| {
            let coords = tri.map(|([x, z], y, _)| {
                genos_math::Vec3::new((ox + x) * spacing_m, oy + y, (oz + z) * spacing_m)
            });
            let n = (coords[1] - coords[0]).cross(coords[2] - coords[0]);
            for (p, ([x, z], _, rgb)) in coords.into_iter().zip(tri) {
                let id = *cache.entry([x.to_bits(), z.to_bits()]).or_insert_with(|| {
                    *low = low.min(p.y);
                    *high = high.max(p.y);
                    let uv = if textured { [x / 4., z / 4.] } else { [-1.; 2] };
                    extra.push(([p.x, p.y, p.z], rgb, uv, genos_math::Vec3::new(0., 0., 0.)));
                    extra.len() - 1
                });
                extra[id].3 += n;
                indices.push(u32::try_from(vertices.len() + id).unwrap_or(u32::MAX));
            }
        });
        for (p, rgb, uv, n) in extra {
            vertices.push(TerrainVertex::regional(
                p,
                super::super::unit([n.x, n.y, n.z]),
                rgb,
                uv,
            ));
        }
    }
}

impl Stream {
    pub(crate) fn replace_grades(
        &mut self,
        world: &mut World,
        grades: Grades,
    ) -> Result<(), String> {
        if *self.ground.grades == grades {
            return Ok(());
        }
        self.prepare(self.eye, world)?;
        let wanted = self.wanted(self.eye);
        let keys: Vec<_> = wanted
            .iter()
            .copied()
            .filter(|k| k.nearby(&self.ground.sources))
            .collect();
        // Build the batch first. A failed edit leaves all current draws and samples installed.
        let batch = super::load(
            &self.ground.sources,
            &grades,
            &keys,
            self.ground.spacing_m,
            self.surface,
            Default::default(),
        )?;
        for slot in &mut self.slots[..self.near_slots] {
            *slot = None;
        }
        self.ground.grades = Arc::new(grades);
        self.ground.obstacles.set_grades(self.ground.grades.clone());
        self.install(&wanted, batch, world)?;
        self.blend(self.eye, world);
        Ok(())
    }
}

pub(crate) fn anchor(grades: &mut Grades, scene: &genos_scene::Scene) -> Result<(), String> {
    for m in &mut grades.modifiers {
        let Some((source, origin)) = &mut m.follow else {
            continue;
        };
        let (handle, _) = scene
            .models()
            .find(|(_, model)| &model.source == source)
            .ok_or_else(|| format!("missing terrain child {source} for {}", m.id))?;
        let t = scene.local_transform(handle).translation;
        for p in &mut m.points {
            p[0] += t.x - origin[0];
            p[1] += t.z - origin[2];
        }
        m.height += t.y - origin[1];
        *origin = [t.x, t.y, t.z];
    }
    grades.validate()
}

impl Stream {
    pub(crate) fn move_grades(
        &mut self,
        world: &mut World,
        scene: &genos_scene::Scene,
    ) -> Result<(), String> {
        if !self
            .ground
            .grades
            .modifiers
            .iter()
            .any(|m| m.follow.is_some())
        {
            return Ok(());
        }
        let mut grades = (*self.ground.grades).clone();
        anchor(&mut grades, scene)?;
        self.replace_grades(world, grades)
    }
}
