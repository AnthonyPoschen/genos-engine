//! Deterministic plant geometry in local, unit-height coordinates. Generate a
//! plant once per palette entry. All placements and cameras use that plant.
mod deciduous;
mod fir;
mod garden;
pub use garden::Habit;

use genos_math::Vec3;
use std::f32::consts::TAU;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlantKind {
    Fir,
    Broadleaf,
    Shrub,
    Grass,
}

impl PlantKind {
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            PlantKind::Fir => "fir",
            PlantKind::Broadleaf => "broadleaf",
            PlantKind::Shrub => "shrub",
            PlantKind::Grass => "grass",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Detail {
    Source,
    Economy,
    Near,
    Middle,
    Far,
}

/// Shape controls in addition to the seed's individual variation. Positions
/// are fractions of plant height. Zero bend leaves the natural stem intact.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Growth {
    /// Primary branches or grass blades, bounded to 2..=255.
    pub branches: u8,
    /// Horizontal reach relative to the natural habit, 0.25..=2.
    pub spread: f32,
    /// Additional tip rise per unit of reach, -0.5..=0.5.
    pub lift: f32,
    /// Horizontal displacement at the tip, along local X and Z, ±0.4.
    pub bend: [f32; 2],
}

impl Growth {
    pub(crate) fn bounded(self) -> Self {
        let limit = |v: f32, min, max, fallback| {
            if v.is_finite() {
                v.clamp(min, max)
            } else {
                fallback
            }
        };
        Self {
            branches: self.branches.max(2),
            spread: limit(self.spread, 0.25, 2., 1.),
            lift: limit(self.lift, -0.5, 0.5, 0.),
            bend: self.bend.map(|v| limit(v, -0.4, 0.4, 0.)),
        }
    }

    // Cubic Hermite spline with zero slope at the anchored root and tip.
    // Apply the same displacement to the stem and its attachments at every LOD.
    pub(crate) fn stem(self, point: Vec3) -> Vec3 {
        let t = point.y.clamp(0., 1.);
        point + Vec3::new(self.bend[0], 0., self.bend[1]) * (t * t * (3. - 2. * t))
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlantRecipe {
    pub kind: PlantKind,
    pub habit: Option<Habit>,
    pub seed: u32,
    pub growth: Growth,
}

impl PlantRecipe {
    #[must_use]
    pub const fn new(kind: PlantKind, seed: u32) -> Self {
        let branches = match kind {
            PlantKind::Fir => 84,
            PlantKind::Broadleaf => 18,
            PlantKind::Shrub => 10,
            PlantKind::Grass => 36,
        };
        Self {
            kind,
            seed,
            habit: None,
            growth: Growth {
                branches,
                spread: 1.,
                lift: 0.,
                bend: [0.; 2],
            },
        }
    }

    #[must_use]
    pub fn generate(self) -> Plant {
        let growth = self.growth.bounded();
        let shape = if let Some(habit) = self.habit {
            Shape::Garden(habit, self.seed, growth)
        } else {
            match self.kind {
                PlantKind::Fir => Shape::Fir(fir::grow(self.seed, growth)),
                PlantKind::Broadleaf | PlantKind::Shrub => Shape::Crown(deciduous::grow(
                    self.seed,
                    self.kind == PlantKind::Shrub,
                    growth,
                )),
                PlantKind::Grass => Shape::Grass(self.seed, growth),
            }
        };
        Plant {
            kind: self.kind,
            shape,
        }
    }
}

/// Branch plans are shared across detail levels. Individual leaves and
/// needles are expanded only when their geometry is requested.
pub struct Plant {
    kind: PlantKind,
    shape: Shape,
}

enum Shape {
    Garden(Habit, u32, Growth),
    Fir(fir::Fir),
    Crown(deciduous::Crown),
    Grass(u32, Growth),
}

impl Plant {
    #[must_use]
    pub fn economy_levels(&self) -> [PlantGeometry; 4] {
        [Detail::Economy, Detail::Near, Detail::Middle, Detail::Far].map(|detail| self.mesh(detail))
    }
    #[must_use]
    pub fn levels(&self) -> [PlantGeometry; 4] {
        [Detail::Source, Detail::Near, Detail::Middle, Detail::Far].map(|detail| self.mesh(detail))
    }

    #[must_use]
    pub fn mesh(&self, detail: Detail) -> PlantGeometry {
        let mut parts = Branches::default();
        self.emit(&mut parts, detail);
        parts.common
    }

    /// Returns [shared trunk and limbs, original limbs, alternative limbs].
    /// Instance the shared part at every site and exactly one of the other
    /// two at each site. Keep the same choice across detail levels.
    /// Grass and plants with fewer than four limbs use a single mesh.
    #[must_use]
    pub fn branch_parts(&self, detail: Detail) -> Option<[PlantGeometry; 3]> {
        let count = match &self.shape {
            Shape::Fir(fir) => fir.branch_count(),
            Shape::Crown(crown) => crown.branch_count(),
            Shape::Garden(..) | Shape::Grass(..) => return None,
        };
        if count < 4 {
            return None;
        }
        let mut parts = Branches {
            common: Mesh::default(),
            choices: Some([Mesh::default(), Mesh::default()]),
        };
        self.emit(&mut parts, detail);
        let [original, alternative] = parts.choices?;
        Some([parts.common, original, alternative])
    }

    fn emit(&self, parts: &mut Branches, detail: Detail) {
        match &self.shape {
            Shape::Garden(habit, seed, growth) => {
                habit.emit(&mut parts.common, *seed, *growth, detail);
                return;
            }
            Shape::Fir(fir) => fir.emit(parts, detail),
            Shape::Crown(crown) => crown.emit(parts, detail),
            Shape::Grass(seed, growth) => {
                let level = match detail {
                    Detail::Source | Detail::Economy => 0,
                    Detail::Near => 1,
                    Detail::Middle => 2,
                    Detail::Far => 3,
                };
                tuft(&mut parts.common, *seed, level, *growth);
            }
        }
        self.shade(&mut parts.common);
        if let Some(choices) = &mut parts.choices {
            for choice in choices {
                self.shade(choice);
            }
        }
    }

    fn shade(&self, mesh: &mut Mesh) {
        if self.kind != PlantKind::Grass {
            // Darker mature growth near the stem, brighter growth at exposed tips.
            for ([x, y, z], color) in mesh.vertices.iter().zip(&mut mesh.colors) {
                let rim = if self.kind == PlantKind::Fir {
                    0.24 * (1. - y).max(0.) + 0.06
                } else if self.kind == PlantKind::Broadleaf {
                    0.29
                } else {
                    0.42
                };
                let exposure = (x.hypot(*z) / rim).clamp(0., 1.);
                let high = (y * 1.7 - 0.65).clamp(0., 1.);
                let shade = 0.32 + 0.74 * exposure + 0.34 * high;
                for c in color {
                    *c *= shade;
                }
            }
        }
    }
}

#[derive(Default)]
struct Branches {
    common: Mesh,
    choices: Option<[Mesh; 2]>,
}

impl Branches {
    // Use the same ordinal even when a coarser level skips a limb. Index
    // zero survives the far fir's thinning to every other bough.
    fn limb(&mut self, index: usize, mut emit: impl FnMut(&mut Mesh, bool)) {
        if let Some([original, alternative]) =
            self.choices.as_mut().filter(|_| index.is_multiple_of(4))
        {
            emit(original, false);
            emit(alternative, true);
        } else {
            emit(&mut self.common, false);
        }
    }
}

// Change direction and reach about the parent anchor, then give the
// alternative's shoots their own deterministic stream.
struct Variation {
    yaw: f32,
    reach: f32,
    rise: f32,
    shoots: Seed,
}

impl Variation {
    fn new(seed: Seed) -> Self {
        let mut shoots = Seed(seed.0 ^ 0xb8c2_a713);
        let side = if shoots.next() < 0.5 { -1. } else { 1. };
        Self {
            yaw: side * (0.18 + 0.29 * shoots.next()),
            reach: 0.85 + 0.30 * shoots.next(),
            rise: 0.88 + 0.24 * shoots.next(),
            shoots,
        }
    }

    fn rotate(&self, offset: Vec3) -> Vec3 {
        let (s, c) = self.yaw.sin_cos();
        Vec3::new(
            c * offset.x - s * offset.z,
            offset.y,
            s * offset.x + c * offset.z,
        )
    }
}

/// Parallel streams for triangle-list rendering.
#[derive(Default, Debug, PartialEq)]
pub struct PlantGeometry {
    pub vertices: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub colors: Vec<[f32; 3]>,
}

type Mesh = PlantGeometry;

#[derive(Clone, Copy)]
struct Seed(u32);
impl Seed {
    const MULTIPLIER: u32 = 1_664_525;
    const INCREMENT: u32 = 1_013_904_223;
    fn next(&mut self) -> f32 {
        self.0 = self
            .0
            .wrapping_mul(Self::MULTIPLIER)
            .wrapping_add(Self::INCREMENT);
        let [_, _, a, b] = self.0.to_le_bytes();
        f32::from(u16::from_le_bytes([a, b])) / 65536.
    }

    // Reserve a subtree's stream. Descendants omitted at a coarse level
    // must never change the position or colour of a sibling.
    fn reserve(&mut self, mut draws: usize) -> Self {
        let start = *self;
        // Compose powers of x -> a*x+b modulo 2^32, so entire sprays of
        // discarded needles cost only a logarithmic number of steps.
        let (mut a, mut b) = (Self::MULTIPLIER, Self::INCREMENT);
        while draws != 0 {
            if draws & 1 != 0 {
                self.0 = self.0.wrapping_mul(a).wrapping_add(b);
            }
            b = b.wrapping_mul(a.wrapping_add(1));
            a = a.wrapping_mul(a);
            draws >>= 1;
        }
        start
    }
}

fn xyz(v: Vec3) -> [f32; 3] {
    [v.x, v.y, v.z]
}

impl Mesh {
    fn tri(&mut self, [a, b, c]: [Vec3; 3], color: Vec3) {
        let n = (b - a).cross(c - a);
        let len = n.length();
        if len <= 0. {
            return;
        }
        let n = n * (1. / len);
        let n = if n.y < 0. { n * -1. } else { n };
        let normal = (n + Vec3::Y * 0.48).normalize();
        self.vertices.extend([xyz(a), xyz(b), xyz(c)]);
        self.normals.extend([xyz(normal); 3]);
        self.colors.extend([xyz(color); 3]);
    }

    fn wood(&mut self, a: Vec3, b: Vec3, r0: f32, r1: f32, sides: u8, color: Vec3) {
        if sides >= 10 {
            self.bark(a, b, r0, r1, color);
            return;
        }
        let dir = (b - a).normalize();
        let axis = if dir.y.abs() < 0.9 { Vec3::Y } else { Vec3::X };
        let right = dir.cross(axis).normalize();
        let up = dir.cross(right);
        let radial = |i: u8| {
            let (s, c) = (TAU * f32::from(i % sides) / f32::from(sides)).sin_cos();
            right * c + up * s
        };
        for i in 0..sides {
            let p = radial(i);
            let q = radial(i + 1);
            let tint = color * (0.78 + 0.26 * (f32::from(i) * 3.8).cos());
            let rim = a + p * r0;
            let tip = b + q * r1;
            self.tri([rim, a + q * r0, tip], tint);
            self.tri([rim, tip, b + p * r1], tint);
        }
    }
    // Keep the same ridges across trunk segments. Vary colour along each
    // ridge to break long, uniform strips at eye height.
    fn bark(&mut self, a: Vec3, b: Vec3, r0: f32, r1: f32, color: Vec3) {
        const SIDES: u8 = 48;
        let ring = |side: u8, y: f32| {
            let azimuth = TAU * f32::from(side % SIDES) / f32::from(SIDES);
            let phase = azimuth
                + 0.032 * (y * 28. + azimuth * 4.).sin()
                + 0.012 * (y * 93. + azimuth * 11.).cos();
            let radius =
                1. + 0.061 * (13. * phase + 11. * y).cos() + 0.083 * (21. * phase + y * 9.).sin();
            Vec3::new(phase.cos(), 0., phase.sin()) * radius
        };
        for band in 0..4u8 {
            let fraction = f32::from(band) * 0.25;
            let point = |side: u8, f| {
                let center = a.lerp(b, f);
                let angle = f32::from(side % SIDES);
                let offset = ring(side, center.y);
                let streak = (angle * 57.43 + center.y * 23.).sin();
                let fleck = (angle * 45.48 + center.y * 342.).sin();
                let tone = 0.86 + 0.32 * streak + 0.26 * fleck + 1.4 * (offset.length() - 1.);
                let pigment =
                    color * tone + Vec3::new(0.021, 0.025, 0.015) * (fleck + streak - 0.63).max(0.);
                (center + offset * (r0 + (r1 - r0) * f), pigment)
            };
            for side in 0..SIDES {
                let left = point(side, fraction);
                let right = point(side + 1, fraction);
                let upper_left = point(side, fraction + 0.25);
                let upper_right = point(side + 1, fraction + 0.25);
                for face in [[left, right, upper_left], [upper_left, right, upper_right]] {
                    let start = self.colors.len();
                    self.tri(face.map(|v| v.0), color);
                    for (vertex, (_, pigment)) in self.colors[start..].iter_mut().zip(face) {
                        *vertex = xyz(pigment);
                    }
                }
            }
        }
    }
}

fn tuft(mesh: &mut Mesh, seed: u32, level: usize, growth: Growth) {
    let mut rng = Seed(seed);
    let hue = rng.next();
    let green = Vec3::new(
        0.065 + 0.085 * hue,
        0.143 + 0.066 * hue,
        0.028 + 0.018 * hue,
    );
    if hue > 0.5 {
        for _ in 0..3 {
            let top = growth.stem(Vec3::new(
                rng.next() * 0.5 - 0.25,
                1.0 + 0.42 * rng.next(),
                rng.next() * 0.5 - 0.25,
            ));
            if level > 0 {
                continue;
            }
            let ochre = Vec3::new(0.36, 0.275, 0.119);
            mesh.wood(Vec3::Y * (-0.09), top, 0.004, 0.002, 3, ochre * 0.52);
            for floret in 0..16u8 {
                let h = f32::from(floret) / 16.;
                let (s, c) = (f32::from(floret) * 2.4).sin_cos();
                let bud = top * (0.78 + 0.22 * h);
                let wing = Vec3::new(-s, 0., c) * 0.009;
                let end = bud + Vec3::new(c, 0., s) * (0.043 - 0.028 * h) + Vec3::Y * 0.068;
                mesh.tri([bud - wing, bud + wing, end], ochre * (0.75 + h * 0.74));
            }
        }
    }
    let count = u16::from(growth.branches) * [36u16, 22, 12, 5][level] / 36;
    for blade in 0..count.max(1) {
        let angle = 2.4 * f32::from(blade) + 0.6 * rng.next();
        let (sin, cos) = angle.sin_cos();
        let out = Vec3::new(cos, 0., sin);
        let side = Vec3::new(-sin, 0., cos);
        let end = 0.54 + 0.61 * rng.next();
        let reach = (0.11 + 0.88 * rng.next()) * growth.spread;
        let width = (0.012 + 0.022 * rng.next()) * [1., 1.55, 3.4, 7.][level];
        let twist = (rng.next() - 0.5) * 2.6;
        let root = out * (0.30 * rng.next()) - Vec3::Y * 0.1;
        let pigment = if rng.next() < 0.16 {
            Vec3::new(0.31, 0.234, 0.086)
        } else {
            green
        } * (0.64 + 0.58 * rng.next());
        let row = |t: f32| {
            let center = growth.stem(
                root + Vec3::Y * ((end + growth.lift * reach) * t - reach * t * t * t * 0.52)
                    + out * (reach * t * t),
            );
            let across =
                (side * (twist * t).cos() + out * (twist * t).sin()) * (width * (1. - t * t));
            [center - across, center + across]
        };
        if level >= 2 {
            let [a, b] = row(0.);
            mesh.tri([a, b, row(0.9)[0]], pigment * 0.72);
            continue;
        }
        if level == 1 {
            let [a, b] = row(0.);
            let [c, d] = row(0.58);
            mesh.tri([a, b, c], pigment * 0.46);
            mesh.tri([c, b, d], pigment * 0.68);
            mesh.tri([c, d, row(1.)[0]], pigment);
            continue;
        }
        for step in 0..5u8 {
            let [a, b] = row(f32::from(step) * 0.2);
            let [p, q] = row(f32::from(step + 1) * 0.2);
            let color = pigment * (0.36 + 0.20 * f32::from(step));
            mesh.tri([a, b, p], color);
            if step < 4 {
                mesh.tri([p, b, q], color);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Detail, PlantGeometry, PlantKind, PlantRecipe};

    #[test]
    fn skipping_a_subtree_preserves_the_next_sibling() {
        for draws in [0, 1, 7, 88, 104, 140, 1752, 2610] {
            let mut jumped = super::Seed(73);
            let mut iterated = jumped.reserve(draws);
            for _ in 0..draws {
                iterated.next();
            }
            assert_eq!(iterated.0, jumped.0);
        }
    }

    #[test]
    fn seed_and_growth_fix_each_level_regardless_of_request_order() {
        for kind in [
            PlantKind::Fir,
            PlantKind::Broadleaf,
            PlantKind::Shrub,
            PlantKind::Grass,
        ] {
            let mut recipe = PlantRecipe::new(kind, 73);
            recipe.growth.bend = [0.19, -0.12];
            recipe.growth.lift = 0.28;
            recipe.growth.spread = 1.5;
            recipe.growth.branches = 8;
            let plant = recipe.generate();
            let levels = plant.levels();
            let rebuilt = recipe.generate();
            for (detail, actual) in [Detail::Source, Detail::Near, Detail::Middle, Detail::Far]
                .into_iter()
                .zip(levels)
                .rev()
            {
                assert_eq!(actual, rebuilt.mesh(detail));
                assert!(actual
                    .vertices
                    .iter()
                    .chain(&actual.normals)
                    .flatten()
                    .all(|v| v.is_finite()));
            }
            let source = plant.mesh(Detail::Source);
            assert_ne!(
                source,
                PlantRecipe::new(kind, 73).generate().mesh(Detail::Source)
            );
            assert_ne!(
                source,
                PlantRecipe { seed: 74, ..recipe }
                    .generate()
                    .mesh(Detail::Source)
            );
            if kind == PlantKind::Grass {
                assert_eq!(source, plant.mesh(Detail::Economy));
            }
        }
    }

    // The split changes submission order. Compare exact triangle multisets,
    // preserving winding, normals and pigment, including duplicate faces.
    fn triangles(meshes: &[&PlantGeometry]) -> Vec<[[[u32; 3]; 3]; 3]> {
        let mut faces = Vec::new();
        for mesh in meshes {
            assert_eq!(mesh.vertices.len() % 3, 0);
            assert_eq!(mesh.vertices.len(), mesh.normals.len());
            assert_eq!(mesh.vertices.len(), mesh.colors.len());
            for start in (0..mesh.vertices.len()).step_by(3) {
                faces.push(std::array::from_fn(|corner| {
                    let i = start + corner;
                    [mesh.vertices[i], mesh.normals[i], mesh.colors[i]].map(|v| v.map(f32::to_bits))
                }));
            }
        }
        faces.sort_unstable();
        faces
    }

    #[test]
    fn shared_branches_and_one_choice_reconstruct_each_level() -> Result<(), &'static str> {
        for kind in [PlantKind::Fir, PlantKind::Broadleaf, PlantKind::Shrub] {
            let recipe = PlantRecipe::new(kind, 128);
            let plant = recipe.generate();
            for detail in [
                Detail::Source,
                Detail::Economy,
                Detail::Near,
                Detail::Middle,
                Detail::Far,
            ] {
                let full = plant.mesh(detail);
                let [common, original, alternative] =
                    plant.branch_parts(detail).ok_or("missing branches")?;
                let counts = [&common, &original, &alternative].map(|part| part.vertices.len() / 3);
                eprintln!("{kind:?} {detail:?} triangles shared/original/alternative {counts:?}");
                assert!(counts[0] > counts[1] && counts[1] > 0);
                assert_eq!(counts[1], counts[2]);
                assert!(
                    triangles(&[&common, &original]) == triangles(&[&full]),
                    "{kind:?} {detail:?} original changed"
                );
                assert_ne!(original.vertices, alternative.vertices);
                assert!(alternative.vertices.iter().flatten().all(|x| x.is_finite()));
                let rebuilt = recipe
                    .generate()
                    .branch_parts(detail)
                    .ok_or("missing rebuilt branches")?;
                assert_eq!(rebuilt, [common, original, alternative]);
            }
            let mut sparse = recipe;
            sparse.growth.branches = 3;
            assert!(sparse.generate().branch_parts(Detail::Far).is_none());
        }
        assert!(PlantRecipe::new(PlantKind::Grass, 128)
            .generate()
            .branch_parts(Detail::Source)
            .is_none());
        Ok(())
    }

    // Orthographic, two-sided pixel coverage. Compare intersection as well as
    // total area so plugging one gap cannot hide the opening of another.
    fn mask(mesh: &PlantGeometry, yaw: f32) -> Vec<bool> {
        let (sin, cos) = yaw.sin_cos();
        let samples: Vec<_> = (-192i16..192)
            .map(|i| (f32::from(i) + 0.5) / 192.)
            .collect();
        let mut pixels = vec![false; samples.len() * samples.len()];
        for triangle in mesh.vertices.as_chunks::<3>().0 {
            let points = triangle.map(|[x, y, z]| [x * cos + z * sin, y - 0.5]);
            let bounds = |axis: usize| {
                let coords = points.map(|p| p[axis]);
                let lo = coords[0].min(coords[1]).min(coords[2]);
                let hi = coords[0].max(coords[1]).max(coords[2]);
                samples.partition_point(|v| *v < lo)..samples.partition_point(|v| *v <= hi)
            };
            let columns = bounds(0);
            let [a, b, c] = points;
            for j in bounds(1) {
                for i in columns.clone() {
                    let edge = |p: [f32; 2], q: [f32; 2]| {
                        (q[0] - p[0]) * (samples[j] - p[1]) - (q[1] - p[1]) * (samples[i] - p[0])
                    };
                    let e = [edge(a, b), edge(b, c), edge(c, a)];
                    if e.iter().all(|d| *d >= 0.) || e.iter().all(|d| *d <= 0.) {
                        pixels[j * samples.len() + i] = true;
                    }
                }
            }
        }
        pixels
    }

    #[test]
    fn economy_preserves_projected_cover_with_fewer_triangles() {
        for kind in [PlantKind::Fir, PlantKind::Broadleaf, PlantKind::Shrub] {
            for seed in [13, 79, 1531] {
                let plant = PlantRecipe::new(kind, seed).generate();
                let source = plant.mesh(Detail::Source);
                let economy = plant.mesh(Detail::Economy);
                assert!(economy.vertices.len() * 4 < source.vertices.len());
                for yaw in [0., 1.19] {
                    let full = mask(&source, yaw);
                    let low = mask(&economy, yaw);
                    let covered = full.iter().filter(|v| **v).count();
                    let reduced = low.iter().filter(|v| **v).count();
                    let common = full.iter().zip(&low).filter(|(a, b)| **a && **b).count();
                    eprintln!("{kind:?} {seed} {yaw}: {} -> {} triangles, {covered} -> {reduced} pixels, {common} common",source.vertices.len()/3,economy.vertices.len()/3);
                    assert!(covered > 0);
                    assert!(
                        common * 100 >= covered * 90,
                        "{kind:?} seed={seed} yaw={yaw}"
                    );
                    assert!(
                        reduced.abs_diff(covered) * 100 <= covered * 6,
                        "{kind:?} seed={seed} yaw={yaw}"
                    );
                }
            }
        }
    }
}
