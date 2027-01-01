use genos_foliage::grass::{Grass, Stroke};
use genos_math::Vec3;

fn flat(_: f32, _: f32) -> Option<f32> {
    Some(0.)
}

fn field(length: [f32; 2]) -> Result<Grass, String> {
    let mut grass = Grass::terrain(Vec3::new(1., 1., 1.));
    grass.apply(
        Stroke {
            radius: 6000.,
            center: [0.; 2],
            density: 225,
            length,
            width: 0.025,
            seed: 53,
        },
        flat,
    )?;
    Ok(grass)
}

#[test]
fn dense_lawn_and_meadow_have_overlapping_distance_bands_and_a_bounded_visible_count(
) -> Result<(), String> {
    for (length, reach) in [([0.1, 0.25], 2048.), ([0.4, 0.6], 4096.)] {
        let grass = field(length)?;
        let mut count = 0;
        let mut near = 0;
        let mut mid = 0;
        let mut distant = 0;
        let mut edge = 0;
        let mut mid_at_edge = 0;
        for tuft in grass.clumps() {
            let r = (tuft.root.x - 1.).hypot(tuft.root.z - 1.);
            assert!(r < reach);
            count += 1;
            match tuft.variant / 8 {
                0 | 3 if (75. ..110.).contains(&r) => near += 1,
                1 if (75. ..110.).contains(&r) => mid += 1,
                1 if (340. ..490.).contains(&r) => mid_at_edge += 1,
                2 if (340. ..490.).contains(&r) => distant += 1,
                2 if r > 0.85 * reach => edge += 1,
                _ => {}
            }
        }
        eprintln!("height {length:?} visible {count} overlapping near {near}/{mid} far {mid_at_edge}/{distant} outer {edge}");
        assert!(count < 200_000);
        assert!(near > 500 && mid > 500);
        assert!(mid_at_edge > 200 && distant > 100);
        assert!(edge > 25);
    }
    Ok(())
}

#[test]
fn a_flight_thins_the_lawn_by_height_then_restores_the_same_roots() -> Result<(), String> {
    let mut grass = field([0.1, 0.25])?;
    let start = grass.clumps().collect::<Vec<_>>();
    let mut previous = start.len();
    for altitude in [30., 80., 150., 360., 640., 1100., 1800., 2100.] {
        grass.follow(Vec3::new(1., altitude, 1.), flat)?;
        let count = grass.clumps().count();
        eprintln!("altitude {altitude} visible {count}");
        assert!(count < previous);
        if altitude < 2000. {
            assert!(count > 0);
        }
        previous = count;
    }
    assert_eq!(previous, 0);
    grass.follow(Vec3::new(9000., 600., 7000.), flat)?;
    grass.follow(Vec3::new(1., 1., 1.), flat)?;
    assert!(grass.clumps().eq(start));
    Ok(())
}
