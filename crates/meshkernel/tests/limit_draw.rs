//! `render_view` with `limits`: the joint-limit debug draw over the offline render.

use genos_json::{parse, Value};
use genos_meshkernel::document::Documents;
use genos_meshkernel::{primitives, Mesh};

fn json(text: &str) -> Value {
    parse(text).unwrap_or(Value::Null)
}

fn rigged_box() -> Mesh {
    let mut mesh = primitives::cuboid([2.0, 2.0, 2.0]).unwrap_or_default();
    mesh.add_bone("hip", None, [0.0, -1.0, 0.0], Some([0.0, 0.0, 0.0])).ok();
    mesh.add_bone("spine", Some("hip"), [0.0, 0.0, 0.0], Some([0.0, 1.0, 0.0])).ok();
    mesh.auto_weights(&[], 2).ok();
    mesh
}

/// A skeleton of the box's bones; the spine bends -30 to 45 forward, 20 each side, twists 40 each way.
const SKELETON: &str = r#"{"format":"genos-skeleton","version":1,"bones":[{"name":"hip","position":[0,-1,0],"tail":[0,0,0]},{"name":"spine","parent":"hip","position":[0,0,0],"tail":[0,1,0],"limit":{"shape":"cone","flex":[-30,45],"side":[-20,20],"twist":[-40,40]}}]}"#;

/// Pixels of `png` that `colour` says yes to.
fn count(png: &std::path::Path, colour: impl Fn([u8; 3]) -> bool) -> usize {
    let bytes = std::fs::read(png).unwrap_or_default();
    let Ok(image) = genos_load::decode_image(&bytes) else { return 0 };
    let mut n = 0;
    for y in 0..image.height {
        for x in 0..image.width {
            if image.pixel(x, y).is_some_and(|[r, g, b, _]| colour([r, g, b])) {
                n += 1;
            }
        }
    }
    n
}

#[test]
fn render_view_draws_the_limit_cone_and_marks_a_pose_past_it() {
    let dir = std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
    let skeleton = dir.join("limit_draw_box.skeleton");
    assert!(std::fs::write(&skeleton, SKELETON).is_ok(), "write the skeleton");
    let mut docs = Documents::new();
    docs.open("box", rigged_box()).ok();
    let bend = r#"{"command":"set_clip","name":"bend","duration":1,"tracks":[{"bone":"spine","keys":[{"time":0,"rotation":[0,0,0]},{"time":1,"rotation":[0,0,90]}]}]}"#;
    assert!(docs.execute("box", "agent", &json(bend), None).is_ok());
    let mut render = |name: &str, extra: &str| {
        let png = dir.join(name);
        let text = format!(r#"{{"command":"render_view","yaw":0.6,"pitch":-0.3,"center":[0,0,0],"extent":2,"size":160,"png":"{}"{extra}}}"#, png.display());
        (png, docs.execute("box", "agent", &json(&text), None))
    };
    // Full strength in front of the skin, half over the clay behind it.
    let cyan = |[r, g, b]: [u8; 3]| g > 100 && b > 100 && i32::from(g.min(b)) > i32::from(r) + 60;
    let red = |[r, g, b]: [u8; 3]| r > 150 && i32::from(r) > i32::from(g.max(b)) + 90 && (i32::from(g) - i32::from(b)).abs() < 40;
    let (plain, reply) = render("limits_none.png", "");
    assert!(reply.is_ok(), "{reply:?}");
    let with = format!(r#","limits":["spine"],"skeleton":"{}""#, skeleton.display());
    let (rest, reply) = render("limits_rest.png", &with);
    assert!(reply.is_ok(), "{reply:?}");
    let reply = reply.unwrap_or(Value::Null);
    let first = reply.get("limits").and_then(Value::as_array).and_then(|l| l.first()).cloned().unwrap_or(Value::Null);
    assert_eq!(first.get("past").and_then(Value::as_bool), Some(false), "{reply:?}");
    assert!(reply.get("limit_pixels").and_then(Value::as_u64).unwrap_or(0) > 100, "{reply:?}");
    assert_eq!(count(&plain, cyan), 0, "no limit colour without limits");
    assert!(count(&rest, cyan) > 40, "the rim and spokes are drawn: {}", count(&rest, cyan));

    // The clip turns the spine 90 degrees to the side, past its 20 degrees.
    let (posed, reply) = render("limits_past.png", &format!(r#"{with},"clip":"bend","time":0.99"#));
    assert!(reply.is_ok(), "{reply:?}");
    let reply = reply.unwrap_or(Value::Null);
    let first = reply.get("limits").and_then(Value::as_array).and_then(|l| l.first()).cloned().unwrap_or(Value::Null);
    assert_eq!(first.get("past").and_then(Value::as_bool), Some(true), "{reply:?}");
    let excess = first.get("excess").and_then(Value::as_f64).unwrap_or(0.0);
    assert!((excess - 69.1).abs() < 1.5, "excess {excess}");
    // The bone line is white at rest and red past the range (a stray mixed pixel aside).
    let (now, before) = (count(&posed, red), count(&rest, red));
    assert!(now > before + 20, "the bone past its limit is red: {now} red pixels, {before} at rest");

    // A bone with no limit, and a missing skeleton, are refused by name.
    let (_, refused) = render("limits_bad.png", &format!(r#","limits":["hip"],"skeleton":"{}""#, skeleton.display()));
    assert!(refused.is_err_and(|e| e.contains("hip")));
    let (_, refused) = render("limits_bad.png", r#","limits":["spine"]"#);
    assert!(refused.is_err_and(|e| e.contains("skeleton")));
}
