use genos_character::{human_checks as hc, Result, Vec3};
use serde_json::json;
fn points<const N: usize>(p: [[i32; 3]; N]) -> [Vec3; N] {
    p.map(|v| Vec3::from_array(v.map(f64::from)))
}
#[test]
fn crossing_counts_patch_rows_in_both_orders_but_excludes_touches() -> Result<()> {
    let mut p = points([
        [-2, -2, 0],
        [2, -2, 0],
        [2, 2, 0],
        [-2, 2, 0],
        [-1, 0, -1],
        [1, 0, -1],
        [1, 0, 1],
        [-1, 0, 1],
    ]);
    let both = [[0, 1, 2, 3], [4, 5, 6, 7]];
    assert_eq!(hc::crossing_quads(&p, &both, &both[..1])?, [[1, 0]]);
    assert_eq!(hc::crossing_quads(&p, &both[..1], &both)?, [[0, 1]]);
    for _ in 0..2 {
        for v in &mut p[4..] {
            v.z += 1.;
        }
        assert_eq!(hc::crossing_quads(&p, &both[..1], &both[1..])?.len(), 0);
    }
    Ok(())
}
#[test]
fn oblique_view_reveals_globe_behind_lid() -> Result<()> {
    let p = points([
        [0, 0, 0],
        [2, 0, 0],
        [2, 2, 0],
        [0, 2, 0],
        [0, 0, 1],
        [2, 0, 1],
        [2, 2, 1],
        [0, 2, 1],
    ]);
    let faces = [vec![0, 1, 2, 3], vec![4, 5, 6, 7]];
    for (slope, expected) in [(0., 0), (1., 2), (-1., 2)] {
        assert_eq!(
            hc::eye_exposure(&p, &faces, &faces[0], &faces[1], 1., slope)?,
            expected
        );
    }
    assert_eq!(
        hc::eye_exposure(&p, &faces, &faces[1], &faces[0], 1., 0.)?,
        4
    );
    Ok(())
}
#[test]
fn signed_gaps_and_dental_travel() -> Result<()> {
    let rest = points([[-2, 0, 1], [0, 1, 2], [2, 0, 1], [0, 0, 2]]);
    let mut seal = rest;
    seal[3].y += 2.;
    let mut open = rest;
    open[3].y -= 3.;
    let rounded = rest.map(|v| v * Vec3::new(0.5, 1., 1.));
    assert_eq!(
        hc::mouth_motion(&rest, &seal, &open, &rounded, &[0, 1, 2, 3])?,
        [-1., 4., 2.]
    );
    let travel = hc::jaw_travel(
        &rest,
        &open,
        &[("fixed".into(), vec![1]), ("moving".into(), vec![3])].into(),
    )?;
    assert_eq!(travel["fixed"], [0., 0.]);
    assert_eq!(travel["moving"], [3., 3.]);
    Ok(())
}
#[test]
fn disjoint_masks_cannot_share_a_bone() {
    let clips = ["aa", "oo"].map(|name| json!({"name":name,"tracks":[{"bone":"jaw"}]}));
    assert!(hc::check_masks(
        &json!({"speech":["jaw"]}),
        &json!(clips),
        &json!({"aa":"speech","oo":"speech"}),
        true
    )
    .is_err_and(|e| e.to_string().contains("jaw")));
}
#[test]
fn influences_required_for_every_vertex() -> Result<()> {
    let bones = json!([{"name":"joint","position":[0,0,0],"tail":[0,1,0],"parent":null}]);
    let mut mesh = json!({"bones":bones,"vertices":[[7,0,0,0]],"weights":[[7,[["joint",1]]]]});
    assert!(hc::check_skin(&mesh, &bones, 4, 1e-5)?.is_empty());
    mesh["weights"][0][1][0][0] = json!("unknown");
    assert!(
        hc::check_skin(&mesh, &bones, 4, 1e-5).is_err_and(|e| e.to_string().contains("vertex 7"))
    );
    Ok(())
}
#[test]
fn removable_shell_and_crown() -> Result<()> {
    let faces = [[0, 2, 1], [2, 0, 3], [0, 1, 3], [1, 2, 3]]
        .into_iter()
        .enumerate()
        .collect::<Vec<_>>();
    hc::check_closed(&json!(faces))?;
    assert!(hc::check_closed(&json!(faces[..3])).is_err_and(|e| e.to_string().contains("Edge")));
    let v = json!([[1, 0, 7, 3], [2, 0, 9, 3]]);
    assert!((hc::hair_height(&v, &[1], &[2])? - 2.).abs() < 1e-9);
    assert!(hc::hair_height(&v, &[1], &[1, 2]).is_err());
    Ok(())
}
#[test]
fn local_turn_and_edge_ratios() -> Result<()> {
    let rest = points([[0, 0, 0], [1, 0, 0], [0, 1, 0], [1, 1, 0]]);
    let faces = [vec![0, 1, 2], vec![1, 3, 2]];
    assert!(hc::max_fold_deg(&rest, &faces)? < 1e-5);
    let mut fold = rest;
    fold[3] = Vec3::ZERO;
    assert!((hc::max_fold_deg(&fold, &faces)? - 180.).abs() < 1e-5);
    assert_eq!(
        hc::edge_ratios(&rest, &rest.map(|v| v * 2.), &[0, 1], &[1, 3])?,
        vec![2., 2.]
    );
    assert!(hc::edge_ratios(&rest, &fold, &[0], &[3]).is_err());
    Ok(())
}
#[test]
fn finger_angle_and_contact() -> Result<()> {
    let sample = json!({"bones":[{"name":"a","position":[0,0,0],"tail":[0,1,0]},{"name":"b","position":[0,0,0],"tail":[0,1,1]}]});
    assert!((hc::finger_bend(&sample, "a", "b")? - 45.).abs() < 1e-7);
    assert_eq!(
        hc::ground_clearances(
            &points([[0, 1, 0], [0, 0, 0], [0, 3, 0]]),
            &[vec![0, 1], vec![2]],
            1.
        )?,
        vec![-1., 2.]
    );
    Ok(())
}
#[test]
fn projected_outlines_interpolate_between_rings() -> Result<()> {
    let p = points([[-1, 0, 0], [1, 0, 0], [3, 2, 0], [-1, 2, 0]]);
    let outline = |view, h: &[f64]| {
        hc::limb_profile(&p, &[vec![0, 1, 2, 3]], Vec3::ZERO, Vec3::Y * 2., view, h)
    };
    assert_eq!(outline(Vec3::Z, &[0.5, 1.5])?, vec![[-1., 1.5], [-1., 2.5]]);
    assert_eq!(outline(-Vec3::Z, &[1.])?, vec![[-2., 1.]]);
    assert!(outline(Vec3::Y, &[1.]).is_err());
    assert!(outline(Vec3::Z, &[3.]).is_err());
    Ok(())
}
#[test]
fn toe_bend_excludes_bind_and_pitch() -> Result<()> {
    let foot = |a: Vec3, b: Vec3| json!({"bones":[{"name":"foot","position":Vec3::ZERO,"tail":a},{"name":"toe","position":a,"tail":a+b}]});
    let bind = foot(Vec3::X, Vec3::X + Vec3::Y);
    let swing = foot(-Vec3::Z, Vec3::Y - Vec3::Z);
    let push = foot(-Vec3::Z, Vec3::Y);
    assert!(hc::toe_bend(&bind, &swing, "foot", "toe")? < 1e-7);
    assert!((hc::toe_bend(&bind, &push, "foot", "toe")? - 45.).abs() < 1e-7);
    Ok(())
}
