use genos_scene::{MeshSnapshot, SnapshotMaps, SnapshotTexture};
use genos_weapons::Mechanism;
use std::sync::Arc;

const SIDES: u16 = 16;
const FLASH_LENGTH: f64 = 0.03;

pub(crate) fn flash_park([x, y, z]: [f64; 3]) -> [f64; 3] {
    [x, y, z - FLASH_LENGTH * 0.5]
}

pub(crate) fn flash(
    snapshot: &mut MeshSnapshot,
    park: [f64; 3],
    joint: u16,
    place: impl Fn([f64; 3]) -> [f32; 3],
) -> std::ops::Range<u32> {
    let [x, y, z] = flash_park(park);
    let half = 0.009;
    let tip = z + FLASH_LENGTH;
    let base = u32::try_from(snapshot.positions.len()).unwrap_or_default();
    for point in [
        [x - half, y, z],
        [x + half, y, z],
        [x + half * 0.3, y, tip],
        [x - half * 0.3, y, tip],
        [x, y - half, z],
        [x, y + half, z],
        [x, y + half * 0.3, tip],
        [x, y - half * 0.3, tip],
    ] {
        snapshot.positions.push(place(point));
        snapshot.weights.push(Some((u32::from(joint), 1.0)));
        snapshot
            .skin_influences
            .push(([joint, 0, 0, 0], [1.0, 0.0, 0.0, 0.0]));
    }
    snapshot.held_maps.push(SnapshotMaps::default());
    let set = u16::try_from(snapshot.held_maps.len()).unwrap_or(u16::MAX);
    let first = u32::try_from(snapshot.faces.len()).unwrap_or(u32::MAX);
    for face in [[0, 1, 2, 3], [3, 2, 1, 0], [4, 5, 6, 7], [7, 6, 5, 4]] {
        snapshot.faces.push(face.map(|i| base + i).to_vec());
        snapshot.face_maps.push(set);
        snapshot.face_colors.push(Some([1.0, 0.78, 0.3]));
        snapshot.face_uvs.push(Vec::new());
    }
    first..u32::try_from(snapshot.faces.len()).unwrap_or(u32::MAX)
}

#[derive(Clone, Copy)]
pub(crate) enum Cartridge {
    Spent,
    Live,
    Projectile,
}

#[derive(Clone, Copy)]
struct Finish(u8);

const BRASS: Finish = Finish(0);
const EDGE: Finish = Finish(1);
const GROOVE: Finish = Finish(2);
const PRIMER: Finish = Finish(3);
const SOOT: Finish = Finish(4);
const COPPER: Finish = Finish(5);
const NECK: Finish = Finish(6);
const PALETTE: [([u8; 3], u8, u8); 7] = [
    ([215, 157, 71], 86, 228),
    ([248, 200, 115], 68, 235),
    ([123, 80, 34], 123, 196),
    ([197, 177, 141], 107, 220),
    ([42, 29, 20], 179, 67),
    ([194, 99, 54], 91, 217),
    ([181, 122, 59], 109, 213),
];

pub(crate) fn material(snapshot: &mut MeshSnapshot) -> u16 {
    let texture = |name: &str, channel: fn(([u8; 3], u8, u8)) -> [u8; 3]| {
        let rgba = PALETTE
            .into_iter()
            .flat_map(|p| {
                let [r, g, b] = channel(p);
                [r, g, b, 255]
            })
            .collect();
        Some(Arc::new(SnapshotTexture {
            path: format!("cartridge/{name}"),
            width: u32::try_from(PALETTE.len()).unwrap_or_default(),
            height: 1,
            rgba,
        }))
    };
    snapshot.held_maps.push(SnapshotMaps {
        texture: texture("brass", |p| p.0),
        roughness_map: texture("roughness", |p| [p.1; 3]),
        metallic_map: texture("metallic", |p| [p.2; 3]),
        ..SnapshotMaps::default()
    });
    snapshot.face_maps.resize(snapshot.faces.len(), 0);
    snapshot.face_uvs.resize(snapshot.faces.len(), Vec::new());
    snapshot.face_colors.resize(snapshot.faces.len(), None);
    u16::try_from(snapshot.held_maps.len()).unwrap_or(u16::MAX)
}

pub(crate) fn projectile_park(mech: &Mechanism) -> [f64; 3] {
    let [x, y, z] = mech.park;
    [x, y, z - 0.8 * mech.ejection.length]
}

impl Cartridge {
    fn profile(self, len: f64, radius: f64) -> Vec<(f64, f64, Finish)> {
        let (neck, taper, shoulder, bullet) = if len < 5.0 * radius {
            (0.97, 0.98, None, 2.1)
        } else if len < 8.0 * radius {
            (0.75, 0.88, Some((0.79, 0.86)), 3.0)
        } else {
            (0.66, 0.94, Some((0.79, 0.87)), 2.55)
        };
        if matches!(self, Self::Projectile) {
            let tip = radius * bullet;
            let width = neck - 0.065;
            return vec![
                (width, len, COPPER),
                (width, len + tip * 0.21, COPPER),
                (width * 0.84, len + tip * 0.56, COPPER),
                (width * 0.51, len + tip * 0.83, COPPER),
                (width * 0.14, len + tip, COPPER),
            ];
        }
        let mut rings = Vec::new();
        if matches!(self, Self::Spent) {
            rings.extend([(0.09, 0.08 * radius, SOOT), (0.18, 0.01 * radius, GROOVE)]);
        }
        rings.extend([
            (0.41, 0.01 * radius, PRIMER),
            (0.46, 0.05 * radius, GROOVE),
            (0.5, 0.0, GROOVE),
            (0.95, 0.0, BRASS),
            (1.0, 0.05 * radius, EDGE),
            (1.0, 0.23 * radius, BRASS),
            (0.85, 0.29 * radius, EDGE),
            (0.85, 0.46 * radius, GROOVE),
            (1.0, 0.63 * radius, BRASS),
        ]);
        if let Some((start, end)) = shoulder {
            rings.extend([(taper, len * start, BRASS), (neck, len * end, NECK)]);
        }
        rings.extend([
            (neck, len - 0.035 * radius, BRASS),
            (neck - 0.02, len, EDGE),
            (neck - 0.065, len, EDGE),
        ]);
        if matches!(self, Self::Spent) {
            rings.extend([
                (neck - 0.065, len - 0.12 * radius, GROOVE),
                (neck - 0.065, len * 0.52, SOOT),
            ]);
        }
        rings
    }

    pub(crate) fn append(
        self,
        snapshot: &mut MeshSnapshot,
        mech: &Mechanism,
        joint: u16,
        set: u16,
        place: impl Fn([f64; 3]) -> [f32; 3],
    ) -> std::ops::Range<u32> {
        let [x, y, z] = match self {
            Self::Projectile => projectile_park(mech),
            Self::Live | Self::Spent => mech.park,
        };
        let (length, radius) = (mech.ejection.length, mech.ejection.radius);
        let first = u32::try_from(snapshot.faces.len()).unwrap_or(u32::MAX);
        let mut face = |indices: Vec<u32>, finish: Finish| {
            let u =
                (f32::from(finish.0) + 0.5) / f32::from(u8::try_from(PALETTE.len()).unwrap_or(1));
            let uv = [u, 0.5];
            snapshot.face_uvs.push(vec![uv; indices.len()]);
            snapshot.face_colors.push(
                snapshot.held_maps[usize::from(set) - 1]
                    .texture
                    .as_ref()
                    .map(|t| t.sample(uv)),
            );
            snapshot.face_maps.push(set);
            snapshot.faces.push(indices);
        };
        let circle = (0..SIDES)
            .map(|side| (std::f64::consts::TAU * f64::from(side) / f64::from(SIDES)).sin_cos())
            .collect::<Vec<_>>();
        let mut previous = None;
        for (width, offset, finish) in self.profile(length, radius) {
            let start = u32::try_from(snapshot.positions.len()).unwrap_or_default();
            for &(sin, cos) in &circle {
                snapshot.positions.push(place([
                    x + radius * width * cos,
                    y + radius * width * sin,
                    z - 0.5 * length + offset,
                ]));
                snapshot.weights.push(Some((u32::from(joint), 1.0)));
                snapshot
                    .skin_influences
                    .push(([joint, 0, 0, 0], [1.0, 0.0, 0.0, 0.0]));
            }
            if let Some(base) = previous {
                for i in 0..u32::from(SIDES) {
                    let j = (i + 1) % u32::from(SIDES);
                    face(vec![base + i, base + j, start + j, start + i], finish);
                }
            } else if !matches!(self, Self::Projectile) {
                face((start..start + u32::from(SIDES)).rev().collect(), finish);
            }
            previous = Some(start);
        }
        if let Some(start) = previous {
            face(
                (start..start + u32::from(SIDES)).collect(),
                match self {
                    Self::Spent | Self::Live => SOOT,
                    Self::Projectile => COPPER,
                },
            );
        }
        first..u32::try_from(snapshot.faces.len()).unwrap_or(u32::MAX)
    }
}
