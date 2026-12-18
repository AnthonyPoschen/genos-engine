#[path = "../../tests/scratch.rs"]
mod scratch;

use genos_editor::{preview::LiveScene, PreviewVehicle};
use genos_json::{int, parse, Value};
use genos_math::Vec3;
use std::{env, fs, path::Path, process::Command};

#[test]
fn parked_and_rejected_vehicles_release_scene_data() -> Result<(), Box<dyn std::error::Error>> {
    let dir = scratch::unique_temp_dir();
    let scene_file = Path::new("vehicle-yard.scene");
    if !scene_file.exists() {
        let field = dir.join("flat.r16");
        fs::write(&field, vec![0; 257 * 257 * 2])?;
        genos_terrain::pack(&field, &dir.join("flat.terrain"), [0, 0], [1, 1], [7., 24.])?;
        fs::write(
            dir.join(scene_file),
            "name vehicle-yard\nkind terrain\ncheckpoint yard 32 16 32 yaw 0\n\
             check yard mean 1\nterrain flat.terrain\n",
        )?;
        let child = Command::new(env::current_exe()?)
            .current_dir(&dir)
            .env("GENOS_SCENES", &dir)
            .arg("--exact")
            .arg(std::thread::current().name().ok_or("unnamed test")?)
            .status()?;
        assert!(child.success());
        return Ok(());
    }

    let mut live = LiveScene::open(&dir, "vehicle-yard")?;
    let assets = Path::new(env!("CARGO_MANIFEST_DIR")).join("../crates/load/fixtures");
    let spec = r#"{"body":"quad.glb","wheel":"quad.glb","track":1.8,"wheelbase":3,"radius":0.45,"driver":[0,1,0]}"#;
    let vehicle = parse(spec)?;
    let mut bad = vehicle.clone();
    if let Value::Object(fields) = &mut bad {
        fields.push(("collision_width_m".into(), int(100)));
    }
    let scene = |live: &LiveScene| {
        let world = live.world();
        (
            world.objects.len(),
            world.moving_occluders.len(),
            world.surfaces.len(),
            world.color_atlas.key,
            world.color_atlas.rgba.len(),
        )
    };
    let original = scene(&live);
    let existing = live.world().objects.len();
    let bytes = live.world().color_atlas.rgba.len();
    let bay = |x| Vec3::new(x, 16., 32.);
    let first = PreviewVehicle::spawn(&mut live, &vehicle, &assets, bay(32.), 0.)?;
    let one = scene(&live);
    assert!(live.world().color_atlas.rgba.len() > bytes);
    let visible = |live: &LiveScene, x: f32| {
        live.world().objects[existing..]
            .iter()
            .any(|draw| !draw.hidden && (draw.bounds.center[0] - x).abs() < 1.)
    };
    let error = PreviewVehicle::spawn(&mut live, &bad, &assets, bay(50.), 0.)
        .err()
        .ok_or("oversized body accepted")?;
    assert!(error.contains("collision_width_m"));
    assert_eq!(scene(&live), one);
    let second = PreviewVehicle::spawn(&mut live, &vehicle, &assets, bay(50.), 0.)?;
    assert!(visible(&live, 32.) && visible(&live, 50.));
    second.remove(&mut live);
    assert_eq!(scene(&live), one);
    first.remove(&mut live);
    assert_eq!(scene(&live), original);
    Ok(())
}
