//! GPU scene for the full-screen mesh viewer (`genos-editor`).
//!
//! When a hardware GPU is present, the mesh viewer draws the active document
//! through `genos_render::Renderer` at full window resolution with glTF
//! metallic-roughness PBR, smooth crease-weighted normals, full-resolution
//! textures, `AgX` tone mapping, and a four-light camera-relative studio rig.
//! Orbiting updates only the camera and studio lights in place so vertex
//! buffers and texture atlases stay resident on the GPU.

#[cfg(test)]
use std::path::Path;
#[cfg(test)]
use genos_render::{BoneDualQuat,MAT_ALPHA_METAL,MAT_BASE,MAT_FLAT_NORMAL,MAT_NORMAL_ROUGH,MAT_PBR};
#[cfg(test)]
use genos_scene::SnapshotTexture;

use genos_editor_dock::{OrbitCamera, PreviewMaterial, ViewChannel, ViewerState};
use genos_render::{
    Bounds, DrawKind, Object, World,
    MAT_VIEWMODEL,
};
use genos_scene::{
    AmbientMode, Camera, DisplayTransform, ExposureMode, Floor, HdrSettings,
    Light, LightingPreset, LightingSettings, MeshSnapshot, OutputMode, Scene, Sky,
    Vec3,
};

const STUDIO_SKY: [f32; 3] = [0.011, 0.013, 0.016];
/// The sky while aiming down a sight (`viewer_ads`).
const ADS_SKY: [f32; 3] = [0.30, 0.38, 0.50];
const STUDIO_AMBIENT_SKY: [f32; 3] = [0.30, 0.34, 0.42];
const STUDIO_AMBIENT_GROUND: [f32; 3] = [0.13, 0.12, 0.11];
const STUDIO_AMBIENT_INTENSITY: f32 = 2.4;

use genos_scene_program::native_mesh::{self, MeshDraw, set_keys, SetKey, CachedSurface, skin_palette_for};
#[cfg(test)]
use genos_scene_program::native_mesh::{triangulate_snapshot,MIN_ROUGHNESS};

fn draw<'a>(state: &ViewerState<'a>) -> MeshDraw<'a> {
    MeshDraw { snapshot: state.snapshot, rest_positions: state.rest_positions, material: state.material, channel: state.channel }
}
#[derive(Clone, Debug, PartialEq)]
struct MaterialKey {
    doc: String,
    solid: bool,
    gpu_skinned: bool,
    material: PreviewMaterial,
    channel: ViewChannel,
    /// The document's own maps and each held mesh's own: one surface each.
    sets: Vec<SetKey>,
}

/// Persistent GPU world and camera for the full-screen mesh viewer.
pub(crate) struct ViewerWorld {
    material_key: Option<MaterialKey>,
    topology: Option<u64>,
    look: Option<u64>,
    /// The surface of each map set drawn, one mesh object each, in order.
    surfaces: Vec<(u16, CachedSurface)>,
    world: World,
    backdrop: World,
    camera: Camera,
    /// The weapon is placed for an aim (`viewer_ads`); leaving rebuilds it.
    aimed: bool,
}

/// The chart's flat colour: it marks the chart's objects for removal.
const CHART_MARK: [f32; 3] = [0.123, 0.456, 0.789];

fn is_chart(object: &Object) -> bool {
    matches!(&object.kind, DrawKind::Mesh { color, .. } if *color == CHART_MARK)
}

impl ViewerWorld {
    pub(crate) fn prepare(state: &ViewerState<'_>) -> Self {
        let mut viewer = Self::new();
        viewer.sync(state);
        viewer
    }

    pub(crate) fn new() -> Self {
        Self {
            material_key: None,
            topology: None,
            look: None,
            surfaces: Vec::new(),
            world: empty_studio_world(),
            backdrop: empty_backdrop_world(),
            camera: Camera::opening(),
            aimed: false,
        }
    }

    /// Aim through the sight `state.ads` names, after [`Self::sync`]: the
    /// camera at the eye, the weapon placed and squeezed round it, the test
    /// chart, and the optic's lens for the renderer. Returns the lens and a
    /// report line (or the reason it could not aim).
    pub(crate) fn aim(&mut self, state: &ViewerState<'_>, settings: &genos_scene::ScopeSettings) -> (Option<genos_render::scope::ScopeView>, Option<String>) {
        self.world.objects.retain(|o| !is_chart(o));
        let Some(ads) = state.ads.filter(|_| state.solid) else {
            if self.aimed {
                self.aimed = false;
                self.material_key = None;
            }
            return (None, None);
        };
        let eye = crate::viewer_ads::ADS_EYE;
        self.camera.set_pose(Vec3::new(eye[0], eye[1], eye[2]), 0.0, 0.0);
        let aim = match crate::viewer_ads::resolve(state.doc, ads, settings, &self.camera) {
            Ok(aim) => aim,
            Err(e) => return (None, Some(format!("ads: {e}"))),
        };
        self.aimed = true;
        // A daylight sky behind the chart, so the lens's image, its field stop
        // and the scope shadow read against it. Leaving rebuilds the studio.
        self.world.scene.sky = Some(Sky { color: ADS_SKY });
        self.camera.view_tan = aim.camera_tan;
        let squeeze = aim.scope.as_ref().map_or((1.0, 1.0), |s| s.squeeze(aim.camera_tan));
        let pose = genos_render::scope::viewmodel_pose(aim.place, &self.camera, squeeze);
        for object in self.world.objects.iter_mut().skip(1) {
            match &mut object.kind {
                DrawKind::Mesh { pose: p, .. } | DrawKind::SkinnedMesh { pose: p, .. } => *p = pose,
                DrawKind::Fixed(_) | DrawKind::Terrain { .. } | DrawKind::Particles { .. } | DrawKind::Shader { .. } => {}
            }
            object.bounds = Bounds { center: [eye[0], eye[1], eye[2]], half: [4.0; 3] };
        }
        for surface in &mut self.world.surfaces {
            surface.material_flags |= MAT_VIEWMODEL;
        }
        if let Some((centre, right, up, half)) = aim.chart {
            let (vertices, colors) = crate::viewer_ads::chart_mesh(centre, right, up, half);
            self.world.objects.push(Object {
                hidden: false,
                affects_light: false,
                bounds: Bounds { center: [centre.x, centre.y, centre.z], half: [half * 2.0; 3] },
                kind: DrawKind::Mesh {
                    vertices: vertices.into(),
                    normals: Default::default(),
                    texcoords: Default::default(),
                    color: CHART_MARK,
                    colors: colors.into(),
                    pose: genos_render::identity_pose(),
                    emission: [0.0; 3],
                    surface: None,
                },
            });
        }
        self.fit_mesh_budget();
        (aim.scope, Some(aim.report))
    }

    /// Empty world with no geometry or lighting passes, used when the CPU
    /// viewer overlay covers the full window so the main scene is not rendered.
    pub(crate) fn backdrop(&self) -> &World {
        &self.backdrop
    }

    /// Synchronize the GPU world and camera with `state`. Rebuilds PBR atlases
    /// only when the document, solid toggle, channel, material, or textures
    /// change; skinned animation ticks update only `world.skins[0]` (bone dual
    /// quaternions) while bind-pose vertices stay resident in the GPU pool.
    pub(crate) fn sync(&mut self, state: &ViewerState<'_>) {
        let gpu_skinned = native_mesh::use_gpu_skinning(&draw(state));
        let mat_key = MaterialKey {
            doc: state.doc.to_owned(),
            solid: state.solid,
            gpu_skinned,
            material: state.material,
            channel: state.channel,
            sets: set_keys(state.snapshot),
        };
        if self.material_key.as_ref() != Some(&mat_key) {
            let (world, surfaces) = Self::build_world(state, &mat_key.sets);
            self.world = world;
            self.surfaces = surfaces;
            self.material_key = Some(mat_key);
            self.topology = Some(state.topology);
            self.look = Some(state.look);
        } else if self.topology != Some(state.topology) || (!gpu_skinned && self.look != Some(state.look)) {
            self.update_mesh_geometry(state, gpu_skinned);
            self.topology = Some(state.topology);
            self.look = Some(state.look);
        } else if self.look != Some(state.look) {
            self.update_skin_palette(state.snapshot);
            self.look = Some(state.look);
        }
        self.fit_mesh_budget();
        let controls = genos_scene_program::finish_maps::controls(state.doc);
        for surface in &mut self.world.surfaces {
            surface.set_finish(controls);
        }
        apply_camera(&mut self.camera, state.camera);
        if state.channel == ViewChannel::Lit {
            apply_studio_lights(&mut self.world.scene, state.camera);
        } else {
            self.world.scene.clear_lights();
        }
    }

    fn fit_mesh_budget(&mut self) {
        // The renderer admits whole map sets. Its GpuVertex size is fixed in render/src/pack.rs.
        const GPU_VERTEX_BYTES: u64 = 64;
        let vertices: usize = self.world.objects.iter().map(|object| match &object.kind {
            DrawKind::Mesh { vertices, .. } => vertices.len(),
            DrawKind::SkinnedMesh { vertices, .. } => vertices.len(),
            DrawKind::Fixed(_) | DrawKind::Terrain { .. } | DrawKind::Particles { .. } | DrawKind::Shader { .. } => 0,
        }).sum();
        let bytes = u64::try_from(vertices).unwrap_or(u64::MAX).saturating_mul(GPU_VERTEX_BYTES);
        self.world.frame_budget_bytes = self.world.frame_budget_bytes.max(bytes);
    }

    pub(crate) fn world(&self) -> &World {
        &self.world
    }

    pub(crate) fn camera(&self) -> &Camera {
        &self.camera
    }

    /// A world with one mesh object per map set in `sets`, each with its own
    /// surface: the document's own maps and each held mesh's own.
    fn build_world(
        state: &ViewerState<'_>,
        sets: &[SetKey],
    ) -> (World, Vec<(u16, CachedSurface)>) {
        let mut world = if state.channel == ViewChannel::Lit {
            empty_studio_world()
        } else {
            empty_inspection_world()
        };

        let surfaces = if state.solid && !state.snapshot.faces.is_empty() {
            native_mesh::append(&mut world, &draw(state), sets)
        } else {
            Vec::new()
        };
        (world, surfaces)
    }

    fn update_mesh_geometry(&mut self, state: &ViewerState<'_>, gpu_skinned: bool) {
        // Keep the hidden floor at index 0 and replace only the mesh objects.
        self.world.objects.truncate(1);
        if !state.solid || state.snapshot.faces.is_empty() {
            return;
        }

        if gpu_skinned {
            self.update_skin_palette(state.snapshot);
        }
        native_mesh::update_geometry(&mut self.world, &draw(state), &self.surfaces, gpu_skinned.then_some(0));
    }


    fn update_skin_palette(&mut self, snapshot: &MeshSnapshot) {
        let palette = skin_palette_for(snapshot);
        if self.world.skins.is_empty() {
            self.world.skins.push(palette);
        } else {
            self.world.skins[0] = palette;
        }
    }

}
fn empty_inspection_world() -> World {
    let mut scene = Scene::from_lists(
        Floor {
            position: Vec3::new(0.0, -1000.0, 0.0),
            half_x: 0.01,
            half_z: 0.01,
            color: [0.0; 3],
        },
        Vec::new(),
        Vec::new(),
        Vec::new(),
    );
    scene.ceiling = None;
    scene.sky = Some(Sky { color: STUDIO_SKY });
    let mut lighting = LightingSettings::preset(LightingPreset::High);
    lighting.cone.enabled = false;
    lighting.direct.enabled = false;
    lighting.direct.specular = false;
    lighting.direct.max_lights = 0;
    lighting.direct.resolution_scale = 1;
    lighting.shadows.enabled = false;
    lighting.sky = false;
    lighting.emissive = false;
    lighting.ambient.mode = AmbientMode::Constant;
    lighting.ambient.color = [1.0, 1.0, 1.0];
    lighting.ambient.ground = [1.0, 1.0, 1.0];
    lighting.ambient.intensity = std::f32::consts::PI;
    scene.lighting = lighting;
    let mut hdr = HdrSettings::for_preset(LightingPreset::High);
    hdr.display = DisplayTransform::Legacy;
    hdr.exposure_mode = ExposureMode::Fixed;
    hdr.ev100 = 0.0;
    hdr.bloom = false;
    hdr.output = OutputMode::Sdr;
    hdr.legacy_bytes = false;
    scene.hdr = hdr;
    let mut world = World::from_scene(scene);
    if let Some(floor) = world.objects.first_mut() {
        floor.hidden = true;
        floor.affects_light = false;
    }
    world
}

fn empty_studio_world() -> World {
    let mut scene = Scene::from_lists(
        Floor {
            position: Vec3::new(0.0, -1000.0, 0.0),
            half_x: 0.01,
            half_z: 0.01,
            color: [0.0; 3],
        },
        Vec::new(),
        Vec::new(),
        Vec::new(),
    );
    scene.ceiling = None;
    scene.sky = Some(Sky { color: STUDIO_SKY });
    let mut lighting = LightingSettings::preset(LightingPreset::High);
    lighting.cone.enabled = false;
    lighting.direct.enabled = true;
    lighting.direct.specular = true;
    lighting.direct.max_lights = 0;
    lighting.direct.resolution_scale = 1;
    lighting.shadows.enabled = false;
    lighting.sky = true;
    lighting.emissive = false;
    lighting.ambient.mode = AmbientMode::Hemisphere;
    lighting.ambient.color = STUDIO_AMBIENT_SKY;
    lighting.ambient.ground = STUDIO_AMBIENT_GROUND;
    lighting.ambient.intensity = STUDIO_AMBIENT_INTENSITY;
    // Metals reflect the sky and ground halves of the hemisphere fill.
    lighting.ambient.specular = true;
    scene.lighting = lighting;
    let mut hdr = HdrSettings::for_preset(LightingPreset::High);
    hdr.display = DisplayTransform::Agx;
    hdr.exposure_mode = ExposureMode::Fixed;
    hdr.ev100 = 0.0;
    hdr.bloom = false;
    hdr.output = OutputMode::Sdr;
    hdr.legacy_bytes = false;
    scene.hdr = hdr;
    let mut world = World::from_scene(scene);
    if let Some(floor) = world.objects.first_mut() {
        floor.hidden = true;
        floor.affects_light = false;
    }
    world
}

fn empty_backdrop_world() -> World {
    let mut scene = Scene::from_lists(
        Floor {
            position: Vec3::new(0.0, -2000.0, 0.0),
            half_x: 0.01,
            half_z: 0.01,
            color: [0.0; 3],
        },
        Vec::new(),
        Vec::new(),
        Vec::new(),
    );
    scene.ceiling = None;
    scene.sky = Some(Sky { color: STUDIO_SKY });
    let mut lighting = LightingSettings::preset(LightingPreset::Fallback);
    lighting.direct.enabled = false;
    lighting.shadows.enabled = false;
    lighting.ambient.mode = AmbientMode::Off;
    lighting.sky = false;
    lighting.emissive = false;
    scene.lighting = lighting;
    scene.hdr = HdrSettings::legacy_bytes();
    let mut world = World::from_scene(scene);
    if let Some(floor) = world.objects.first_mut() {
        floor.hidden = true;
        floor.affects_light = false;
    }
    world
}

fn apply_camera(camera: &mut Camera, orbit: OrbitCamera) {
    camera.view_tan = genos_gizmo::DEFAULT_VIEW_TAN;
    camera.parallel_half = 0.0;
    camera.captured = false;
    camera.set_pose(orbit.eye(), orbit.yaw, orbit.pitch);
}

fn apply_studio_lights(scene: &mut Scene, orbit: OrbitCamera) {
    let picture = orbit.picture(1.0, 1.0);
    let travel = |right: f32, up: f32, back: f32| {
        let toward = (picture.right * right + picture.up * up - picture.forward * back).normalize();
        Vec3::new(-toward.x, -toward.y, -toward.z)
    };
    let rig = [
        (travel(-0.5, 0.7, 0.6), [3.2, 3.1, 2.9]),
        (travel(0.8, 0.1, 0.6), [0.70, 0.78, 1.00]),
        (travel(0.2, 0.5, -0.8), [1.35, 1.40, 1.55]),
        (travel(0.0, -0.85, 0.45), [0.35, 0.33, 0.31]),
    ];
    scene.clear_lights();
    for (direction, color) in rig {
        scene.push_light(Light {
            position: Vec3::ZERO,
            color,
            direction,
        });
    }
}

#[cfg(test)]
mod tests {

    use super::*;

    fn unit_cube() -> MeshSnapshot {
        let positions = vec![
            [-0.5, -0.5, -0.5],
            [0.5, -0.5, -0.5],
            [0.5, 0.5, -0.5],
            [-0.5, 0.5, -0.5],
            [-0.5, -0.5, 0.5],
            [0.5, -0.5, 0.5],
            [0.5, 0.5, 0.5],
            [-0.5, 0.5, 0.5],
        ];
        let faces = vec![
            vec![4, 5, 6, 7],
            vec![1, 0, 3, 2],
            vec![5, 1, 2, 6],
            vec![0, 4, 7, 3],
            vec![7, 6, 2, 3],
            vec![0, 1, 5, 4],
        ];
        MeshSnapshot {
            name: "cube".into(),
            kind: "native".into(),
            revision: 1,
            positions,
            faces,
            ..MeshSnapshot::default()
        }
    }

    #[test]
    fn large_document_keeps_both_map_sets_in_the_gpu_frame() {
        let mut snap = MeshSnapshot::default();
        for y in 0..=420_u16 {
            for x in 0..=420_u16 {
                snap.positions.push([f32::from(x) / 420.0 - 0.5, f32::from(y) / 420.0 - 0.5, 0.0]);
                if x < 420 && y < 420 {
                    let i = u32::from(y) * 421 + u32::from(x);
                    snap.faces.push(vec![i, i + 1, i + 422, i + 421]);
                    snap.face_maps.push(u16::from(x >= 210));
                }
            }
        }
        snap.held_maps.push(genos_scene::SnapshotMaps::default());
        let viewer = ViewerWorld::prepare(&ViewerState {
            doc: "two-material-grid",
            look: 1,
            topology: 1,
            rest_positions: &snap.positions,
            snapshot: &snap,
            camera: OrbitCamera::new(),
            solid: true,
            material: PreviewMaterial::default(),
            channel: ViewChannel::Lit,
            ads: None,
        });
        let world = viewer.world();
        let camera = viewer.camera();
        let eye = camera.position;
        let mut memory = genos_render::FrameMemory::with_limit(world.frame_budget_bytes);
        memory.begin_frame();
        let frame = genos_render::pack_frame(world, &genos_scene::view_proj(camera, 1.0), [eye.x, eye.y, eye.z], &mut memory);
        assert_eq!(frame.draw_object, [1, 2]);
    }

    #[test]
    fn cube_keeps_hard_edges_while_gentle_bend_blends_smooth_normals() {
        let cube = unit_cube();
        let tri = triangulate_snapshot(&cube, &cube.positions, PreviewMaterial::default(), false);
        assert_eq!(tri.vertices.len(), 36);
        assert_eq!(tri.normals.len(), 36);
        for n in &tri.normals[..6] {
            assert!((n[2] - 1.0).abs() < 1.0e-4, "cube +Z face stays flat: {n:?}");
        }
        let bent = MeshSnapshot {
            positions: vec![
                [-1.0, 0.0, 0.0],
                [0.0, 0.2, 0.0],
                [1.0, 0.0, 0.0],
                [-1.0, 0.0, 1.0],
                [0.0, 0.2, 1.0],
                [1.0, 0.0, 1.0],
            ],
            faces: vec![vec![0, 3, 4, 1], vec![1, 4, 5, 2]],
            ..MeshSnapshot::default()
        };
        let smooth = triangulate_snapshot(&bent, &bent.positions, PreviewMaterial::default(), false);
        let shared = smooth
            .vertices
            .iter()
            .zip(&smooth.normals)
            .filter(|(p, _)| p[0].abs() < 1.0e-5)
            .map(|(_, n)| *n)
            .collect::<Vec<_>>();
        assert_ne!(shared.len(), 0);
        for n in shared {
            assert!(n[0].abs() < 1.0e-4 && n[1] > 0.99, "shared ridge blends to +Y: {n:?}");
        }
    }

    #[test]
    fn negative_uvs_shift_non_negative_and_pbr_surface_is_built() {
        let mut snapshot = unit_cube();
        snapshot.texture = Some(std::sync::Arc::new(SnapshotTexture {
            path: String::new(),
            width: 2,
            height: 2,
            rgba: vec![200; 16],
        }));
        snapshot.face_uvs = vec![vec![[-0.4, 0.0], [0.6, 0.0], [0.6, 1.0], [-0.4, 1.0]]; 6];
        let mut vw = ViewerWorld::new();
        let state = ViewerState {
            doc: "cube",
            look: 1,
            topology: 1,
            rest_positions: &snapshot.positions,
            snapshot: &snapshot,
            camera: OrbitCamera::new(),
            solid: true,
            material: PreviewMaterial { base: [0.8, 0.2, 0.2], metallic: 0.9, roughness: 0.0 },
            channel: ViewChannel::Lit,
            ads: None,
        };
        vw.sync(&state);
        assert_eq!(vw.world().objects.len(), 2);
        let DrawKind::Mesh { texcoords, surface, .. } = &vw.world().objects[1].kind else {
            panic!("expected mesh draw");
        };
        assert_eq!(texcoords.len(), 36);
        assert!(texcoords.iter().all(|uv| uv[0] >= 0.0), "negative U shifted above sentinel");
        let s = vw.world().surfaces[surface.expect("surface")];
        assert!(s.roughness >= MIN_ROUGHNESS, "roughness 0 clamped above unset sentinel");
        assert!((s.metallic - 0.9).abs() < 1.0e-5);
        assert_eq!(s.material_flags, MAT_BASE | MAT_PBR);
        assert!(vw.world().scene.lighting.direct.specular);
        assert!(!vw.world().scene.hdr.legacy_bytes);
        let mut off = state;
        off.solid = false;
        vw.sync(&off);
        assert_eq!(vw.world().objects.len(), 1, "solid off leaves only the hidden floor");
        let backdrop = vw.backdrop();
        assert_eq!(backdrop.objects.len(), 1);
        assert!(backdrop.objects[0].hidden);
        assert!(!backdrop.scene.lighting.direct.enabled && !backdrop.scene.lighting.cone.enabled);
    }

    fn write_solid_png(path: &Path, rgba: [u8; 4]) {
        let mut bgra = Vec::with_capacity(16);
        for _ in 0..4 {
            bgra.extend_from_slice(&[rgba[2], rgba[1], rgba[0], rgba[3]]);
        }
        std::fs::write(path, genos_debug::png::encode_png(2, 2, &bgra)).expect("write png");
    }

    #[test]
    fn same_size_generated_textures_have_distinct_material_keys() {
        let mut snapshot = unit_cube();
        let texture = |v| std::sync::Arc::new(SnapshotTexture {
            path: String::new(), width: 1, height: 1, rgba: vec![v, v, v, 255],
        });
        snapshot.texture = Some(texture(32));
        let first = set_keys(&snapshot);
        assert_eq!(first, set_keys(&snapshot.clone()));
        snapshot.texture = Some(texture(192));
        assert_ne!(first, set_keys(&snapshot));
    }

    #[test]
    fn finish_scrub_keeps_the_mesh_and_both_atlases_resident() {
        let dir = std::env::temp_dir().join(format!("genos-finish-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("fixture directory");
        write_solid_png(&dir.join("cloth_albedo_clean.png"), [130, 120, 100, 255]);
        write_solid_png(&dir.join("cloth_orm_clean.png"), [232, 180, 0, 255]);
        write_solid_png(&dir.join("cloth_finish.png"), [50, 200, 0, 255]);
        std::fs::write(dir.join("cloth_materials.json"), r#"{"materials":[{"index":0,"finish":{"wears":true,"dirties":true,"wear_color":[1,1,1],"dirt_color":[0.1,0.05,0]}}]}"#).expect("material legend");
        let mut snapshot = unit_cube();
        snapshot.texture = Some(std::sync::Arc::new(SnapshotTexture {
            path: dir.join("cloth_albedo.png").to_string_lossy().into_owned(),
            width: 2, height: 2, rgba: [56, 67, 49, 255].repeat(4),
        }));
        snapshot.face_uvs = vec![vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]]; 6];
        let state = ViewerState {
            doc: "finish-swatch", look: 1, topology: 1, rest_positions: &snapshot.positions,
            snapshot: &snapshot, camera: OrbitCamera::new(), solid: true,
            material: PreviewMaterial::default(), channel: ViewChannel::Lit, ads: None,
        };
        let mut viewer = ViewerWorld::prepare(&state);
        let index = viewer.surfaces[0].1.index.expect("textured");
        let base = viewer.world.surfaces[index].material_flags;
        let color = viewer.world.color_atlas.rgba.as_ptr();
        let normal = viewer.world.normal_atlas.rgba.as_ptr();
        let objects = viewer.world.objects.as_ptr();
        std::fs::remove_dir_all(dir).expect("the slider must work without the fixture");
        for wear in 0..=255 {
            let finish = genos_weapons::finish::Finish { wear, dirt: 255 - wear };
            genos_scene_program::weapon_finish::set(state.doc, Some(finish));
            viewer.sync(&state);
            let flags = viewer.world.surfaces[index].material_flags;
            assert_eq!((flags >> 8) & 255, u32::from(wear));
            assert_eq!((flags >> 16) & 255, u32::from(255 - wear));
            assert_eq!(color, viewer.world.color_atlas.rgba.as_ptr());
            assert_eq!(normal, viewer.world.normal_atlas.rgba.as_ptr());
            assert_eq!(objects, viewer.world.objects.as_ptr());
        }
        genos_scene_program::weapon_finish::set(state.doc, None);
        viewer.sync(&state);
        assert_eq!(viewer.world.surfaces[index].material_flags, base);
    }

    #[test]
    fn sibling_pbr_maps_auto_discover_and_pack_color_and_normal_atlases() {
        let dir = std::env::temp_dir().join(format!(
            "genos-viewer-pbr-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ).replace(['(', ')'], ""));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("mkdir");
        let albedo_path = dir.join("hero_albedo.png");
        write_solid_png(&albedo_path, [200, 160, 120, 255]);
        write_solid_png(&dir.join("hero_normal.png"), [128, 192, 255, 255]);
        write_solid_png(&dir.join("hero_ao.png"), [128, 128, 128, 255]);
        write_solid_png(&dir.join("hero_roughness.png"), [90, 90, 90, 255]);
        write_solid_png(&dir.join("hero_metallic.png"), [210, 210, 210, 255]);

        let mut snapshot = unit_cube();
        snapshot.texture = Some(std::sync::Arc::new(SnapshotTexture {
            path: albedo_path.to_string_lossy().into_owned(),
            width: 2,
            height: 2,
            rgba: [200, 160, 120, 255].repeat(4),
        }));
        snapshot.face_uvs = vec![vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]]; 6];

        let mut vw = ViewerWorld::new();
        let state = ViewerState {
            doc: "hero",
            look: 1,
            topology: 1,
            rest_positions: &snapshot.positions,
            snapshot: &snapshot,
            camera: OrbitCamera::new(),
            solid: true,
            material: PreviewMaterial::default(),
            channel: ViewChannel::Lit,
            ads: None,
        };
        vw.sync(&state);
        let DrawKind::Mesh { surface, .. } = &vw.world().objects[1].kind else {
            panic!("expected mesh draw");
        };
        let surf = vw.world().surfaces[surface.expect("surface")];
        assert_eq!(
            surf.material_flags,
            MAT_BASE | MAT_PBR | MAT_ALPHA_METAL | MAT_NORMAL_ROUGH | genos_render::MAT_BAKED_VISIBILITY
        );
        assert!(surf.color[2] == 2 && surf.color[3] == 2);
        assert!(surf.normal[2] == 2 && surf.normal[3] == 2);
        assert_ne!(vw.world().color_atlas.key, 0);
        assert_ne!(vw.world().normal_atlas.key, 0);
        // Color atlas RGB is AO-darkened (< 200) and alpha holds metallic (~210).
        assert!(vw.world().color_atlas.rgba[0] < 180, "AO darkened red: {}", vw.world().color_atlas.rgba[0]);
        assert_eq!(vw.world().color_atlas.rgba[3], 210, "metallic stored in color alpha");
        let texel = &vw.world().normal_atlas.rgba[..4];
        assert_eq!(texel[2], 127, "half occluded");
        let [x, y] = [texel[0], texel[1]].map(|v| (f32::from(v) - 127.5) / 0.75);
        assert!(x.abs() < 1.0 && (y - 64.5).abs() < 1.0, "tangent tilt");
        let roughness = 1.125 * f32::from(texel[3]) - 0.125 * 0.75 * (0.5 * 0.5) * 255.0;
        assert!((roughness - 90.0).abs() < 1.0, "{roughness}");

        // Test channel inspection modes on the same PBR snapshot.
        for (channel, expected_rgb) in [
            (ViewChannel::Albedo, [200_u8, 160, 120]),
            (ViewChannel::Normal, [128, 192, 255]),
            (ViewChannel::Ao, [128, 128, 128]),
            (ViewChannel::Roughness, [90, 90, 90]),
        ] {
            let mut ch_state = state;
            ch_state.channel = channel;
            vw.sync(&ch_state);
            assert!(!vw.world().scene.lighting.direct.enabled, "{channel:?} disables direct lights");
            assert_eq!(vw.world().scene.lighting.ambient.mode, AmbientMode::Constant);
            assert_eq!(vw.world().scene.hdr.display, DisplayTransform::Legacy);
            assert_eq!(vw.world().normal_atlas.key, 0, "{channel:?} leaves normal atlas empty");
            assert_eq!(
                &vw.world().color_atlas.rgba[..3],
                &expected_rgb,
                "{channel:?} color atlas pixel mismatch"
            );
        }

        // Roughness without normal map sets MAT_FLAT_NORMAL | MAT_NORMAL_ROUGH.
        let mut rough_only = unit_cube();
        rough_only.face_uvs = vec![vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]]; 6];
        rough_only.roughness_map = Some(std::sync::Arc::new(SnapshotTexture {
            path: String::new(),
            width: 2,
            height: 2,
            rgba: [110, 110, 110, 255].repeat(4),
        }));
        vw.sync(&ViewerState {
            doc: "rough-only",
            look: 2,
            topology: 1,
            rest_positions: &rough_only.positions,
            snapshot: &rough_only,
            camera: OrbitCamera::new(),
            solid: true,
            material: PreviewMaterial::default(),
            channel: ViewChannel::Lit,
            ads: None,
        });
        let DrawKind::Mesh { surface, .. } = &vw.world().objects[1].kind else {
            panic!("expected mesh draw");
        };
        let surf = vw.world().surfaces[surface.expect("surface")];
        assert_eq!(
            surf.material_flags,
            MAT_BASE | MAT_PBR | MAT_FLAT_NORMAL | MAT_NORMAL_ROUGH
        );
        assert_eq!(&vw.world().normal_atlas.rgba[..4], &[128, 128, 255, 110]);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn pose_tick_updates_geometry_without_rebuilding_pbr_atlases() {
        let mut snap = unit_cube();
        snap.face_uvs = vec![vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]]; 6];
        snap.roughness_map = Some(std::sync::Arc::new(SnapshotTexture {
            path: String::new(),
            width: 2,
            height: 2,
            rgba: [110, 110, 110, 255].repeat(4),
        }));
        let mut vw = ViewerWorld::new();
        vw.sync(&ViewerState {
            doc: "anim-cube",
            look: 1,
            topology: 1,
            rest_positions: &snap.positions,
            snapshot: &snap,
            camera: OrbitCamera::new(),
            solid: true,
            material: PreviewMaterial::default(),
            channel: ViewChannel::Lit,
            ads: None,
        });
        let prev_color_key = vw.world().color_atlas.key;
        let prev_normal_key = vw.world().normal_atlas.key;
        let mut posed = snap.clone();
        posed.positions[0][1] += 0.5;
        vw.sync(&ViewerState {
            doc: "anim-cube",
            look: 2,
            topology: 1,
            rest_positions: &snap.positions,
            snapshot: &posed,
            camera: OrbitCamera::new(),
            solid: true,
            material: PreviewMaterial::default(),
            channel: ViewChannel::Lit,
            ads: None,
        });
        assert_eq!(vw.world().color_atlas.key, prev_color_key);
        assert_eq!(vw.world().normal_atlas.key, prev_normal_key);
        let DrawKind::Mesh { vertices, .. } = &vw.world().objects[1].kind else {
            panic!("expected posed mesh draw");
        };
        assert!(vertices.iter().any(|v| (v[1] - 0.5).abs() < 1e-5));
    }

    #[test]
    fn skinned_pose_tick_updates_only_bone_palette_and_keeps_vertices_resident() {
        let mut snap = unit_cube();
        snap.bones.push(genos_scene::SnapshotBone {
            name: "root".into(),
            head: [0.0, 0.0, 0.0],
            tail: Some([0.0, 1.0, 0.0]),
            parent: None,
        });
        snap.skin_influences = vec![([0, 0, 0, 0], [1.0, 0.0, 0.0, 0.0]); snap.positions.len()];
        let rest = snap.positions.clone();
        let mut vw = ViewerWorld::new();
        vw.sync(&ViewerState {
            doc: "skinned-cube",
            look: 1,
            topology: 1,
            rest_positions: &rest,
            snapshot: &snap,
            camera: OrbitCamera::new(),
            solid: true,
            material: PreviewMaterial::default(),
            channel: ViewChannel::Lit,
            ads: None,
        });
        let DrawKind::SkinnedMesh { vertices, skin, .. } = &vw.world().objects[1].kind else {
            panic!("expected GPU-skinned draw");
        };
        assert_eq!(*skin, 0);
        let verts_ptr = vertices.as_ptr();
        assert_eq!(vw.world().skins[0], vec![BoneDualQuat::IDENTITY]);

        // Advance clip pose (look changes, topology stays 1): vertices buffer pointer must stay
        // identical (zero re-triangulation) while world.skins[0] gets the new dual quaternion.
        let moved_dq = [[0.0, 0.0, 0.0, 1.0], [0.0, 0.5, 0.0, 0.0]];
        snap.bone_dual_quats = vec![moved_dq];
        vw.sync(&ViewerState {
            doc: "skinned-cube",
            look: 2,
            topology: 1,
            rest_positions: &rest,
            snapshot: &snap,
            camera: OrbitCamera::new(),
            solid: true,
            material: PreviewMaterial::default(),
            channel: ViewChannel::Lit,
            ads: None,
        });
        let DrawKind::SkinnedMesh { vertices: after_verts, .. } = &vw.world().objects[1].kind else {
            panic!("expected GPU-skinned draw");
        };
        assert_eq!(after_verts.as_ptr(), verts_ptr, "bind-pose vertex buffer must stay resident");
        assert_eq!(vw.world().skins[0][0].dual, [0.0, 0.5, 0.0, 0.0]);
    }

    /// What the open viewer shows: the map sets of its shown faces and their count.
    fn shown_sets(editor: &genos_editor_dock::Editor) -> (Vec<u16>, usize) {
        let state = editor.viewer_state().expect("the viewer is open");
        (state.snapshot.map_sets(), state.snapshot.faces.len())
    }

    #[test]
    fn the_viewer_draws_the_test_rifle_attachments_on_both_paths_and_a_switch_changes_them() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let text = std::fs::read_to_string(root.join("assets/test/meshes/test_rifle.json")).expect("the test rifle");
        if text.starts_with("version https://git-lfs") {
            return;
        }
        // The test rifle with a second muzzle option to switch to.
        let muzzle = r#""5199baf36c569e92"},"clip_sets":[]}]"#;
        let long = r#""5199baf36c569e92"},"clip_sets":[]},{"name":"long","mesh":{"path":"assets/test/meshes/test_rifle/test_rail_side.json"},"clip_sets":[]}]"#;
        assert!(text.contains(muzzle), "the fixture's muzzle option");
        let dir = std::env::temp_dir().join(format!("genos-viewer-held-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("dir");
        let file = dir.join("viewer_held_rifle.json");
        std::fs::write(&file, text.replacen(muzzle, long, 1)).expect("write");
        let mut editor = genos_editor_dock::Editor::new();
        editor.set_viewport([1280.0, 720.0]);
        editor.set_mesh_source(crate::MESH_SOURCE);
        let call = |editor: &mut genos_editor_dock::Editor, request: &str| editor.viewer_call(&genos_json::parse(request).expect("json")).expect(request);
        let opened = call(&mut editor, &format!(r#"{{"do":"open_file","path":"{}"}}"#, file.display()));
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(opened.get("shown_map_sets").and_then(genos_json::Value::as_i64), Some(6), "the rifle and its five attachments: {opened:?}");
        let (before, faces_before) = shown_sets(&editor);
        assert_eq!(before.len(), 6, "the rifle's own faces and one set per default attachment: {before:?}");
        // The GPU path: one mesh object (after the hidden floor) per map set, each its own surface.
        let mut gpu = ViewerWorld::new();
        gpu.sync(&editor.viewer_state().expect("state"));
        assert_eq!(gpu.world().objects.len(), 7, "the floor, the rifle and five attachments");
        let surfaces: std::collections::BTreeSet<Option<usize>> = gpu.surfaces.iter().map(|(_, s)| s.index).collect();
        assert_eq!(surfaces.len(), 6, "each draws with its own surface");
        // Switch the muzzle: the other attachment is drawn, the default is not.
        let switched = call(&mut editor, r#"{"do":"viewer_view","wear":{"muzzle":"long"}}"#);
        let wearing = switched.get("slots").and_then(genos_json::Value::as_array).and_then(|s| s.iter().find(|s| s.get("name").and_then(genos_json::Value::as_str) == Some("muzzle"))).and_then(|s| s.get("wearing")).and_then(genos_json::Value::as_str);
        assert_eq!(wearing, Some("long"));
        let (after, faces_after) = shown_sets(&editor);
        assert_eq!(after.len(), 6);
        assert_ne!(after, before, "the muzzle's map set is another one");
        assert_ne!(faces_after, faces_before, "the long option has another face count than the default muzzle");
        gpu.sync(&editor.viewer_state().expect("state"));
        assert_eq!(gpu.world().objects.len(), 7);
        let drawn: Vec<u16> = gpu.surfaces.iter().map(|(set, _)| *set).collect();
        assert_eq!(drawn, after, "the GPU draws the switched attachment");
        call(&mut editor, r#"{"do":"close_viewer"}"#);
    }
}

#[cfg(test)]
#[path = "native_load_tests.rs"]
mod native_load_tests;
