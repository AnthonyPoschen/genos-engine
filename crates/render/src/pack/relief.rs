use super::{build_shape, FrameMemory, GpuVertex, PackedDraw, ShapeSource, MAT_OCCLUSION};
use crate::world::{transform_pose, DrawKind, Object, World, MAT_DETAIL_HEIGHT, MAT_TERRAIN};
use genos_math::Vec3;
use std::hash::{DefaultHasher, Hash, Hasher};

const REFINED: u32 = 1 << 30;
const CELL: f32 = 0.25;
// Cover the 1.25 m shader fade plus half the cell diagonal.
const RADIUS: f32 = 1.5;
const EXTRA_VERTICES: usize = 600_000;

pub(crate) fn bounds(world: &World, object: &Object) -> crate::Bounds {
    let mut bounds = object.live_bounds(&world.scene);
    let surface = match object.kind {
        DrawKind::Mesh {
            surface: Some(id), ..
        }
        | DrawKind::Terrain { surface: id, .. } => world.surfaces.get(id),
        _ => None,
    };
    if let Some(s) = surface.filter(|s| s.material_flags & MAT_DETAIL_HEIGHT != 0) {
        let extent = f32::from(s.height_span_mm()) / 1500.0;
        bounds.half = bounds.half.map(|half| half + extent);
    }
    bounds
}

pub(super) fn outside_refinement(bounds: crate::Bounds, eye: [f32; 3]) -> bool {
    (0..3).any(|i| (bounds.center[i] - eye[i]).abs() > bounds.half[i] + RADIUS + CELL * 0.5)
}

pub(super) fn refine(
    world: &World,
    object: &Object,
    eye: [f32; 3],
    memory: &mut FrameMemory,
    draw: &mut PackedDraw,
) {
    let PackedDraw::Shape {
        key,
        source,
        model,
        material_flags,
        cutoff,
        ..
    } = draw
    else {
        return;
    };
    if *material_flags & MAT_DETAIL_HEIGHT == 0
        || *cutoff != 0.0
        || !matches!(
            object.kind,
            DrawKind::Mesh { .. } | DrawKind::Terrain { .. }
        )
    {
        return;
    }
    let center = eye.map(|v| (v / CELL).round() * CELL);
    let bounds = object.bounds;
    if (0..3).any(|i| (bounds.center[i] - center[i]).abs() > bounds.half[i] + RADIUS) {
        return;
    }
    let ShapeSource::MeshRef {
        object_index,
        shade,
    } = *source
    else {
        return;
    };
    let mut hash = DefaultHasher::new();
    "relief".hash(&mut hash);
    key.hash(&mut hash);
    model.map(f32::to_bits).hash(&mut hash);
    let geometry = hash.finish();
    if let Some(&(cached, origin, clearance)) = memory.relief_clearance.get(&object_index) {
        if cached == geometry && (0..3).all(|i| (center[i] - origin[i]).abs() < clearance) {
            return;
        }
    }
    center.map(f32::to_bits).hash(&mut hash);
    let refined_key = hash.finish();
    let spec = Refinement {
        spacing: 1.0,
        center,
        model: *model,
        terrain: *material_flags & MAT_TERRAIN != 0,
        occlusion: *material_flags & MAT_OCCLUSION != 0,
    };
    if memory.contains_shape(refined_key) {
        *source = ShapeSource::Refined {
            object_index,
            shade,
            spec: Box::new(spec),
        };
    } else {
        let base = build_shape(world, source);
        // An entire hillside can overlap the eye while every triangle is
        // metres below it. Keep the original GPU block throughout that gap.
        let clearance = spec.clearance(&base);
        if clearance > 0.0 {
            memory
                .relief_clearance
                .insert(object_index, (geometry, center, clearance));
            return;
        }
        let Some(vertices) = spec.build(&base) else {
            return;
        };
        *source = ShapeSource::Baked(vertices);
    }
    *key = refined_key;
    *material_flags |= REFINED;
}

#[derive(Clone, Copy)]
pub struct Refinement {
    spacing: f32,
    center: [f32; 3],
    model: [f32; 16],
    terrain: bool,
    occlusion: bool,
}

fn midpoint<const N: usize>(a: [f32; N], b: [f32; N]) -> [f32; N] {
    std::array::from_fn(|i| a[i].midpoint(b[i]))
}

fn unpack([a, b, c, d]: [u16; 4]) -> [f32; 2] {
    [(a, b), (c, d)].map(|(lo, hi)| f32::from_bits(u32::from(lo) | u32::from(hi) << 16))
}

impl Refinement {
    fn half(&self, a: GpuVertex, b: GpuVertex) -> GpuVertex {
        let mut m = GpuVertex {
            pos: midpoint(a.pos, b.pos),
            normal: midpoint(a.normal, b.normal),
            albedo: midpoint(a.albedo, b.albedo),
            uv: midpoint(a.uv, b.uv),
            ..a
        };
        if self.terrain {
            m.joints = std::array::from_fn(|i| a.joints[i].midpoint(b.joints[i]));
            m.weights = std::array::from_fn(|i| a.weights[i].midpoint(b.weights[i]));
        } else if self.occlusion {
            let [u, v] = midpoint(unpack(a.weights), unpack(b.weights)).map(f32::to_le_bytes);
            m.weights = [
                u16::from_le_bytes([u[0], u[1]]),
                u16::from_le_bytes([u[2], u[3]]),
                u16::from_le_bytes([v[0], v[1]]),
                u16::from_le_bytes([v[2], v[3]]),
            ];
        }
        m
    }

    // Distance in the max norm to the nearest triangle box, less the
    // refinement radius. Every subdivision stays inside its parent box.
    fn clearance(&self, base: &[GpuVertex]) -> f32 {
        let mut nearest = f32::INFINITY;
        for tri in base.as_chunks::<3>().0 {
            let [a, b, c] = tri.map(|v| transform_pose(&self.model, v.pos));
            let mut gap = 0.0_f32;
            for i in 0..3 {
                gap = gap
                    .max(a[i].min(b[i]).min(c[i]) - self.center[i])
                    .max(self.center[i] - a[i].max(b[i]).max(c[i]));
            }
            if gap <= RADIUS {
                return 0.0;
            }
            nearest = nearest.min(gap);
        }
        nearest - RADIUS
    }

    pub(super) fn build(&self, base: &[GpuVertex]) -> Option<Vec<GpuVertex>> {
        [1.0, 1.6, 3.2]
            .into_iter()
            .find_map(|spacing| Self { spacing, ..*self }.try_build(base))
    }

    fn try_build(&self, base: &[GpuVertex]) -> Option<Vec<GpuVertex>> {
        let mut out = Vec::with_capacity(base.len());
        for tri in base.as_chunks::<3>().0 {
            let points = tri.map(|v| {
                let [x, y, z] = transform_pose(&self.model, v.pos);
                Vec3::new(x - self.center[0], y - self.center[1], z - self.center[2])
            });
            self.split(*tri, points, &mut out, base.len() + EXTRA_VERTICES, 0)?;
        }
        Some(out)
    }

    fn split(
        &self,
        tri: [GpuVertex; 3],
        p: [Vec3; 3],
        out: &mut Vec<GpuVertex>,
        budget: usize,
        depth: usize,
    ) -> Option<()> {
        if out.len() >= budget || depth > 48 {
            return None;
        }
        // Both triangles sharing an edge must make the same split decision.
        let mut longest = 0.0;
        let mut edge = None;
        for i in 0..3 {
            let j = (i + 1) % 3;
            let len = (p[i] - p[j]).length();
            if len <= longest {
                continue;
            }
            let distance = ((p[i] + p[j]) * 0.5).length() - len * 0.5;
            // Keep the finest gravel around the eye and relax spacing beyond 20 cm.
            let target = (0.040 * distance).max(0.003) + 0.08 * (distance - 0.2).max(0.0);
            if distance < RADIUS && len > self.spacing * target {
                longest = len;
                edge = Some(i);
            }
        }
        let Some(i) = edge else {
            out.extend(tri);
            return Some(());
        };
        let j = (i + 1) % 3;
        let k = (i + 2) % 3;
        let m = self.half(tri[i], tri[j]);
        let mid = (p[i] + p[j]) * 0.5;
        self.split(
            [tri[i], m, tri[k]],
            [p[i], mid, p[k]],
            out,
            budget,
            depth + 1,
        )?;
        self.split(
            [m, tri[j], tri[k]],
            [mid, p[j], p[k]],
            out,
            budget,
            depth + 1,
        )
    }
}

#[test]
fn approaching_either_surface_in_a_sparse_patch_restores_gravel() {
    use crate::{Bounds, TerrainPatch, TerrainVertex};
    let mut world = crate::grade_world(genos_math::optics::ReflectionPreset::Medium);
    world.surfaces = vec![crate::Surface {
        material_flags: MAT_DETAIL_HEIGHT,
        ..Default::default()
    }];
    let vertices = [0., 10.]
        .into_iter()
        .flat_map(|y| {
            [[-0.2, y, 0.], [0., y, 0.2], [0.2, y, 0.]]
                .map(|p| TerrainVertex::regional(p, [0., 1., 0.], [1.; 3], [0.; 2]))
        })
        .collect();
    let patch = TerrainPatch::new(vertices);
    let key = patch.key;
    world.objects = vec![Object {
        hidden: false,
        affects_light: false,
        bounds: Bounds {
            center: [0., 5., 0.],
            half: [0.2, 5., 0.2],
        },
        kind: DrawKind::Terrain {
            patch,
            surface: 0,
            blend: 0.,
        },
    }];
    let mut memory = FrameMemory::default();
    let mut detail = |y| {
        memory.begin_frame();
        let frame = super::pack_frame(&world, &crate::identity_pose(), [0., y, 0.], &mut memory);
        matches!(frame.draws[0], PackedDraw::Shape { key: drawn, material_flags, .. }
            if drawn != key && material_flags & REFINED != 0)
    };
    assert!(!detail(5.));
    assert!(!detail(4.));
    assert!(detail(0.25));
    assert!(detail(9.75));
}
