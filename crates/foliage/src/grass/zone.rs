//! A stroke's disc bounds its authored outline for the spatial index.
use super::{Grass, Stroke};
use genos_json::{array, float, Value};
use genos_math::f32_from_f64;

type Point = [f32; 2];

pub(super) fn edges(points: &[Point]) -> impl Iterator<Item = (Point, Point)> + '_ {
    points
        .iter()
        .copied()
        .zip(points.iter().copied().cycle().skip(1))
}

fn turn(a: Point, b: Point, p: Point) -> f64 {
    let start = a.map(f64::from);
    let end = b.map(f64::from);
    let point = p.map(f64::from);
    (end[0] - start[0]) * (point[1] - start[1]) - (end[1] - start[1]) * (point[0] - start[0])
}

fn between(a: Point, b: Point, p: Point) -> bool {
    (0..2).all(|i| (a[i].min(b[i])..=a[i].max(b[i])).contains(&p[i]))
}

fn crosses(a: Point, b: Point, c: Point, d: Point) -> bool {
    let opposite = |x: f64, y: f64| (x < 0. && y > 0.) || (x > 0. && y < 0.);
    let (ac, ad, ca, cb) = (turn(a, b, c), turn(a, b, d), turn(c, d, a), turn(c, d, b));
    (opposite(ac, ad) && opposite(ca, cb))
        || ac == 0. && between(a, b, c)
        || ad == 0. && between(a, b, d)
        || ca == 0. && between(c, d, a)
        || cb == 0. && between(c, d, b)
}

pub(super) fn bounds(points: &[Point]) -> Result<(Point, f32), String> {
    if !(3..=256).contains(&points.len()) || !points.iter().flatten().all(|v| v.abs() <= 131_072.) {
        return Err("expected 3 to 256 polygon corners within 131072 m on both axes".into());
    }
    let n = points.len();
    for (i, (a, b)) in edges(points).enumerate() {
        let c = points[(i + 2) % n];
        if (a[0] - b[0]).hypot(a[1] - b[1]) == 0. || turn(a, b, c) == 0. && !between(a, c, b) {
            return Err("polygon has a repeated corner or a doubled-back edge".into());
        }
        for (j, (p, q)) in edges(points).enumerate().skip(i + 2) {
            if !(i == 0 && j == n - 1) && crosses(a, b, p, q) {
                return Err("polygon edges must not cross or touch".into());
            }
        }
    }
    let center = std::array::from_fn(|i| {
        let coords = points.iter().map(|p| p[i]);
        f32::midpoint(
            coords.clone().fold(f32::MAX, f32::min),
            coords.fold(f32::MIN, f32::max),
        )
    });
    let radius = points
        .iter()
        .map(|p| (p[0] - center[0]).hypot(p[1] - center[1]))
        .fold(0., f32::max);
    Ok((center, radius))
}

pub(super) fn pair(point: &Value) -> Result<Point, String> {
    let Some([a, b]) = point.as_array() else {
        return Err("expected a numeric pair".into());
    };
    let number = |n: &Value| {
        n.as_f64()
            .map(f32_from_f64)
            .ok_or_else(|| "expected number".to_string())
    };
    Ok([number(a)?, number(b)?])
}
pub(super) fn json([x, z]: Point) -> Value {
    array(vec![float(x.into()), float(z.into())])
}
pub(super) fn parse(value: &Value) -> Result<Vec<Point>, String> {
    let Some(raw) = value.get("polygon") else {
        return Ok(vec![]);
    };
    let points = raw.as_array().ok_or("expected polygon array")?;
    if !(3..=256).contains(&points.len()) {
        return Err("expected 3 to 256 polygon corners".into());
    }
    points.iter().map(pair).collect()
}

/// Horizontal strips share the same crossing test as the complete outline.
/// Both ends of each edge belong to the index, including horizontal edges.
#[derive(Debug)]
pub(super) struct Polygon {
    points: Vec<Point>,
    pub(super) lo: Point,
    pub(super) hi: Point,
    strips: Vec<Vec<(Point, Point)>>,
}

impl Polygon {
    pub(super) fn new(points: Vec<Point>) -> Self {
        let lo = std::array::from_fn(|i| points.iter().map(|p| p[i]).fold(f32::MAX, f32::min));
        let hi = std::array::from_fn(|i| points.iter().map(|p| p[i]).fold(f32::MIN, f32::max));
        let mut result = Self {
            points,
            lo,
            hi,
            strips: Vec::new(),
        };
        if result.points.len() >= 24 {
            result.strips.resize(16, Vec::new());
            for (a, b) in edges(&result.points) {
                let first = result.strip(a[1].min(b[1]));
                let last = result.strip(a[1].max(b[1]));
                for row in &mut result.strips[first..=last] {
                    row.push((a, b));
                }
            }
        }
        result
    }

    fn strip(&self, z: f32) -> usize {
        let y = (z - self.lo[1]) * 16. / (self.hi[1] - self.lo[1]);
        usize::try_from(genos_math::floor_i32(f64::from(y)))
            .unwrap_or_default()
            .min(15)
    }

    pub(super) fn contains(&self, x: f32, z: f32) -> bool {
        if x < self.lo[0] || z < self.lo[1] || x > self.hi[0] || z > self.hi[1] {
            return false;
        }
        if self.strips.is_empty() {
            return contains(edges(&self.points), x, z);
        }
        contains(self.strips[self.strip(z)].iter().copied(), x, z)
    }

    /// Distances beyond reach do not contribute to the footprint.
    pub(super) fn edge_distance(&self, x: f32, z: f32, reach: f32) -> f32 {
        if self.strips.is_empty() {
            return distance(edges(&self.points), x, z);
        }
        // Include rounding in the projected segment endpoint before culling.
        let pad = reach + 8. * f32::EPSILON * self.lo[1].abs().max(self.hi[1].abs()).max(z.abs());
        let rows = &self.strips[self.strip(z - pad)..=self.strip(z + pad)];
        if rows.len() > 3 {
            return distance(edges(&self.points), x, z);
        }
        distance(rows.iter().flatten().copied(), x, z)
    }
}

#[derive(Clone, Copy)]
pub(super) struct Area<'a> {
    pub exclusions: Option<&'a super::exclusion::Exclusions>,
    pub layers: &'a [super::TerrainLayer],
    pub stroke: Stroke,
    pub polygon: Option<&'a Polygon>,
}

impl Area<'_> {
    pub fn grows(&self, x: f32, z: f32) -> bool {
        if self.exclusions.is_some_and(|e| e.blocks([x, z], 0., false)) {
            return false;
        }
        self.layers.is_empty()
            || super::terrain::planted(
                self.layers,
                [x, z],
                super::mix(x.to_bits() ^ super::mix(z.to_bits()) ^ self.stroke.seed),
                super::terrain::Stream::Ground,
            )
            .is_some()
    }
    pub fn contains(&self, x: f32, z: f32) -> bool {
        let Some(points) = self.polygon else {
            return self.stroke.contains(x, z);
        };
        points.contains(x, z)
    }
    pub fn edge_distance(&self, x: f32, z: f32, reach: f32) -> f32 {
        let Some(points) = self.polygon else {
            return ((x - self.stroke.center[0]).hypot(z - self.stroke.center[1])
                - self.stroke.radius)
                .abs();
        };
        points.edge_distance(x, z, reach)
    }
}

impl Grass {
    #[must_use]
    pub fn polygon(&self, index: usize) -> Option<&[[f32; 2]]> {
        self.polygons
            .get(&index)
            .map(|polygon| polygon.points.as_slice())
    }
    #[must_use]
    pub fn contains_point(&self, index: usize, [x, z]: [f32; 2]) -> bool {
        self.strokes.get(index).is_some_and(|&stroke| {
            self.polygons
                .get(&index)
                .map_or_else(|| stroke.contains(x, z), |polygon| polygon.contains(x, z))
        })
    }
    pub(super) fn area(&self, index: usize, stroke: Stroke) -> Area<'_> {
        Area {
            exclusions: self.exclusions.as_deref(),
            layers: self.terrain_layers(index),
            stroke,
            polygon: self.polygons.get(&index).map(AsRef::as_ref),
        }
    }
}

pub(super) fn distance(segments: impl Iterator<Item = (Point, Point)>, x: f32, z: f32) -> f32 {
    segments
        .map(|([a, b], [u, v])| {
            let (dx, dz) = (u - a, v - b);
            let t = (((x - a) * dx + (z - b) * dz) / (dx * dx + dz * dz)).clamp(0., 1.);
            (x - a - t * dx).hypot(z - b - t * dz)
        })
        .fold(f32::MAX, f32::min)
}

pub(super) fn contains(segments: impl Iterator<Item = (Point, Point)>, x: f32, z: f32) -> bool {
    let mut inside = false;
    for (a, b) in segments {
        if z < a[1].min(b[1]) || z > a[1].max(b[1]) {
            continue;
        }
        let side = turn(a, b, [x, z]);
        if side == 0. && between(a, b, [x, z]) {
            return true;
        }
        if (a[1] > z) != (b[1] > z) && ((b[1] > a[1]) == (side > 0.)) {
            inside = !inside;
        }
    }
    inside
}

/// Clip the horizontal crossing test to a placement tile once per stroke.
/// An edge beyond the right side can still affect the crossing parity.
pub(super) enum TileMask {
    Disc(Stroke),
    Full,
    Boundary(Vec<(Point, Point)>),
}

impl TileMask {
    pub fn new(area: Area<'_>, lo: Point, hi: Point) -> Option<Self> {
        let Some(points) = area.polygon else {
            return Some(Self::Disc(area.stroke));
        };
        let segments: Vec<_> = edges(&points.points)
            .filter(|(a, b)| {
                a[1].min(b[1]) <= hi[1] && a[1].max(b[1]) >= lo[1] && a[0].max(b[0]) >= lo[0]
            })
            .collect();
        if segments.iter().all(|(a, b)| a[0].min(b[0]) > hi[0]) {
            return contains(segments.iter().copied(), lo[0], lo[1]).then_some(Self::Full);
        }
        Some(Self::Boundary(segments))
    }

    /// Valid up to the margin included when building the tile mask.
    pub fn clearance(&self, x: f32, z: f32) -> f32 {
        match self {
            Self::Full => f32::INFINITY,
            Self::Disc(stroke) => {
                ((x - stroke.center[0]).hypot(z - stroke.center[1]) - stroke.radius).abs()
            }
            Self::Boundary(segments) => distance(segments.iter().copied(), x, z),
        }
    }

    pub fn contains(&self, x: f32, z: f32) -> bool {
        match self {
            Self::Full => true,
            Self::Disc(stroke) => stroke.contains(x, z),
            Self::Boundary(segments) => contains(segments.iter().copied(), x, z),
        }
    }

    /// Deepest interior point of a disc, used when every sampled root fails
    /// the wind-radius clearance of a small painted patch.
    pub fn disc_center(&self) -> Option<Point> {
        match self {
            Self::Disc(stroke) => Some(stroke.center),
            Self::Full | Self::Boundary(_) => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_concave_outlines_preserve_boundaries_and_clearance_across_strips() {
        let mut points: Vec<_> = (0_i16..=32)
            .map(|i| [-80000. + f32::from(i % 2), 73000. + f32::from(i)])
            .collect();
        points.extend([[-79990., 73032.], [-79990., 73000.]]);
        let outline = Polygon::new(points.clone());
        for i in -4_i16..=44 {
            for j in -4_i16..=132 {
                let x = -80000. + f32::from(i) / 4.;
                let z = 73000. + f32::from(j) / 4.;
                assert_eq!(outline.contains(x, z), contains(edges(&points), x, z));
                let full = distance(edges(&points), x, z);
                for reach in [0., 0.25, 1., 4.] {
                    let near = outline.edge_distance(x, z, reach);
                    assert_eq!(near <= reach, full <= reach);
                    assert_eq!(near.min(reach).to_bits(), full.min(reach).to_bits());
                }
            }
        }
    }
}
