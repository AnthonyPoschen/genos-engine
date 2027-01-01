//! Analytic strain, independent of any asset or skeleton.
use genos_character::{
    deformation::{chord_deviation, DeformationScan, Limits},
    Result, Vec3,
};
use serde_json::{json, Value};
const IDS: [u64; 4] = [11, 29, 33, 80];
const SQUARE: [Vec3; 4] = [Vec3::ZERO, Vec3::X, Vec3::new(1., 1., 0.), Vec3::Y];
fn mesh(points: [Vec3; 4]) -> Value {
    let vertices = IDS
        .into_iter()
        .zip(points)
        .map(|(id, p)| json!([id, p.x, p.y, p.z]))
        .collect::<Vec<_>>();
    json!({"vertices":vertices,"faces":[[150,IDS]],"weights":IDS.map(|id|json!([id,[["thigh",1]]]))})
}
fn pose(points: [Vec3; 4]) -> Value {
    json!({"vertices":IDS.into_iter().zip(points).rev().map(|(id,point)|json!({"id":id,"position":point})).collect::<Vec<_>>()})
}
fn scan(doc: &Value) -> Result<DeformationScan> {
    DeformationScan::new(doc, None, &[], None)
}
fn near(row: &Value, expected: f64) {
    assert!(
        (row["value"].as_f64().unwrap_or(f64::NAN) - expected).abs() < 1e-7,
        "{row}, wanted {expected}"
    );
}
#[test]
fn chord_tracks_a_crease_without_extrapolation() -> Result<()> {
    let mut profile = [
        Vec3::ZERO,
        Vec3::new(1., 1., 0.),
        Vec3::new(2., 3., 4.),
        Vec3::X * 4.,
    ];
    assert!((chord_deviation(&profile)? - 5.).abs() < 1e-8);
    profile.reverse();
    assert!((chord_deviation(&profile.map(|v| Vec3::new(v.z, v.x, v.y) + 27.))? - 5.).abs() < 1e-8);
    assert!((chord_deviation(&[Vec3::ZERO, Vec3::X * 4., Vec3::X * 3.])? - 1.).abs() < 1e-8);
    for invalid in [&profile[..2], &[Vec3::ZERO; 3], &[Vec3::NAN; 3]] {
        assert!(chord_deviation(invalid).is_err());
    }
    Ok(())
}
#[test]
fn rigid_motion_and_shuffled_ids_preserve_magnitudes() -> Result<()> {
    let m = scan(&mesh(SQUARE))?.measure(
        &pose(SQUARE.map(|p| Vec3::new(p.y, p.z, p.x) + 2.)),
        &Limits::new(),
    )?;
    for name in [
        "stretch",
        "compression",
        "area_loss",
        "area_gain",
        "crowding",
        "aspect",
    ] {
        near(&m[name], 1.);
    }
    for name in ["corner_deg", "twist_deg", "fold_deg", "shear_deg"] {
        near(&m[name], 0.);
    }
    assert_eq!(m["stretch"]["bone"], "thigh");
    assert_eq!(m["stretch"]["vertices"], json!(IDS));
    Ok(())
}
#[test]
fn diagonal_squeeze_preserves_area_but_not_stretch() -> Result<()> {
    let m = scan(&mesh(SQUARE))?.measure(
        &pose(SQUARE.map(|v| Vec3::new(2.125 * v.x + 1.875 * v.y, 1.875 * v.x + 2.125 * v.y, v.z))),
        &Limits::new(),
    )?;
    near(&m["area_loss"], 1.);
    near(&m["stretch"], 4.);
    near(&m["compression"], 4.);
    near(&m["aspect"], 16.);
    for name in ["corner_deg", "shear_deg"] {
        assert!(m[name]["value"].as_f64().is_some_and(|n| n > 80.));
    }
    Ok(())
}
#[test]
fn incident_area_and_relative_twist() -> Result<()> {
    let patch = scan(&mesh(SQUARE))?;
    let m = patch.measure(&pose(SQUARE.map(|p| p * 0.5)), &Limits::new())?;
    near(&m["area_loss"], 4.);
    near(&m["crowding"], 4.);
    near(&m["area_gain"], 0.25);
    assert_eq!(m["area_loss"]["face"], 150);
    let mut warped = SQUARE;
    warped[2].z = 1.;
    let m = patch.measure(&pose(warped), &Limits::new())?;
    near(&m["fold_deg"], 60.);
    assert!(m["twist_deg"]["value"].as_f64().is_some_and(|n| n > 40.));
    near(
        &scan(&mesh(warped))?.measure(&pose(warped), &Limits::new())?["twist_deg"],
        0.,
    );
    Ok(())
}
#[test]
fn hinge_counts_original_faces_once_and_ignores_flat_diagonals() -> Result<()> {
    let patch = scan(
        &json!({"vertices":[[0,0,0,0],[1,1,0,0],[2,1,1,0],[3,0,1,0],[4,1,0,1],[5,1,1,1]],"faces":[[19,[0,1,2,3]],[51,[1,4,5,2]]] }),
    )?;
    let m = patch.findings(
        &patch.fields(&patch.rest)?,
        &Limits::from([
            ("fold_deg".into(), 45.),
            ("bend_deg".into(), 45.),
            ("aspect".into(), 0.9),
        ]),
    );
    near(&m["bend_deg"], 0.);
    assert_eq!(m["bend_deg"]["faces_over_limit"], 0);
    assert_eq!(m["fold_deg"]["faces_over_limit"], 2);
    assert_eq!(m["aspect"]["faces_over_limit"], 2);
    Ok(())
}
#[test]
fn triangle_metrics_and_invalid_topology() -> Result<()> {
    let mut doc = mesh(SQUARE);
    doc["faces"] = json!([[150, [11, 29, 33]]]);
    let patch = scan(&doc)?;
    let m = patch.measure(&pose(SQUARE), &Limits::new())?;
    for name in ["aspect", "fold_deg", "corner_deg", "twist_deg"] {
        assert_eq!(m[name], json!({"value":null}));
    }
    assert!(patch
        .measure(&json!({"vertices":[]}), &Limits::new())
        .is_err());
    assert!(patch
        .measure(&pose([Vec3::ZERO; 4]), &Limits::new())
        .is_err());
    for faces in [
        json!([[7, IDS], [7, [11, 29, 33]]]),
        json!([[7, IDS], [8, [11, 29, 111]]]),
    ] {
        doc["faces"] = faces;
        assert!(scan(&doc).is_err());
    }
    Ok(())
}
