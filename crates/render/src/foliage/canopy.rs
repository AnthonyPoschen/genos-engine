//! Distant paint uses the same resident plant batches as interactive trees.
use super::{xyz, GrassDraw, PlantMesh, Vec3, World};
use genos_foliage::grass::{CanopyPatch, Clump};
use genos_math::floor_i32;
use std::{
    collections::BTreeMap,
    f32::consts::TAU,
    hash::{DefaultHasher, Hash, Hasher},
    sync::Arc,
};

#[derive(Clone, Debug, Default)]
pub struct CanopyDraw {
    draw: GrassDraw,
    models: BTreeMap<(bool, i32), Arc<str>>,
}

impl CanopyDraw {
    pub fn reset_slots(&mut self) {
        self.draw.reset_slots();
    }

    pub fn set_hidden(&self, world: &mut World, hidden: bool) {
        self.draw.set_hidden(world, hidden);
    }

    /// Return no ground at excluded roots, including paved or occupied land.
    pub fn replant(
        &mut self,
        world: &mut World,
        patches: &[CanopyPatch],
        eye: Vec3,
        height: impl Fn(f32, f32) -> Option<f32>,
    ) {
        let mut crowns = Vec::new();
        for patch in patches {
            let [x, z] = patch.center;
            if ![x, z, patch.span, patch.height, patch.cover]
                .into_iter()
                .all(f32::is_finite)
                || patch.height <= 0.
                || patch.span <= 0.
                || patch.cover <= 0.
            {
                continue;
            }
            // Stratify one sample per quadrant. Keep surviving roots stable
            // while painting denser cover or traversing the same level.
            for [dx, dz] in [[-1., -1.], [1., -1.], [-1., 1.], [1., 1.]] {
                let mut hash = DefaultHasher::new();
                (patch.center.map(f32::to_bits), patch.tree, dx > 0., dz > 0.).hash(&mut hash);
                let [keep, a, b, yaw, size, fade, ..] = hash
                    .finish()
                    .to_le_bytes()
                    .map(|v| (f32::from(v) + 0.5) / 256.);
                if keep >= patch.cover {
                    continue;
                }
                let x = x + dx * (0.075 + 0.31 * a) * patch.span;
                let z = z + dz * (0.075 + 0.31 * b) * patch.span;
                let Some(y) = height(x, z).filter(|h| h.is_finite()) else {
                    continue;
                };
                let scale = patch.height * (0.78 + 0.44 * size);
                // A subpixel canopy is already represented in the terrain.
                // Retire individual quadrants in a repeatable order.
                let distance = (Vec3::new(x, y, z) - eye).length();
                if scale * world.vegetation_focal_px < distance * (0.22 + 0.86 * fade) {
                    continue;
                }
                // A placement scales uniformly. Share shapes by aspect ratio,
                // allowing neighbouring crowns to overlap at tile edges.
                let radius = 0.27 * patch.span;
                let band =
                    floor_i32(4. * (f64::from(radius) / f64::from(scale)).log2()).clamp(-80, 80);
                let mesh = self.models.entry((patch.tree, band)).or_insert_with(|| {
                    let id = format!("canopy:{}:{band}", patch.tree);
                    let width = 2.0_f32.powf(genos_math::f32_from_f64(f64::from(band)) * 0.25);
                    if let Err(error) = self.draw.register_mesh(&id, crown(width, patch.tree)) {
                        unreachable!("generated crown {id} failed validation: {error}");
                    }
                    Arc::from(id)
                });
                crowns.push(Clump {
                    root: Vec3::new(x, y - 0.06 * scale, z),
                    height: scale,
                    yaw: TAU * yaw,
                    mesh: Some(mesh.clone()),
                    variant: 0,
                });
            }
        }
        self.draw.replant_trees(world, crowns.iter());
    }
}

fn crown(radius: f32, tree: bool) -> PlantMesh {
    let mut mesh = PlantMesh {
        vertices: Vec::new(),
        normals: Vec::new(),
        colors: Vec::new(),
    };
    let mut face = |a: Vec3, b: Vec3, c: Vec3, color: [f32; 3]| {
        let normal = xyz((b - a).cross(c - a).normalize());
        for p in [a, b, c] {
            mesh.vertices.push(xyz(p));
            mesh.normals.push(normal);
            mesh.colors
                .push(color.map(|channel| channel * (0.35 + 0.8 * p.y)));
        }
    };
    let ring = |i: u16, n: u16| {
        let (s, c) = (TAU * f32::from(i % n) / f32::from(n)).sin_cos();
        Vec3::new(s, 0., c) * radius
    };
    let edge = |i: u16| {
        let offset = (f32::from(i % 8) * 2.4).sin();
        let level = if tree { 0.69 } else { 0.37 };
        ring(i, 8) * (0.93 + offset * 0.07) + Vec3::Y * (level + offset * 0.09)
    };
    let leaf = if tree {
        [0.057, 0.155, 0.027]
    } else {
        [0.095, 0.205, 0.035]
    };
    let base = Vec3::Y * if tree { 0.31 } else { 0. };
    for i in 0..8 {
        let (a, b) = (edge(i), edge(i + 1));
        face(Vec3::Y, a, b, leaf);
        face(base, b, a, leaf);
    }
    if tree {
        for i in 0..4 {
            face(
                Vec3::Y * 0.52,
                ring(i, 4) * 0.12,
                ring(i + 1, 4) * 0.12,
                [0.09, 0.057, 0.025],
            );
        }
    }
    mesh
}

#[test]
fn canopy_reuses_batches_on_slopes_and_excludes_blocked_roots() {
    use crate::{budget::FrameMemory, identity_pose, pack::pack_frame};
    use genos_scene::{Floor, Scene};
    let mut world = World::from_scene(Scene::empty(Floor {
        position: Vec3::ZERO,
        half_x: 80.,
        half_z: 80.,
        color: [0.; 3],
    }));
    let mut view = identity_pose();
    view[0] = 0.01;
    view[5] = 0.01;
    view[10] = 0.005;
    view[14] = 0.5;
    let mut memory = FrameMemory::default();
    let mut instances = |world: &World| {
        pack_frame(world, &view, [0.; 3], &mut memory)
            .bones
            .iter()
            .map(|b| b.real)
            .collect::<Vec<_>>()
    };
    let patches = [
        CanopyPatch {
            center: [-16., 0.],
            span: 32.,
            height: 8.,
            cover: 1.,
            tree: true,
        },
        CanopyPatch {
            center: [16., 0.],
            span: 32.,
            height: 1.,
            cover: 1.,
            tree: false,
        },
    ];
    let mut draw = CanopyDraw::default();
    let ground = |x: f32, z: f32| (z > 0.).then_some(x * 0.1);
    draw.replant(&mut world, &patches, Vec3::ZERO, ground);
    let first = instances(&world);
    assert!(first.iter().any(|p| p[0] < 0. && p[3] > 7.));
    assert!(first.iter().any(|p| p[0] > 0. && p[3] < 2.));
    for &[x, y, z, h] in &first {
        assert!(x.abs() < 32. && z > 0. && z < 16.);
        assert!(y <= x * 0.1 && y + h > x * 0.1);
    }
    let slots = world.objects.len();
    draw.replant(&mut world, &patches, Vec3::Y * 40_000., ground);
    assert!(instances(&world).is_empty());
    draw.replant(&mut world, &patches, Vec3::ZERO, ground);
    draw.set_hidden(&mut world, true);
    assert!(instances(&world).is_empty());
    draw.replant(&mut world, &[], Vec3::ZERO, ground);
    draw.set_hidden(&mut world, false);
    assert!(instances(&world).is_empty());
    draw.replant(&mut world, &patches, Vec3::ZERO, ground);
    assert_eq!(instances(&world), first);
    assert_eq!(world.objects.len(), slots);
}
