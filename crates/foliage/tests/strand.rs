use genos_foliage::strand::{Batch, Root};
use genos_foliage::{Contact, Wind};
use genos_math::Vec3;

fn hair(side: u16) -> Result<Batch, String> {
    let corners = [Vec3::ZERO, Vec3::Y, Vec3::Z, Vec3::Y + Vec3::Z];
    let mut roots = Vec::new();
    for y in 0..side {
        for z in 0..side {
            let [u, v] = [y, z].map(|i| f32::from(i) / f32::from(side));
            roots.push(Root {
                position: Vec3::new(0.0, u, v),
                direction: Vec3::X,
                length: 0.3,
                width: 0.001,
                uv: [u, v],
            });
        }
    }
    Batch::new(corners, Vec3::X, 0.3, roots)
}

#[test]
fn a_stationary_contact_bends_only_nearby_guides_until_it_leaves() -> Result<(), String> {
    let mut batch = hair(12)?;
    let contact = Contact {
        center: Vec3::new(0.2, -0.05, 0.0),
        velocity: Vec3::ZERO,
        radius: 0.15,
        mass: 20.0,
    };
    let calm = Wind::default();
    batch.step(0.05, 0.0, &calm, &[contact]);
    let first = batch.offsets()[0];
    batch.step(0.4, 0.05, &calm, &[contact]);
    let [near, top, back, far] = batch.offsets();
    assert!(first.y > 0.0 && near.y > first.y);
    assert_eq!([top, back, far], [Vec3::ZERO; 3]);
    let clear = Contact {
        center: Vec3::new(1.0, 0.0, 0.0),
        ..contact
    };
    batch.step(0.1, 0.45, &calm, &[clear]);
    assert!((0.01..near.y).contains(&batch.offsets()[0].y));
    batch.step(1.0, 0.55, &calm, &[clear]);
    assert!(batch.offsets().iter().all(|bend| bend.length() < 0.001));
    Ok(())
}

#[test]
fn a_small_contact_between_guides_parts_hair_and_a_moving_body_drags_it() -> Result<(), String> {
    let mut batch = hair(8)?;
    let mut moving = batch.clone();
    let touch = Contact {
        center: Vec3::new(0.2, 0.5, 0.5),
        velocity: Vec3::ZERO,
        radius: 0.1,
        mass: 2.0,
    };
    batch.step(0.25, 0.0, &Wind::default(), &[touch]);
    let bends = batch.offsets();
    assert!(bends[0].y < 0.0 && bends[3].y > 0.0);
    let drag = Contact {
        velocity: Vec3::Y * 4.0,
        ..touch
    };
    moving.step(0.25, 0.0, &Wind::default(), &[drag]);
    assert!(moving.offsets().iter().all(|bend| bend.y > 0.0));
    Ok(())
}

#[test]
fn a_moving_patch_keeps_its_bind_pose_and_bends_against_its_motion() -> Result<(), String> {
    let mut batch = hair(16)?;
    let bind = batch.clone();
    let delta = Vec3::new(0.0, 0.25, 0.0);
    batch.translate(delta);
    batch.step(0.1, 0.0, &Wind::default(), &[]);
    assert_eq!(batch.translation(), delta);
    assert_eq!(batch.corners(), bind.corners().map(|p| p + delta));
    assert_eq!(batch.roots(), bind.roots());
    assert!(batch.offsets().iter().all(|bend| bend.y < -0.05));
    batch.step(1.0, 0.1, &Wind::default(), &[]);
    assert!(batch.offsets()[0].length() < 0.001);
    Ok(())
}

#[test]
fn one_and_ten_thousand_roots_share_the_same_four_guide_responses() -> Result<(), String> {
    let mut dense = hair(100)?;
    let mut sparse = hair(1)?;
    let wind = Wind::new(Vec3::new(9.0, 0.0, 5.0), 0.0, 1);
    dense.step(0.25, 0.0, &wind, &[]);
    for frame in 0..15_u16 {
        sparse.step(1.0 / 60.0, f32::from(frame) / 60.0, &wind, &[]);
    }
    assert_eq!(dense.roots().len(), 10_000);
    for (a, b) in dense.offsets().into_iter().zip(sparse.offsets()) {
        assert!(a.z > 0.2 && a.x.abs() < 1e-6);
        assert!((a - b).length() < 1e-5);
    }
    Ok(())
}
