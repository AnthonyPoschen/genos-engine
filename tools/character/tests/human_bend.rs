//! Fold a 20 mm square tube with sparse IDs and reverse-ordered samples.
use genos_character::{
    human_bend::{measure_bend, Bend},
    Result,
};
use serde_json::{json, Value};
const CHAIN: [&str; 3] = ["upper_arm_l", "forearm_l", "hand_l"];
fn tube(gap: f64) -> (Value, Value, Bend) {
    let bones = |y: f64, z: f64| json!([{"name":CHAIN[0],"position":[0,y,z],"parent":null},{"name":CHAIN[1],"position":[0,0,0],"parent":CHAIN[0]},{"name":CHAIN[2],"position":[0,-y,z],"parent":CHAIN[1]}]);
    let mut rest = vec![];
    let mut posed = vec![];
    let mut faces = vec![];
    let mut weights = vec![];
    let mut previous = [0; 4];
    for height in [35_f64, 25., 15., 5., 2., -2., -5., -15., -25., -35.] {
        let mut row = [0; 4];
        for (i, (x, z)) in [(-10., -10.), (10., -10.), (10., 10.), (-10., 10.)]
            .into_iter()
            .enumerate()
        {
            let id = rest.len() * 3 + 1;
            row[i] = id;
            rest.push(json!([id, x / 1000., height / 1000., z / 1000.]));
            weights.push(json!([id, [[CHAIN[usize::from(height < 0.)], 1]]]));
            let y = height.signum() * if z > 0. { gap / 2. } else { 20. };
            posed.push(json!({"id":id,"position":[x/1000.,y/1000.,(height.abs()-if z<0.{2.}else{0.})/1000.]}));
        }
        if previous[0] != 0 {
            for i in 0..4 {
                let j = (i + 3) % 4;
                faces.push(json!([
                    faces.len() + 1,
                    [previous[j], previous[i], row[i], row[j]]
                ]));
            }
        }
        previous = row;
    }
    posed.reverse();
    (
        json!({"vertices":rest,"faces":faces,"bones":bones(0.05,0.),"weights":weights,"uvs":[],"objects":[],"seams":[],"parts":[],"slots":[],"references":[],"selection":{"mode":"face","vertices":[],"edges":[],"faces":[]}}),
        json!({"clip":"hold","time":0,"vertices":posed,"bones":bones(0.03,0.04)}),
        Bend {
            bone: CHAIN[1].into(),
            radius_mm: 10.,
            half_band_mm: 21.,
            clearance_mm: 3.,
            part: None,
            proximal: None,
            distal: None,
        },
    )
}
fn near(v: &Value, expected: f64) {
    assert!(
        (v.as_f64().unwrap_or(f64::NAN) - expected).abs() < 1e-7,
        "{v} vs {expected}"
    );
}
#[test]
fn contact_requires_a_nonnegative_close_gap() -> Result<()> {
    for (gap, run) in [(-1.5, 0.), (1.5, 29.5), (5., 0.)] {
        let (mesh, sample, mut opt) = tube(gap);
        let result = measure_bend(&mesh, &sample, &opt)?;
        near(&result["min_gap_mm"], gap);
        assert_eq!(result["runs_mm"], json!([run, run, run]));
        opt.clearance_mm = 1.;
        near(&measure_bend(&mesh, &sample, &opt)?["center_run_mm"], 0.);
    }
    Ok(())
}
#[test]
fn rigid_rotation_preserves_volume_and_lengths_on_custom_chain() -> Result<()> {
    let (mut mesh, mut sample, mut opt) = tube(2.);
    for (i, name) in ["shoulder", "elbow", "wrist"].iter().enumerate() {
        mesh["bones"][i]["name"] = json!(name);
        sample["bones"][i]["name"] = json!(name);
    }
    opt.bone = "elbow".into();
    opt.proximal = Some("shoulder".into());
    opt.distal = Some("wrist".into());
    let rest: Vec<(u64, f64, f64, f64)> = serde_json::from_value(mesh["vertices"].clone())?;
    sample["vertices"] = Value::Array(
        rest.iter()
            .map(|(id, x, y, z)| json!({"id":id,"position":[0.3+z,y-0.4,-x]}))
            .collect(),
    );
    let r = measure_bend(&mesh, &sample, &opt)?;
    for key in ["volume_ratio", "stretch", "compression"] {
        near(&r[key], 1.);
    }
    near(&r["max_fold_deg"], 90.);
    near(&r["center_run_mm"], 0.);
    assert!(r["min_gap_mm"].is_null());
    Ok(())
}
#[test]
fn invalid_geometry_rejected() -> Result<()> {
    let (mut mesh, mut sample, opt) = tube(2.);
    mesh["faces"].as_array_mut().ok_or("faces")?.remove(9);
    assert!(measure_bend(&mesh, &sample, &opt)
        .is_err_and(|e| e.to_string().contains("Open joint band")));
    sample["bones"] = mesh["bones"].clone();
    assert!(measure_bend(&mesh, &sample, &opt).is_err_and(|e| e.to_string().contains("bend plane")));
    Ok(())
}
#[test]
fn cli_samples_clip_without_changing_document() -> Result<()> {
    let (mesh, _, _) = tube(2.);
    let tmp = tempfile::tempdir()?;
    let path = tmp.path().join("tube.json");
    let clips = tmp.path().join("tube.clips");
    let doc = json!({"format":"genos-mesh-document","version":1,"mesh":mesh}).to_string();
    std::fs::write(&path, &doc)?;
    std::fs::write(&clips,json!({"clips":[{"name":"fold","duration":1,"tracks":[{"bone":CHAIN[1],"keys":[{"time":0,"rotation":[0,0,0]},{"time":1,"rotation":[-90,0,0]}]}]}]}).to_string())?;
    let result = std::process::Command::new(env!("CARGO_BIN_EXE_human-bend"))
        .arg(&path)
        .arg("--clips")
        .arg(&clips)
        .args([
            "--clip",
            "fold",
            "--bone",
            CHAIN[1],
            "--radius-mm",
            "10",
            "--half-band-mm",
            "21",
            "--time",
            "0.5",
            "--time",
            "1",
            "--min-run-mm",
            "50",
        ])
        .output()?;
    assert_eq!(
        result.status.code(),
        Some(1),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let rows: Value = serde_json::from_slice(&result.stdout)?;
    near(&rows[0]["angle_deg"], 45.);
    near(&rows[1]["angle_deg"], 90.);
    assert!(rows[1]["failures"][0].is_string());
    assert_eq!(std::fs::read_to_string(path)?, doc);
    Ok(())
}
