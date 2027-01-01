use crate::pack::GpuVertex;
use crate::world::{in_view, transform_pose, Bounds, DrawKind, World};
use genos_math::Vec3;
use genos_scene::Camera;

pub(crate) struct MeshMirror {
    pub view: [f32; 16],
    pub plane: crate::world::Reflector,
    pub first: u32,
    pub count: u32,
    face: Vec<GpuVertex>,
    distance: f32,
}

impl MeshMirror {
    pub fn upload(&mut self, dynamic: &mut Vec<GpuVertex>, extent: [u32; 2]) -> Result<(), String> {
        self.first = u32::try_from(dynamic.len()).map_err(|_| "mirror vertex offset overflow")?;
        self.count = u32::try_from(self.face.len()).map_err(|_| "mirror vertex count overflow")?;
        self.plane.scissor = self.scissor(extent);
        dynamic.append(&mut self.face);
        Ok(())
    }

    fn scissor(&self, [width, height]: [u32; 2]) -> [u32; 4] {
        let mut lo = [width, height];
        let mut hi = [0, 0];
        for vertex in &self.face {
            let [x, y, z] = vertex.pos;
            let clip = |i: usize| {
                self.view[i] * x + self.view[i + 4] * y + self.view[i + 8] * z + self.view[i + 12]
            };
            let w = clip(3);
            if w <= 0.0 {
                return [0, 0, width, height];
            }
            for (i, size) in [width, height].into_iter().enumerate() {
                let unit = crate::pack::unorm16(0.5 + 0.5 * clip(i) / w);
                let pixel = size.saturating_mul(u32::from(unit)) / u32::from(u16::MAX);
                lo[i] = lo[i].min(pixel.saturating_sub(1));
                hi[i] = hi[i].max((pixel + 2).min(size));
            }
        }
        [lo[0], lo[1], hi[0] - lo[0], hi[1] - lo[1]]
    }

    pub fn sees(&self, mut bounds: Bounds, eye: [f32; 3]) -> bool {
        bounds.center = std::array::from_fn(|i| bounds.center[i] - eye[i]);
        in_view(&self.view, bounds)
    }
}

pub(crate) fn visible(
    world: &World,
    camera: &Camera,
    matrix: &[f32; 16],
    aspect: f32,
    extent: [u32; 2],
) -> Vec<MeshMirror> {
    let settings = world.scene.reflections;
    let reserved = world
        .reflectors
        .iter()
        .filter(|p| p.kind != crate::world::ReflectorKind::Water)
        .count();
    let limit = usize::try_from(settings.mirror_views)
        .unwrap_or(0)
        .saturating_sub(reserved);
    if !settings.enabled
        || !crate::gate::guard(crate::gate::MESH_MIRROR)
        || camera.parallel_half > 0.0
        || limit == 0
        || !world.surfaces.iter().any(|s| s.mirror)
    {
        return Vec::new();
    }
    let mut mirrors = Vec::new();
    // Terrain batching excludes all mirror materials at import.
    for index in world.loose_objects(true) {
        let object = &world.objects[index];
        let DrawKind::Mesh {
            vertices,
            pose,
            surface: Some(slot),
            ..
        } = &object.kind
        else {
            continue;
        };
        if !world.surfaces.get(*slot).is_some_and(|s| s.mirror)
            || !world.object_in_view(object, matrix)
        {
            continue;
        }
        let mut relative = *pose;
        relative[12] -= camera.position.x;
        relative[13] -= camera.position.y;
        relative[14] -= camera.position.z;
        let points: Vec<_> = vertices
            .iter()
            .map(|v| {
                let [x, y, z] = transform_pose(&relative, *v);
                Vec3::new(x, y, z)
            })
            .collect();
        if let Some(mirror) = face(
            &points,
            matrix,
            camera.view_tan,
            aspect,
            world.reflection_sky,
        ) {
            // Ignore scissor padding. A small patch retains its base material
            // instead of replaying the scene and disabling main-view batching.
            let [_, _, width, height] = mirror.scissor(extent);
            let pixels = width.saturating_sub(2).saturating_mul(height.saturating_sub(2));
            // Above 1080p, preserve the same angular cutoff as resolution rises.
            let min_side = (extent[1] / 64).max(16);
            if pixels >= min_side.saturating_mul(min_side) {
                mirrors.push(mirror);
            }
        }
    }
    mirrors.sort_by(|a, b| a.distance.total_cmp(&b.distance));
    mirrors.truncate(limit);
    mirrors
}

fn face(
    points: &[Vec3],
    matrix: &[f32; 16],
    tan: f32,
    aspect: f32,
    sky: [f32; 3],
) -> Option<MeshMirror> {
    // A thin closed plate also has a back and narrow edges. Use the broad
    // face nearest the eye, independent of triangle winding.
    let mut normal = points
        .as_chunks::<3>()
        .0
        .iter()
        .map(|t| (t[1] - t[0]).cross(t[2] - t[0]))
        .max_by(|a, b| a.length_squared().total_cmp(&b.length_squared()))?
        .normalize();
    if normal.dot(points[0]) > 0.0 {
        normal = -normal;
    }
    let offset = points
        .iter()
        .map(|p| p.dot(normal))
        .fold(f32::NEG_INFINITY, f32::max);
    if offset >= -0.001 {
        return None;
    }
    let mut face = Vec::new();
    for tri in points.as_chunks::<3>().0 {
        if tri.iter().all(|v| (v.dot(normal) - offset).abs() < 0.0001) {
            face.extend(tri.iter().map(|v| GpuVertex {
                pos: [v.x, v.y, v.z],
                normal: [normal.x, normal.y, normal.z],
                albedo: sky,
                shade: 1.0,
                uv: [-1.0; 2],
                joints: [0; 4],
                weights: [0; 4],
            }));
        }
    }
    if face.is_empty() {
        return None;
    }
    let mut view = *matrix;
    for i in [0, 1, 3] {
        let axis = Vec3::new(matrix[i], matrix[i + 4], matrix[i + 8]);
        let dot = axis.dot(normal);
        let reflected = axis - normal * (2.0 * dot);
        view[i] = reflected.x;
        view[4 + i] = reflected.y;
        view[8 + i] = reflected.z;
        view[12 + i] = 2.0 * offset * dot;
    }
    // Clip just beyond the glass. Bound z/w by the longest corner ray so
    // even a grazing view keeps all reflected depths below the clear value.
    let scale = 0.99 / (1.0 + tan * tan * (1.0 + aspect * aspect)).sqrt();
    view[2] = normal.x * scale;
    view[6] = normal.y * scale;
    view[10] = normal.z * scale;
    view[14] = (-offset - 0.001) * scale;
    Some(MeshMirror {
        view,
        plane: crate::world::Reflector {
            origin: face[0].pos,
            normal: face[0].normal,
            albedo: sky,
            ..crate::world::Reflector::default()
        },
        first: 0,
        count: 0,
        face,
        distance: points[0].length_squared(),
    })
}

#[test]
fn mirror_views_follow_projected_size() {
    let mut world = crate::grade_world(genos_math::optics::ReflectionPreset::Medium);
    world.objects.clear();
    world.reflectors.clear();
    world.surfaces = vec![crate::Surface { mirror: true, ..Default::default() }];
    let mut camera = crate::grade_camera();
    let matrix = genos_scene::view_proj(&camera, 1.);
    let vertices = vec![[-0.005, 1.495, 0.], [0.005, 1.495, 0.], [0., 1.505, 0.]];
    world.objects.push(crate::Object {
        hidden: false,
        affects_light: false,
        bounds: Bounds { center: [0., 1.5, 0.], half: [0.005; 3] },
        kind: DrawKind::Mesh {
            vertices: vertices.into(),
            normals: Default::default(),
            texcoords: Default::default(),
            color: [1.; 3],
            colors: Default::default(),
            pose: crate::identity_pose(),
            emission: [0.; 3],
            surface: Some(0),
        },
    });
    assert!(visible(&world, &camera, &matrix, 1., [128; 2]).is_empty());
    // A few pixels on a distant vehicle must not trigger another world draw.
    assert!(visible(&world, &camera, &matrix, 1., [4096; 2]).is_empty());
    camera.position.z = 0.25;
    let close = genos_scene::view_proj(&camera, 1.);
    assert_eq!(visible(&world, &camera, &close, 1., [810; 2]).len(), 1);
    assert_eq!(visible(&world, &camera, &close, 1., [4096; 2]).len(), 1);
}
