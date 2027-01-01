//! Compare moving shrub silhouettes to a stationary reference across one TAA cycle.
mod common;
#[allow(dead_code, reason = "only the backdrop and quad are needed")]
mod scope_fixture;
use common::PresentedFrame;
use genos_foliage::{
    grass::{Grass, Stroke},
    procedural::{Detail, PlantKind, PlantRecipe},
};
use genos_render::{
    foliage::{GrassDraw, PlantMesh},
    Renderer,
};
use genos_scene::Camera;
use scope_fixture as sf;
#[test]
fn moving_foliage_retains_edge_contrast() -> Result<(), String> {
    let mut window = genos_window::Window::open_proof(sf::WIDTH, sf::HEIGHT)?;
    let frame = window.pump();
    let (renderer, permit) =
        Renderer::open(window.display, window.surface, frame.width, frame.height)?;
    let mut owner = genos_window::Lifecycle::new(window, renderer, permit);
    let mut camera = Camera::new(0., 0., 0.);
    camera.view_tan = sf::BASE_TAN;
    let (right, up, forward) = genos_render::scope::basis(&camera);
    let mut world = sf::dark_world();
    world.objects.push(sf::mesh(
        sf::quad(camera.position + forward * 25., right, up, [9., 6.]),
        [1.; 3],
        [4.; 3],
        genos_render::identity_pose(),
        None,
    ));
    let mut field = Grass::landscape(camera.position);
    field.apply_mix(
        Stroke {
            center: [0., -15.],
            radius: 2.,
            density: 225,
            length: [1.7, 1.9],
            width: 0.01,
            seed: 14,
        },
        vec![("shrub.glb".into(), 100)],
        |_, _| Some(camera.position.y - 0.85),
    )?;
    let mut draw = GrassDraw::default();
    let mesh = PlantRecipe::new(PlantKind::Shrub, 177)
        .generate()
        .mesh(Detail::Economy);
    draw.register_mesh(
        "shrub.glb",
        PlantMesh {
            vertices: mesh.vertices,
            normals: mesh.normals,
            colors: mesh.colors,
        },
    )?;
    draw.replant(&mut world, &field);
    owner.device.set_antialias(genos_render::Antialias::Taa);
    let start = camera.position;
    let mut contrast = |pan: f32, strafe: f32| {
        let mut energy = 0.;
        // Finish each pass at the same pose. Measure horizontal luminance
        // gradients across the crown over the last eight presented frames.
        for step in -31_i16..=0 {
            let shift = f32::from(step) * camera.view_tan / 240.;
            camera.set_pose(start + right * (shift * strafe * 15.), shift * pan, 0.);
            let frame =
                PresentedFrame::from_draw(&mut owner.window, &mut owner.device, &world, &camera);
            if step > -8 {
                let luma = frame.luma();
                for row in luma.chunks_exact(640).skip(210).take(60) {
                    for pair in row[250..391].windows(2) {
                        energy += (pair[0] - pair[1]).powi(2);
                    }
                }
            }
        }
        (energy / (140. * 60. * 8.)).sqrt()
    };
    let still = contrast(0., 0.);
    let pan = contrast(3.5, 0.);
    let strafe = contrast(0., 2.5);
    eprintln!("RMS edge contrast: still {still}, pan {pan}, strafe {strafe}");
    assert!(still > 10.);
    assert!(pan > 0.8 * still);
    assert!(strafe > 0.8 * still);
    Ok(())
}
