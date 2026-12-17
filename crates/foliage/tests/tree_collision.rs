use genos_foliage::tree::{SweepBox, Tree};
use genos_foliage::Wind;
use genos_math::{Mat4, Quat, Vec3};

fn crossing(tree: &Tree, height: f32, x: f32) -> Option<genos_foliage::tree::Impact> {
    let hull = |z| {
        SweepBox::new(
            Mat4::from_translation(Vec3::new(x, height, z)),
            Vec3::ZERO,
            Vec3::new(0.85, 0.2, 2.0),
        )
    };
    tree.sweep(hull(-8.0), hull(8.0))
}

#[test]
fn a_large_tree_stops_the_same_vehicle_that_shears_a_sapling() -> Result<(), &'static str> {
    let velocity = Vec3::Z * 10.0;
    let mass = 3000.;
    for (height, broken) in [(3.0, true), (8.0, false)] {
        let mut tree = Tree::new(Vec3::ZERO, height, 21);
        let hit = crossing(&tree, 0.5, 0.).ok_or("tunnelled through trunk")?;
        let trunk = tree.segments()[0];
        assert_eq!(hit.segment, 0);
        assert!((hit.time - ((8. - trunk.radius - 2.) / 16.)).abs() < 1e-4);
        assert!((hit.point - Vec3::new(0., 0.5, -trunk.radius)).length() < 1e-4);
        let response = tree.resolve(hit, velocity, mass);
        assert_eq!(response.broken, broken);
        let after = velocity + response.impulse / mass;
        assert!(after.z >= 0. && after.z < 10.);
        if broken {
            let work = 0.5 * mass * (velocity.length_squared() - after.length_squared());
            assert!((work - trunk.break_energy()).abs() < 0.05);
            let residual = tree
                .segments()
                .iter()
                .find(|s| s.cut_from == Some(0))
                .ok_or("missing stump")?;
            assert_eq!(residual.start, Vec3::ZERO);
            assert!((residual.end - Vec3::Y * 0.5).length() < 1e-4);
            assert_eq!(residual.end, tree.segments()[0].start);
            assert!(crossing(&tree, 0.5, 0.).is_none());
            tree.step(0.1, 0., &Wind::default(), &[]);
            assert!(tree.segments()[0].start.z > 0.1);
        } else {
            assert!(after.length() < 1.0e-5);
            tree.step(0.1, 0., &Wind::default(), &[]);
            assert!(tree.segments()[0].end.z > 0.001);
        }
    }
    Ok(())
}

#[test]
fn throttle_against_wood_does_not_chop_it_and_backing_out_is_free() -> Result<(), &'static str> {
    let mut tree = Tree::new(Vec3::ZERO, 3., 3);
    let mass = 3000.;
    let hit = crossing(&tree, 0.45, 0.).ok_or("no trunk")?;
    for _ in 0..1000 {
        let response = tree.resolve(hit, Vec3::Z, mass);
        assert!(!response.broken);
        assert!((response.impulse + Vec3::Z * mass).length() < 0.01);
    }
    let retreat = tree.resolve(hit, -Vec3::Z * 20., mass);
    assert_eq!(retreat.impulse, Vec3::ZERO);
    assert!(!retreat.broken);
    assert!(tree.resolve(hit, Vec3::Z * 10., mass).broken);
    assert_eq!(tree.resolve(hit, Vec3::Z * 10., mass).impulse, Vec3::ZERO);
    Ok(())
}

#[test]
fn a_corner_hit_keeps_tangential_momentum_and_a_near_miss_clears() -> Result<(), &'static str> {
    let mut tree = Tree::new(Vec3::ZERO, 8., 3);
    let radius = tree.segments()[0].radius;
    assert!(crossing(&tree, 0.7, 0.85 + radius + 0.002).is_none());
    let hit = crossing(&tree, 0.7, 0.85 + radius * 0.8).ok_or("missed corner")?;
    assert!((hit.normal - Vec3::new(0.8, 0., -0.6)).length() < 0.001);
    let velocity = Vec3::Z * 12.;
    let response = tree.resolve(hit, velocity, 3000.);
    let after = velocity + response.impulse / 3000.;
    assert!(!response.broken);
    assert!(after.dot(hit.normal).abs() < 0.001);
    assert!((after.length() - 9.6).abs() < 0.01);
    Ok(())
}

#[test]
fn a_yawed_chassis_can_hit_with_the_front_corner_at_world_scale() -> Result<(), &'static str> {
    let base = Vec3::new(15900., 13., -15700.);
    let tree = Tree::new(base, 8., 8);
    let motion = |z| {
        let rotation = Mat4::from_quat(Quat::from_axis_angle(Vec3::Y, std::f32::consts::FRAC_PI_2));
        SweepBox::new(
            Mat4::from_translation(base + Vec3::new(1.75, 0.6, z)) * rotation,
            Vec3::ZERO,
            Vec3::new(0.8, 0.25, 2.0),
        )
    };
    let impact = tree.sweep(motion(4.), motion(-4.)).ok_or("miss")?;
    assert!(
        (impact.point - (base + Vec3::new(0., 0.6, tree.segments()[0].radius))).length() < 0.002
    );
    assert!((impact.normal - Vec3::Z).length() < 0.001);
    assert!(tree.sweep(motion(1.05), motion(4.)).is_none());
    Ok(())
}

#[test]
fn two_cuts_keep_the_crown_and_previously_severed_fork_separate() -> Result<(), &'static str> {
    let mut tree = Tree::new(Vec3::ZERO, 6., 51);
    let pristine = tree.clone();
    let limb = tree.segments()[4];
    let fork = limb.start.lerp(limb.end, 0.49);
    assert_eq!(tree.hit(fork, Vec3::X * 100.), Some(4));
    let first_cut = tree.revision();
    let remainder = tree
        .segments()
        .iter()
        .position(|s| s.cut_from == Some(4))
        .ok_or("missing fork stump")?;
    assert_eq!(tree.hit(Vec3::Y * 0.86, Vec3::Z * 300.), Some(0));
    assert!(tree.segments()[remainder].detached);
    assert_ne!(first_cut, tree.revision());
    assert_eq!(tree.fallen_contacts().count(), 2);
    tree.step(0.15, 0., &Wind::default(), &[]);
    assert!((tree.segments()[4].start - tree.segments()[remainder].end).length() > 0.04);
    assert_eq!(tree.segments()[remainder].start, tree.segments()[0].end);
    assert_eq!(tree.segments()[5].start, tree.segments()[4].end);
    let mut lower = pristine;
    let cut = limb.start.lerp(limb.end, 0.34);
    assert_eq!(lower.hit(cut, Vec3::Z * 100.), Some(4));
    assert_ne!(lower.revision(), first_cut);
    Ok(())
}

#[test]
fn the_normal_energy_needed_depends_on_prior_damage_and_car_mass() -> Result<(), &'static str> {
    let mut tree = Tree::new(Vec3::ZERO, 8., 33);
    let trunk = tree.segments()[0];
    let hit = crossing(&tree, 0.65, 0.).ok_or("missed trunk")?;
    let velocity = Vec3::Z * 10.;
    let mut intact = tree.clone();
    assert!(!intact.resolve(hit, velocity, 3000.).broken);
    assert!(intact.resolve(hit, velocity, 4500.).broken);
    assert_eq!(
        tree.hit(Vec3::Y * 0.65, Vec3::X * (trunk.break_impulse() * 0.3)),
        Some(0)
    );
    assert!(tree.resolve(hit, velocity, 3000.).broken);
    Ok(())
}

#[test]
fn the_cut_on_a_bent_trunk_meets_the_surface_strike_and_follows_the_root(
) -> Result<(), &'static str> {
    let mut tree = Tree::new(Vec3::ZERO, 6., 44);
    let wind = Wind::new(Vec3::X * 10., 0.8, 31);
    tree.step(0.7, 0., &wind, &[]);
    let trunk = tree.segments()[1];
    let core = trunk.start.lerp(trunk.end, 0.43);
    let point = core + Vec3::Z * (trunk.radius * 0.98);
    assert_eq!(tree.hit(point, Vec3::Z * 150.), Some(1));
    let stump = tree
        .segments()
        .iter()
        .position(|s| s.cut_from == Some(1))
        .ok_or("no stump")?;
    let piece = tree.segments()[stump];
    assert!((piece.end - core).length() < 0.0001);
    assert_eq!(piece.end, tree.segments()[1].start);
    let length = (piece.end - piece.start).length();
    tree.step(0.8, 0.7, &wind, &[]);
    let later = tree.segments()[stump];
    assert_eq!(later.start, tree.segments()[0].end);
    assert!(((later.end - later.start).length() - length).abs() < 0.0001);
    assert!((later.end - tree.segments()[1].start).length() > 0.3);
    Ok(())
}
