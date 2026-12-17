use genos_foliage::{tree::Tree, Contact, Wind};
use genos_math::Vec3;
use genos_physics::Body;

const ROOT: Vec3 = Vec3::new(-2.0, 1.5, 3.0);

fn advance(tree: &mut Tree, wind: &Wind, hz: u16, seconds: u16) {
    let dt = 1.0 / f32::from(hz);
    for frame in 0..hz * seconds {
        tree.step(dt, f32::from(frame) * dt, wind, &[]);
    }
}

#[test]
fn gusts_bend_connected_branches_consistently_across_frame_rates_and_then_subside() {
    let wind = Wind::new(Vec3::X * 7.0, 0.8, 21);
    let rest = Tree::new(ROOT, 5.0, 17);
    let mut reference = rest.clone();
    advance(&mut reference, &wind, 60, 2);
    assert!(reference.segments().len() <= 32);
    assert_eq!(reference.segments()[0].start, ROOT);
    let crown_moves = reference
        .segments()
        .iter()
        .zip(rest.segments())
        .any(|(s, before)| s.leaf && s.end.x - before.end.x > 0.25);
    assert!(crown_moves);
    assert!(reference.segments()[0].end.x > ROOT.x + 0.02);
    for (before, after) in rest.segments().iter().zip(reference.segments()) {
        if let Some(parent) = after.parent {
            assert_eq!(after.start, reference.segments()[parent].end);
        }
        let length = (before.end - before.start).length();
        assert!(((after.end - after.start).length() - length).abs() < 1.0e-5);
    }
    for hz in [30, 144] {
        let mut tree = rest.clone();
        advance(&mut tree, &wind, hz, 2);
        for (i, segment) in rest.segments().iter().enumerate() {
            let rest_axis = segment.end - segment.start;
            let angle = |tree: &Tree| {
                let axis = tree.segments()[i].end - tree.segments()[i].start;
                rest_axis.cross(axis).length().atan2(rest_axis.dot(axis))
            };
            let expected = angle(&reference);
            assert!((angle(&tree) - expected).abs() <= 0.01 * expected);
        }
    }
    advance(&mut reference, &Wind::default(), 60, 3);
    for (before, after) in rest.segments().iter().zip(reference.segments()) {
        assert!((after.end - before.end).length() < 0.001);
    }
}

#[test]
fn a_horizontal_cut_at_ground_level_topples_the_tree() {
    for height in [2.0, 5.0, 12.0] {
        let mut tree = Tree::new(ROOT, height, 9);
        let strength = tree.segments()[0].break_impulse();
        assert_eq!(tree.hit(ROOT, Vec3::X * strength), Some(0));
        advance(&mut tree, &Wind::default(), 60, 6);
        let trunk = tree.segments()[0];
        assert!(
            (trunk.end.y - trunk.start.y).abs() < height * 0.2,
            "{trunk:?}"
        );
    }
}

#[test]
fn a_light_strike_rotates_the_whole_trunk_around_the_base_then_dies_away() {
    let mut tree = Tree::new(ROOT, 5.0, 7);
    let trunk = tree.segments()[0];
    let point = trunk.start.lerp(trunk.end, 0.8);
    assert_eq!(tree.hit(point, Vec3::X * f32::NAN), None);
    assert_eq!(tree.hit(point, Vec3::X * 20.0), Some(0));
    tree.step(0.1, 0.0, &Wind::default(), &[]);
    let lower = tree.segments()[0];
    let upper = tree.segments()[1];
    assert_eq!(lower.start, ROOT);
    assert!(lower.end.x > ROOT.x + 0.01);
    assert!(upper.end.x > lower.end.x + 0.01);
    advance(&mut tree, &Wind::default(), 60, 3);
    assert!((tree.segments()[0].end - trunk.end).length() < 0.001);
    assert!(tree.segments()[0].damage > 0.0);
}

#[test]
fn point_hits_accumulate_on_one_fork_and_only_its_children_fall() -> Result<(), &'static str> {
    let mut tree = Tree::new(ROOT, 5.0, 99);
    let rest = tree.segments().to_vec();
    let fork = rest
        .iter()
        .position(|s| !s.leaf && (s.end - s.start).x.abs() > 0.1)
        .ok_or("no lateral fork")?;
    let branch = rest[fork];
    let point = branch.start.lerp(branch.end, 0.7);
    let impulse = Vec3::X * (0.51 * branch.break_impulse());
    assert_eq!(tree.hit(ROOT + 8.0 * Vec3::X, impulse), None);
    assert_eq!(tree.hit(point, impulse), Some(fork));
    assert!((tree.segments()[fork].damage - 0.51).abs() < 0.001);
    assert!(tree.segments().iter().all(|s| !s.detached));
    assert_eq!(tree.hit(point, impulse), Some(fork));
    assert_eq!(tree.hit(point, impulse), None);
    let mut replay = tree.clone();
    advance(&mut tree, &Wind::default(), 60, 5);
    advance(&mut replay, &Wind::default(), 60, 5);
    assert_eq!(replay.segments(), tree.segments());
    let fallen = tree.segments()[fork];
    assert!(fallen.broken && fallen.start.y < branch.start.y - 0.5);
    let mut children = 0;
    let mut lowest = f32::INFINITY;
    for (i, segment) in tree.segments().iter().enumerate() {
        if segment.parent == Some(fork) {
            children += 1;
            assert_eq!(segment.start, fallen.end);
            assert!(segment.detached && !segment.broken);
        } else if segment.cut_from == Some(fork) {
            assert_eq!(segment.start, branch.start);
            assert!((segment.end - point).length() < 1e-5);
            assert!(!segment.detached && !segment.broken);
        } else if i != fork {
            assert_eq!(*segment, rest[i]);
        }
        if segment.detached {
            lowest = lowest.min(segment.start.y.min(segment.end.y) - segment.radius);
        }
    }
    assert!(children >= 2);
    assert!((lowest - ROOT.y).abs() < 0.001);
    Ok(())
}

#[test]
fn light_and_heavy_bodies_bend_or_break_the_trunk_at_contact() -> Result<(), &'static str> {
    let mut tree = Tree::new(ROOT, 5.0, 7);
    let trunk = tree.segments()[0];
    let mut body = Body::sphere(ROOT + Vec3::Y - Vec3::X * 0.25, 20.0, 0.25);
    body.velocity = Vec3::X;
    let contact = Contact::from_body(&body).ok_or("missing moving body")?;
    tree.step(0.1, 0.0, &Wind::default(), &[contact]);
    assert!(tree.segments()[0].end.x > trunk.end.x + 0.005);
    assert!(!tree.segments()[0].broken);
    let vehicle = Contact {
        mass: 1500.0,
        velocity: 10.0 * Vec3::X,
        ..contact
    };
    tree.step(0.1, 0.1, &Wind::default(), &[vehicle]);
    assert!(tree.segments().iter().all(|s| s.detached || s.is_stump()));
    let stump = tree
        .segments()
        .iter()
        .find(|s| s.cut_from == Some(0))
        .ok_or("missing stump")?;
    assert_eq!(stump.start, ROOT);
    assert!((stump.end.y - contact.center.y).abs() < 0.01);
    assert!(tree.segments()[0].broken);
    advance(&mut tree, &Wind::default(), 60, 6);
    let fallen = tree.segments()[0];
    assert!((fallen.end.y - fallen.start.y).abs() < 1.0, "{fallen:?}");
    tree.set_root_height(7.0);
    let raised = tree.segments()[0];
    assert!((raised.end.y - fallen.end.y - (7.0 - ROOT.y)).abs() < 0.001);
    advance(&mut tree, &Wind::default(), 60, 1);
    assert!((tree.segments()[0].end - raised.end).length() < 0.01);
    Ok(())
}
