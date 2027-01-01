//! A loading screen owns the window until the game chooses to reveal the destination.
mod common;

use common::PresentedFrame;
use genos_load::{GltfMesh, GltfScene, MeshInstance, PbrMaterial, Primitive};
use genos_render::{MaterialAtlas, Renderer, World};
use genos_scene::{Camera, Floor, Light, LightingPreset, LightingSettings, Scene, Vec3};
use genos_window::{Lifecycle, ShutdownDevice, Window};
use std::time::{Duration, Instant};

fn destination() -> World {
    let mut scene = Scene::from_lists(
        Floor {
            position: Vec3::ZERO,
            half_x: 5.0,
            half_z: 5.0,
            color: [0.7; 3],
        },
        Vec::new(),
        Vec::new(),
        vec![Light {
            position: Vec3::new(0.0, 2.0, 0.0),
            color: [3.0, 2.7, 2.4],
            direction: Vec3::ZERO,
        }],
    );
    scene.lighting = LightingSettings::preset(LightingPreset::High);
    let mut world = World::from_scene(scene);
    world.color_atlas = MaterialAtlas::from_rgba(8, 8, [100, 140, 180, 255].repeat(64));
    world
}

fn prepare(
    window: &mut Window,
    renderer: &mut Renderer,
    world: &World,
    camera: &Camera,
    animate: bool,
) -> Result<(), String> {
    let before = renderer.frames_presented();
    let (w, h) = renderer.picture_extent();
    let start = Instant::now();
    let mut images = 0;
    let size = usize::try_from(w * h * 4).map_err(|e| e.to_string())?;
    let pixels = vec![50; size];
    {
        let mut loading = renderer.prepare_scene(world, camera);
        assert!(
            !loading.poll()?,
            "cannot finish before the target submission retires"
        );
        loop {
            if animate && loading.try_present_pixels(w, h, &pixels)? {
                images += 1;
                assert!(!loading.try_present_pixels(w, h, &pixels)?);
            }
            if loading.poll()? {
                break;
            }
            let _ = window.pump();
            assert!(
                start.elapsed() < Duration::from_secs(60),
                "destination did not become ready"
            );
            std::thread::yield_now();
        }
        assert!(
            loading.poll()?,
            "polling a ready destination must be idempotent"
        );
    }
    assert_eq!(images > 0, animate);
    assert_eq!(renderer.frames_presented(), before + images);
    assert!(renderer
        .stream_probe()
        .textures
        .iter()
        .any(|t| t.color && t.shown.is_some()));
    if world.scene.lighting.cone.enabled {
        assert!(renderer.cone_field_fine());
    }
    Ok(())
}

#[test]
fn only_explicit_loading_images_and_the_reveal_reach_the_window() -> Result<(), String> {
    let mut window = Window::open_proof(320, 180)?;
    let size = window.pump();
    let (renderer, permit) =
        Renderer::open(window.display, window.surface, size.width, size.height)?;
    let mut owner = Lifecycle::new(window, renderer, permit);
    let renderer = &mut *owner.device;
    let window = &mut *owner.window;
    let mut world = destination();
    // The real destination also needs a landscape shadow tree. The
    // abandoned world below only has the analytic floor and lamp.
    let panel = GltfScene {
        meshes: vec![GltfMesh {
            primitives: vec![Primitive {
                positions: vec![[-1., 0., 0.], [1., 0., 0.], [0., 2., 0.]],
                normals: vec![[0., 0., 1.]; 3],
                indices: vec![0, 1, 2],
                material: Some(0),
                ..Primitive::default()
            }],
            ..GltfMesh::default()
        }],
        instances: vec![MeshInstance {
            mesh: 0,
            transform: genos_render::identity_pose(),
            node_name: None,
            skin: None,
        }],
        materials: vec![PbrMaterial::default()],
        ..GltfScene::default()
    };
    assert_eq!(world.add_landscape_instances(&panel).count(), 1);
    let mut camera = Camera::opening();
    camera.set_pose(Vec3::new(0.0, 1.6, 2.0), 0.0, -0.45);
    renderer.present_loading(&[])?;
    let initial = renderer.frames_presented();
    {
        let abandoned = destination();
        let mut loading = renderer.prepare_scene(&abandoned, &camera);
        assert!(!loading.poll()?);
    }
    assert_eq!(renderer.frames_presented(), initial);
    prepare(window, renderer, &world, &camera, true)?;
    let before_reveal = renderer.frames_presented();
    let _ = PresentedFrame::from_draw(window, renderer, &world, &camera);
    assert_eq!(renderer.frames_presented(), before_reveal + 1);
    camera.set_pose(Vec3::new(65.0, 1.6, 2.0), 0.0, -0.45);
    prepare(window, renderer, &world, &camera, false)?;
    world.scene.lighting.cone.enabled = false;
    prepare(window, renderer, &world, &camera, false)?;
    assert_eq!(renderer.frames_presented(), before_reveal + 1);
    Ok(())
}
