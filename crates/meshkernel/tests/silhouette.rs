//! The silhouette of a reference image comes out as an outline in its own
#![allow(clippy::panic)]
//! pixels: the subject, not specks or other pieces, on a light or a dark
//! ground, with every deliberate exclusion reported back.

mod common;

use genos_json::{parse, Value};
use genos_meshkernel::document::Documents;
use genos_meshkernel::primitives;

const W: usize = 220;
const H: usize = 160;

fn go(docs: &mut Documents, text: &str) -> Result<Value, String> {
    docs.execute("g", "agent", &parse(text).unwrap_or(Value::Null), None)
}

fn docs() -> Documents {
    let mut docs = Documents::new();
    docs.open("g", primitives::uv_sphere(0.5, 8, 4).unwrap_or_default())
        .ok();
    docs
}

/// A subject (an ellipse 60 wide by 40 tall about (110, 80)), a second
/// smaller blob, and specks; light on dark when `invert`.
fn picture(tag: &str, invert: bool) -> String {
    let (ground, ink) = if invert { (30_u8, 220_u8) } else { (235, 40) };
    let mut rgb = vec![ground; W * H * 3];
    let mut paint = |x: usize, y: usize| {
        for c in 0..3 {
            rgb[(y * W + x) * 3 + c] = ink;
        }
    };
    for y in 0..H {
        for x in 0..W {
            let (dx, dy) = (
                f64::from(u32::try_from(x).unwrap_or(0)) - 110.0,
                f64::from(u32::try_from(y).unwrap_or(0)) - 80.0,
            );
            if (dx / 60.0).powi(2) + (dy / 40.0).powi(2) <= 1.0 {
                paint(x, y);
            }
            if (dx + 90.0).abs() < 12.0 && (dy + 60.0).abs() < 12.0 {
                paint(x, y);
            }
        }
    }
    for (x, y) in [(200, 20), (30, 140), (190, 140)] {
        paint(x, y);
    }
    let path =
        common::unique_temp_dir().join(format!("genos-sil-{}-{tag}.png", std::process::id()));
    std::fs::write(&path, genos_meshkernel::raster::png(&rgb, W, H)).ok();
    path.to_string_lossy().into_owned()
}

fn bounds(reply: &Value) -> [f64; 4] {
    let points = reply
        .get("points")
        .and_then(Value::as_array)
        .map_or_else(Vec::new, <[Value]>::to_vec);
    let xs: Vec<f64> = points
        .iter()
        .filter_map(|p| p.as_array().and_then(|a| a[0].as_f64()))
        .collect();
    let ys: Vec<f64> = points
        .iter()
        .filter_map(|p| p.as_array().and_then(|a| a[1].as_f64()))
        .collect();
    let min = |v: &[f64]| v.iter().copied().fold(f64::MAX, f64::min);
    let max = |v: &[f64]| v.iter().copied().fold(f64::MIN, f64::max);
    [min(&xs), min(&ys), max(&xs), max(&ys)]
}

fn near(got: f64, want: f64, by: f64) -> bool {
    (got - want).abs() <= by
}

#[test]
fn the_largest_piece_is_traced_whatever_the_ground() {
    for (tag, invert) in [("light", false), ("dark", true)] {
        let path = picture(tag, invert);
        let reply = go(
            &mut docs(),
            &format!(r#"{{"command":"outline_extract","path":"{path}"}}"#),
        )
        .unwrap_or(Value::Null);
        let [x0, y0, x1, y1] = bounds(&reply);
        assert!(
            near(x0, 50.0, 3.0) && near(x1, 170.0, 3.0),
            "{tag}: width {x0}..{x1} from {reply:?}"
        );
        assert!(
            near(y0, 40.0, 3.0) && near(y1, 120.0, 3.0),
            "{tag}: height {y0}..{y1}"
        );
        assert!(
            reply
                .get("points")
                .and_then(Value::as_array)
                .is_some_and(|p| p.len() > 8 && p.len() < 200),
            "simplified to a modest polygon"
        );
    }
}

#[test]
fn a_seed_picks_another_piece_and_a_bad_seed_is_an_error() {
    let path = picture("seed", false);
    let reply = go(
        &mut docs(),
        &format!(r#"{{"command":"outline_extract","path":"{path}","seed":[20,20]}}"#),
    )
    .unwrap_or(Value::Null);
    let [x0, y0, x1, y1] = bounds(&reply);
    assert!(
        near(x0, 9.0, 3.0) && near(x1, 31.0, 3.0) && near(y0, 9.0, 3.0) && near(y1, 31.0, 3.0),
        "the small blob: {x0},{y0}..{x1},{y1}"
    );
    let bad = go(
        &mut docs(),
        &format!(r#"{{"command":"outline_extract","path":"{path}","seed":[100,150]}}"#),
    );
    assert!(
        bad.is_err_and(|e| e.contains("seed pixel")),
        "a seed on the background is named"
    );
}

#[test]
fn crop_erase_and_add_are_applied_and_reported() {
    let path = picture("fix", false);
    let reply = go(&mut docs(), &format!(r#"{{"command":"outline_extract","path":"{path}","crop":[0,0,219,159],"erase":[[110,0,219,159]],"add":[[10,140,19,149]]}}"#)).unwrap_or(Value::Null);
    let [x0, _, x1, _] = bounds(&reply);
    assert!(
        near(x0, 50.0, 3.0) && near(x1, 110.0, 3.0),
        "erased the right half: {x0}..{x1}"
    );
    assert_eq!(
        reply
            .get("erase")
            .and_then(Value::as_array)
            .map(<[Value]>::len),
        Some(1),
        "the erase box is reported"
    );
    assert!(
        reply.get("crop").and_then(Value::as_array).is_some(),
        "the crop is reported"
    );
    assert_eq!(
        reply
            .get("add")
            .and_then(Value::as_array)
            .map(<[Value]>::len),
        Some(1)
    );
}

#[test]
fn an_empty_picture_and_a_bad_box_are_errors_that_say_why() {
    let rgb = vec![200_u8; 40 * 40 * 3];
    let path = common::unique_temp_dir().join(format!("genos-sil-{}-flat.png", std::process::id()));
    std::fs::write(&path, genos_meshkernel::raster::png(&rgb, 40, 40)).ok();
    let flat = go(
        &mut docs(),
        &format!(
            r#"{{"command":"outline_extract","path":"{}"}}"#,
            path.to_string_lossy()
        ),
    );
    assert!(flat.is_err_and(|e| e.contains("threshold")));
    let bad = go(
        &mut docs(),
        &format!(
            r#"{{"command":"outline_extract","path":"{}","erase":[[1,2,3]]}}"#,
            path.to_string_lossy()
        ),
    );
    assert!(bad.is_err_and(|e| e.contains("erase box")));
}

/// One numeric field of a reply.
fn num(reply: &Value, key: &str) -> f64 {
    reply.get(key).and_then(Value::as_f64).unwrap_or(f64::NAN)
}

/// The last reply of a command list.
fn last(reply: &Value) -> Value {
    reply
        .get("replies")
        .and_then(Value::as_array)
        .and_then(|r| r.last().cloned())
        .unwrap_or_else(|| reply.clone())
}

#[test]
fn a_stored_outline_is_reused_by_outline_deviation_and_survives_a_save() {
    let path = picture("stored", false);
    let mut d = docs();
    let region = format!(
        r#"{{"command":"region_set","name":"f","center":[0,0,0],"radius":0.8,"reference":"{path}"}}"#
    );
    go(&mut d, &region).unwrap_or_else(|e| panic!("{e}"));
    // ignore is kept only with store.
    assert!(go(
        &mut d,
        r#"{"command":"outline_extract","region":"f","ignore":[[-1,-1,1,-0.5]]}"#
    )
    .is_err());
    let got = go(&mut d, r#"{"command":"outline_extract","region":"f","store":true,"crop":[0,0,219,159],"erase":[[0,0,40,40]],"ignore":[[-1,-1,1,-0.3]]}"#).unwrap_or(Value::Null);
    assert_eq!(
        got.get("stored").and_then(Value::as_str),
        Some("f"),
        "{got:?}"
    );
    let points = got.get("points").cloned().unwrap_or(Value::Null);
    // The same outline and ignore given by hand and taken from the region measure the same.
    let given = format!(
        r#"[{{"command":"select","by":"all"}},{{"command":"outline_deviation","region":"f","outline":{},"ignore":[[-1,-1,1,-0.3]]}}]"#,
        genos_json::encode(&points)
    );
    let given = last(&go(&mut d, &given).unwrap_or_else(|e| panic!("{e}")));
    let reused = last(
        &go(
            &mut d,
            r#"[{"command":"select","by":"all"},{"command":"outline_deviation","region":"f"}]"#,
        )
        .unwrap_or_else(|e| panic!("{e}")),
    );
    assert!(num(&given, "p95").is_finite(), "{given:?}");
    assert!(
        near(num(&reused, "p95"), num(&given, "p95"), 1e-9)
            && near(num(&reused, "max"), num(&given, "max"), 1e-9),
        "{given:?} vs {reused:?}"
    );
    // The region keeps points, settings and ignore through a save and a load.
    let file =
        common::unique_temp_dir().join(format!("genos-sil-{}-stored.json", std::process::id()));
    let file = file.to_string_lossy().into_owned();
    go(&mut d, &format!(r#"{{"command":"save","path":"{file}"}}"#))
        .unwrap_or_else(|e| panic!("{e}"));
    let mut fresh = docs();
    go(
        &mut fresh,
        &format!(r#"{{"command":"load","path":"{file}"}}"#),
    )
    .unwrap_or_else(|e| panic!("{e}"));
    let again = last(
        &go(
            &mut fresh,
            r#"[{"command":"select","by":"all"},{"command":"outline_deviation","region":"f"}]"#,
        )
        .unwrap_or_else(|e| panic!("{e}")),
    );
    assert!(
        near(num(&again, "p95"), num(&given, "p95"), 1e-9),
        "{again:?}"
    );
    let saved = parse(&std::fs::read_to_string(&file).unwrap_or_default()).unwrap_or(Value::Null);
    let outline = saved
        .get("mesh")
        .and_then(|m| m.get("regions"))
        .and_then(Value::as_array)
        .and_then(|r| r.first())
        .and_then(|r| r.get("outline"))
        .cloned()
        .unwrap_or(Value::Null);
    let extract = outline.get("extract").cloned().unwrap_or(Value::Null);
    assert_eq!(
        extract
            .get("crop")
            .and_then(Value::as_array)
            .map(<[Value]>::len),
        Some(4),
        "{outline:?}"
    );
    assert_eq!(
        extract
            .get("erase")
            .and_then(Value::as_array)
            .map(<[Value]>::len),
        Some(1)
    );
    assert_eq!(
        outline
            .get("ignore")
            .and_then(Value::as_array)
            .map(<[Value]>::len),
        Some(1)
    );
}
