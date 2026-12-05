//! Landmarks named on a region's reference are stored once with the region,
//! survive a save, and convert between the reference's pixels and the view
//! and world positions.

mod common;

use genos_json::{parse, Value};
use genos_meshkernel::document::Documents;
use genos_meshkernel::primitives;

fn go(docs: &mut Documents, text: &str) -> Result<Value, String> {
    docs.execute("g", "agent", &parse(text).unwrap_or(Value::Null), None)
}

fn num(v: &Value, path: &[&str]) -> f64 {
    let mut at = v;
    for key in path {
        at = match key.parse::<usize>() {
            Ok(i) => at.as_array().and_then(|a| a.get(i)).unwrap_or(&Value::Null),
            Err(_) => at.get(key).unwrap_or(&Value::Null),
        };
    }
    at.as_f64().unwrap_or(f64::NAN)
}

/// A 200 x 100 white image to register a region on.
fn image(dir: &std::path::Path) -> String {
    let rgb = vec![255_u8; 200 * 100 * 3];
    let path = dir.join("ref.png");
    std::fs::write(&path, genos_meshkernel::raster::png(&rgb, 200, 100)).ok();
    path.to_string_lossy().into_owned()
}

fn setup(tag: &str) -> (Documents, std::path::PathBuf) {
    let dir =
        common::unique_temp_dir().join(format!("genos-landmarks-{}-{tag}", std::process::id()));
    std::fs::create_dir_all(&dir).ok();
    let mut docs = Documents::new();
    docs.open("g", primitives::uv_sphere(0.5, 16, 8).unwrap_or_default())
        .ok();
    let reference = image(&dir);
    let region = format!(
        r#"{{"command":"region_set","name":"side","center":[0,0,0.1],"radius":0.1,"yaw":-90,"reference":"{reference}","crop":[0,0,1,1]}}"#
    );
    assert!(go(&mut docs, &region).is_ok());
    (docs, dir)
}

#[test]
fn a_landmark_is_stored_with_the_region_and_converted_to_view_and_world() {
    let (mut docs, _dir) = setup("convert");
    // The crop is 200 x 100 pixels, so the span is 200 and the region's
    // radius 0.1 covers 200 pixels: 1000 pixels per world unit. Pixel
    // (100, 50) is the image centre, the region centre.
    let reply = go(
        &mut docs,
        r#"{"command":"landmark_set","region":"side","name":"nose-tip","pixel":[150,50]}"#,
    )
    .unwrap_or(Value::Null);
    let view_right = num(&reply, &["landmarks", "0", "view", "0"]);
    assert!(
        (view_right - 0.05).abs() < 1e-9,
        "50 pixels right of centre is 0.05: {view_right}"
    );
    let got = go(&mut docs, r#"{"command":"landmark_get","region":"side"}"#).unwrap_or(Value::Null);
    assert!((num(&got, &["landmarks", "0", "pixel", "0"]) - 150.0).abs() < 1e-9);
    // Yaw -90 looks along x: view right is world +z, so the world point is z 0.15.
    let z = num(&got, &["landmarks", "0", "world", "2"]);
    assert!((z - 0.15).abs() < 1e-6, "world z {z}");
}

#[test]
fn pixels_and_world_round_trip() {
    let (mut docs, _dir) = setup("round");
    let there = go(
        &mut docs,
        r#"{"command":"pixel_to_world","region":"side","points":[[37,81]]}"#,
    )
    .unwrap_or(Value::Null);
    let w: Vec<f64> = (0..3)
        .map(|k| num(&there, &["points", "0", "world", &k.to_string()]))
        .collect();
    let back = go(
        &mut docs,
        &format!(
            r#"{{"command":"world_to_pixel","region":"side","points":[[{},{},{}]]}}"#,
            w[0], w[1], w[2]
        ),
    )
    .unwrap_or(Value::Null);
    assert!(
        (num(&back, &["points", "0", "pixel", "0"]) - 37.0).abs() < 1e-6,
        "{back:?}"
    );
    assert!(
        (num(&back, &["points", "0", "pixel", "1"]) - 81.0).abs() < 1e-6,
        "{back:?}"
    );
}

#[test]
fn landmarks_survive_a_save_and_a_region_reset() {
    let (mut docs, dir) = setup("save");
    go(&mut docs, r#"{"command":"landmark_set","region":"side","landmarks":{"chin":[120,90],"crown":[100,5]}}"#).ok();
    // Setting the region again keeps its landmarks.
    assert!(go(
        &mut docs,
        r#"{"command":"region_set","name":"side","radius":0.1}"#
    )
    .is_ok());
    let got = go(&mut docs, r#"{"command":"landmark_get","region":"side"}"#).unwrap_or(Value::Null);
    assert_eq!(
        got.get("landmarks")
            .and_then(Value::as_array)
            .map(<[Value]>::len),
        Some(2),
        "{got:?}"
    );
    let path = dir.join("saved.json");
    assert!(go(
        &mut docs,
        &format!(r#"{{"command":"save","path":"{}"}}"#, path.display())
    )
    .is_ok());
    let mut fresh = Documents::new();
    fresh
        .open("g", primitives::uv_sphere(0.5, 16, 8).unwrap_or_default())
        .ok();
    let loaded_ok = go(
        &mut fresh,
        &format!(r#"{{"command":"load","path":"{}"}}"#, path.display()),
    );
    assert!(loaded_ok.is_ok(), "{loaded_ok:?}");
    let loaded =
        go(&mut fresh, r#"{"command":"landmark_get","region":"side"}"#).unwrap_or(Value::Null);
    assert_eq!(
        loaded
            .get("landmarks")
            .and_then(Value::as_array)
            .map(<[Value]>::len),
        Some(2),
        "{loaded:?}"
    );
    go(
        &mut fresh,
        r#"{"command":"landmark_clear","region":"side","name":"chin"}"#,
    )
    .ok();
    let after =
        go(&mut fresh, r#"{"command":"landmark_get","region":"side"}"#).unwrap_or(Value::Null);
    assert_eq!(
        after
            .get("landmarks")
            .and_then(Value::as_array)
            .map(<[Value]>::len),
        Some(1)
    );
}
