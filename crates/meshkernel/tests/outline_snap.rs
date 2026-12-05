//! `outline_snap` through the command: a rough outline picked on a region's
//! reference lands on the edge the picture shows, in the image's own
//! pixels, and refuses what it can't use.

mod common;

use genos_json::{parse, Value};
use genos_meshkernel::document::Documents;
use genos_meshkernel::{primitives, raster};

fn go(docs: &mut Documents, text: &str) -> Result<Value, String> {
    docs.execute("g", "agent", &parse(text).unwrap_or(Value::Null), None)
}

/// A 200 by 120 picture with a bright ellipse (centre 100,60, radii 60 and 30).
fn picture() -> String {
    let (width, height) = (200_usize, 120_usize);
    let mut rgb = Vec::new();
    for y in 0..height {
        for x in 0..width {
            let (dx, dy) = (
                (f64::from(u32::try_from(x).unwrap_or(0)) - 100.0) / 60.0,
                (f64::from(u32::try_from(y).unwrap_or(0)) - 60.0) / 30.0,
            );
            let v = if dx * dx + dy * dy < 1.0 { 210 } else { 35 };
            rgb.extend_from_slice(&[v, v, v]);
        }
    }
    let path = common::unique_temp_dir().join(format!("genos-snap-{}.png", std::process::id()));
    std::fs::write(&path, raster::png(&rgb, width, height)).ok();
    path.display().to_string()
}

fn setup() -> Documents {
    let mut docs = Documents::new();
    docs.open("g", primitives::uv_sphere(0.5, 32, 24).unwrap_or_default())
        .ok();
    let region = format!(
        r#"{{"command":"region_set","name":"r","center":[0,0,0.5],"radius":0.1,"reference":"{}","crop":[0,0,1,1]}}"#,
        picture()
    );
    assert!(go(&mut docs, &region).is_ok());
    docs
}

fn points(reply: &Value) -> Vec<[f64; 2]> {
    reply
        .get("points")
        .and_then(Value::as_array)
        .map_or_else(Vec::new, |a| {
            a.iter()
                .filter_map(|p| {
                    p.as_array().map(|p| {
                        [
                            p[0].as_f64().unwrap_or(f64::NAN),
                            p[1].as_f64().unwrap_or(f64::NAN),
                        ]
                    })
                })
                .collect()
        })
}

fn off_ellipse(p: [f64; 2]) -> f64 {
    let r = (((p[0] - 100.0) / 60.0).powi(2) + ((p[1] - 60.0) / 30.0).powi(2)).sqrt();
    (r - 1.0).abs() * 30.0
}

#[test]
fn a_rough_border_lands_on_the_edge_from_either_side() {
    for scale in [0.88, 1.12] {
        let mut docs = setup();
        let ring: Vec<String> = (0..24)
            .map(|k| {
                let a = f64::from(k) / 24.0 * std::f64::consts::TAU;
                format!(
                    "[{:.2},{:.2}]",
                    100.0 + 60.0 * scale * a.cos(),
                    60.0 + 30.0 * scale * a.sin()
                )
            })
            .collect();
        let command = format!(
            r#"{{"command":"outline_snap","region":"r","points":[{}],"closed":true,"search":12}}"#,
            ring.join(",")
        );
        let reply = go(&mut docs, &command).unwrap_or(Value::Null);
        let landed = points(&reply);
        assert_eq!(landed.len(), 24, "{reply:?}");
        let worst = landed.iter().map(|p| off_ellipse(*p)).fold(0.0, f64::max);
        assert!(worst < 2.2, "scale {scale}: worst {worst}");
    }
}

#[test]
fn no_edge_in_reach_leaves_points_and_a_bad_request_is_refused() {
    let mut docs = setup();
    let far =
        r#"{"command":"outline_snap","region":"r","points":[[5,5],[15,8],[30,6]],"search":3}"#;
    let reply = go(&mut docs, far).unwrap_or(Value::Null);
    assert_eq!(
        reply.get("snapped").and_then(Value::as_u64),
        Some(0),
        "{reply:?}"
    );
    assert!(go(
        &mut docs,
        r#"{"command":"outline_snap","region":"r","points":[[5,5]]}"#
    )
    .is_err());
    assert!(go(
        &mut docs,
        r#"{"command":"outline_snap","region":"nope","points":[[5,5],[9,9]]}"#
    )
    .is_err());
}
