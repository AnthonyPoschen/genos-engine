use super::{open, scope_fixture as sf, Camera, PresentedFrame};
use genos_render::effects::{Emitter, GpuEffects, Shape};

/// Compare fine changes across the outer part of the projected cloud
/// against its own contrast on a broader scale. A brighter or darker
/// tint alone should leave this ratio unchanged.
fn edge_detail(image: &[f64]) -> f64 {
    let mut fine = 0.;
    let mut broad = 0.;
    // At four metres a radius of 1.5 m projects to about 63 pixels.
    for y in 28usize..152 {
        for x in 98usize..222 {
            let r2 = x.abs_diff(160).pow(2) + y.abs_diff(90).pow(2);
            if !(32 * 32..62 * 62).contains(&r2) {
                continue;
            }
            let i = y * 320 + x;
            for stride in [1, 320] {
                fine += (image[i - stride] - image[i + stride]).powi(2);
                broad += (image[i - 6 * stride] - image[i + 6 * stride]).powi(2);
            }
        }
    }
    assert!(broad > 10000., "missing cloud contrast {broad}");
    (fine / broad).sqrt()
}

#[test]
fn billows_resolve_finer_edges_than_smooth_clouds() {
    let (_guard, mut owner) = open();
    let mut camera = Camera::new(0., 0., 0.);
    camera.view_tan = sf::BASE_TAN;
    let (_, _, forward) = genos_render::scope::basis(&camera);
    let p = camera.position + forward * 4.;
    let mut world = sf::dark_world();
    let mut stream = GpuEffects::new(64);
    let mut capture = |shape| {
        stream.clear();
        stream.burst(
            Emitter {
                shape,
                origin: [p.x, p.y, p.z],
                density: 0.8,
                opacity: [0.8; 3],
                radius: [1.5; 3],
                color: [0.42; 3],
                emission: 0.25,
                ..Default::default()
            },
            1,
            34,
        );
        stream.step(0.1);
        stream.present(&mut world);
        let frame =
            PresentedFrame::from_draw(&mut owner.window, &mut owner.device, &world, &camera);
        edge_detail(&frame.luma())
    };
    let smooth = capture(Shape::Smooth);
    let billow = capture(Shape::Billow);
    eprintln!("particle edge detail smooth={smooth:.4} billow={billow:.4}");
    assert!(billow > 1.2 * smooth, "(guard billows)");
}
