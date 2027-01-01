use super::{index, number, Mesh, Point, Result, Vec3, PX};
use genos_character::{layer_gaps::tris, Mat3};
use std::collections::VecDeque;
pub struct Grid {
    pub lo: Point,
    pub w: usize,
    pub h: usize,
    pub height: Vec<f64>,
    pub curve: Vec<f64>,
    pub mask: Vec<bool>,
    pub range: f64,
}

fn curvature(mesh: &Mesh) -> Vec<f64> {
    let mut normals = vec![Vec3::ZERO; mesh.pos.len()];
    let mut lap = normals.clone();
    let mut area = vec![0.; normals.len()];
    for face in tris(&mesh.faces) {
        let [first, second, third] = face.map(|i| mesh.pos[i]);
        let normal = (second - first).cross(third - first);
        for k in 0..3 {
            let center = face[k];
            let left = face[(k + 1) % 3];
            let right = face[(k + 2) % 3];
            normals[center] += normal;
            area[center] += normal.length() / 6.;
            let from = mesh.pos[left] - mesh.pos[center];
            let to = mesh.pos[right] - mesh.pos[center];
            let edge = (to - from) * (from.dot(to) / from.cross(to).length().max(1e-18));
            lap[left] += edge;
            lap[right] -= edge;
        }
    }
    (0..normals.len())
        .map(|i| -lap[i].dot(normals[i].normalize_or_zero()) / (4. * area[i]).max(1e-18))
        .collect()
}

pub fn side(p: Vec3) -> Point {
    Point::new(p.z, p.y)
}
impl Grid {
    pub fn build(mesh: &Mesh, ear: &[bool], head: &[bool]) -> Result<Self> {
        let points: Vec<_> = mesh.pos.iter().copied().map(side).collect();
        let vertices = points
            .iter()
            .copied()
            .enumerate()
            .filter(|(i, _)| ear[*i])
            .map(|(_, p)| p);
        let lo = vertices
            .clone()
            .reduce(Point::min)
            .ok_or("missing left ear")?
            - 0.012;
        let hi = vertices.reduce(Point::max).ok_or("missing left ear")? + 0.012;
        let size = (hi - lo) / PX;
        let (w, h) = (index(size.x) + 1, index(size.y) + 1);
        if w.max(h) > 1600 {
            return Err("ear extent exceeds raster bounds, check --scale".into());
        }
        let curve = curvature(mesh);
        let mut values: Vec<_> = curve
            .iter()
            .enumerate()
            .filter(|(i, _)| head[*i])
            .map(|(_, v)| v.abs())
            .collect();
        values.sort_by(f64::total_cmp);
        let rank = number(values.len().saturating_sub(1)) * 0.95;
        let range =
            values[index(rank)] * (1. - rank.fract()) + values[index(rank.ceil())] * rank.fract();
        let mut grid = Self {
            lo,
            w,
            h,
            height: vec![f64::NEG_INFINITY; w * h],
            curve: vec![f64::NAN; w * h],
            mask: vec![false; w * h],
            range,
        };
        let near = |i: usize| {
            mesh.pos[i].x > 0.
                && points[i].cmpge(lo - 0.015).all()
                && points[i].cmple(hi + 0.015).all()
        };
        for face in &mesh.faces {
            if !face.iter().all(|&i| near(i)) {
                continue;
            }
            let inside = face.iter().all(|&i| ear[i]);
            for edge in face[1..].windows(2) {
                let triangle = [face[0], edge[0], edge[1]];
                grid.raster(
                    triangle.map(|i| points[i]),
                    triangle.map(|i| mesh.pos[i].x),
                    triangle.map(|i| curve[i]),
                    inside,
                );
            }
        }
        grid.clean()?;
        Ok(grid)
    }
    fn raster(
        &mut self,
        [origin, right, top]: [Point; 3],
        depth: [f64; 3],
        curve: [f64; 3],
        inside: bool,
    ) {
        let lo = (origin.min(right).min(top) - self.lo) / PX;
        let hi = ((origin.max(right).max(top) - self.lo) / PX).ceil();
        let first = right - origin;
        let second = top - origin;
        let det = first.perp_dot(second);
        if det.abs() < 1e-14 {
            return;
        }
        for row in index(lo.y)..=index(hi.y).min(self.h - 1) {
            for col in index(lo.x)..=index(hi.x).min(self.w - 1) {
                let i = row * self.w + col;
                let offset = self.pos(i) - origin;
                let horizontal = offset.perp_dot(second) / det;
                let vertical = first.perp_dot(offset) / det;
                if horizontal < -1e-9 || vertical < -1e-9 || horizontal + vertical > 1. + 1e-9 {
                    continue;
                }
                let interpolate =
                    |[p, q, r]: [f64; 3]| p + horizontal * (q - p) + vertical * (r - p);
                let height = interpolate(depth);
                self.mask[i] |= inside;
                if height > self.height[i] {
                    self.height[i] = height;
                    self.curve[i] = interpolate(curve);
                }
            }
        }
    }
    pub fn xy(&self, i: usize) -> Point {
        Point::new(number(i % self.w), number(i / self.w))
    }
    pub fn pos(&self, i: usize) -> Point {
        self.lo + (self.xy(i) + 0.5) * PX
    }
    fn neighbors(&self, i: usize) -> impl Iterator<Item = usize> {
        let edge = self.w * self.h;
        [
            i.wrapping_sub(self.w),
            i + self.w,
            if i.is_multiple_of(self.w) {
                edge
            } else {
                i - 1
            },
            if (i + 1).is_multiple_of(self.w) {
                edge
            } else {
                i + 1
            },
        ]
        .into_iter()
        .filter(move |&j| j < edge)
    }
    pub fn components(&self, mut mask: Vec<bool>) -> Vec<Vec<usize>> {
        let mut groups = vec![];
        for i in 0..mask.len() {
            if !mask[i] {
                continue;
            }
            let mut pending = vec![i];
            let mut group = vec![];
            mask[i] = false;
            while let Some(j) = pending.pop() {
                group.push(j);
                for k in self.neighbors(j) {
                    if mask[k] {
                        mask[k] = false;
                        pending.push(k);
                    }
                }
            }
            groups.push(group);
        }
        groups
    }
    pub fn boundary(&self, i: usize) -> bool {
        self.mask[i] && self.neighbors(i).any(|j| !self.mask[j])
    }
    pub fn residual(&self, keep: impl Fn(usize) -> bool) -> Vec<f64> {
        let mut normal = Mat3::ZERO;
        let mut rhs = Vec3::ZERO;
        let row = |i| self.xy(i).extend(1.);
        for (i, &height) in self.height.iter().enumerate() {
            if !keep(i) || !height.is_finite() {
                continue;
            }
            let v = row(i);
            normal += Mat3::from_cols(v * v.x, v * v.y, v);
            rhs += v * height;
        }
        let fit = normal.inverse() * rhs;
        self.height
            .iter()
            .enumerate()
            .map(|(i, h)| h - row(i).dot(fit))
            .collect()
    }
    fn clean(&mut self) -> Result<()> {
        let mut pending = VecDeque::new();
        let mut dist = vec![usize::MAX; self.mask.len()];
        for (i, &on) in self.mask.iter().enumerate() {
            if on {
                pending.push_back(i);
                dist[i] = 0;
            }
        }
        while let Some(i) = pending.pop_front() {
            for j in self.neighbors(i) {
                if dist[j] > dist[i] + 1 {
                    dist[j] = dist[i] + 1;
                    pending.push_back(j);
                }
            }
        }
        let residual = self.residual(|i| (9..=40).contains(&dist[i]));
        for (v, height) in self.mask.iter_mut().zip(residual) {
            *v &= height > 0.0008;
        }
        self.morph(false);
        self.morph(true);
        let largest = self
            .components(self.mask.clone())
            .into_iter()
            .max_by_key(Vec::len)
            .ok_or("empty ear mask")?;
        self.mask.fill(false);
        for i in largest {
            self.mask[i] = true;
        }
        self.morph(true);
        self.morph(false);
        for group in self.components(self.mask.iter().map(|v| !*v).collect()) {
            if !group.contains(&0) {
                for i in group {
                    self.mask[i] = true;
                }
            }
        }
        Ok(())
    }
    fn morph(&mut self, dilate: bool) {
        for _ in 0..2 {
            self.mask = (0..self.mask.len())
                .map(|i| {
                    self.mask[i] == dilate || self.neighbors(i).any(|j| self.mask[j] == dilate)
                })
                .map(|v| v == dilate)
                .collect();
        }
    }
    pub fn relief(&self) -> (Vec<f64>, Vec<f64>) {
        let mut rel = self.residual(|i| self.mask[i]);
        let mut weight = vec![0.; rel.len()];
        for i in 0..rel.len() {
            if self.mask[i] && rel[i].is_finite() {
                rel[i] *= 1000.;
                weight[i] = 1.;
            } else {
                rel[i] = 0.;
            }
        }
        let mut blur = rel.clone();
        for layer in [&mut blur, &mut weight] {
            for (step, size) in [(1, self.w), (self.w, self.h)] {
                let source = layer.clone();
                let kernel = weights(16);
                for (i, v) in layer.iter_mut().enumerate() {
                    let coord = (i / step) % size;
                    *v = kernel
                        .iter()
                        .enumerate()
                        .map(|(k, w)| {
                            let j = (coord + k).abs_diff(64);
                            let pos = if coord + k < 64 {
                                j - 1
                            } else if j >= size {
                                2 * size - j - 1
                            } else {
                                j
                            };
                            w * source[i - coord * step + pos * step]
                        })
                        .sum();
                }
            }
        }
        for i in 0..rel.len() {
            if !self.mask[i] || !self.height[i].is_finite() {
                rel[i] = f64::NAN;
            }
            blur[i] = rel[i] - blur[i] / weight[i].max(1e-6);
        }
        (rel, blur)
    }
}
pub fn weights(sigma: usize) -> Vec<f64> {
    let mut values: Vec<_> = (0..=8 * sigma)
        .map(|i| (-0.5 * (number(i.abs_diff(4 * sigma)) / number(sigma)).powi(2)).exp())
        .collect();
    let sum = values.iter().sum::<f64>();
    for value in &mut values {
        *value /= sum;
    }
    values
}
