#![allow(clippy::panic, reason = "a fixture that cannot be built has nothing to assert")]
//! `lid_open` slides an eye opening's rim over its ball to the asked size and
//! keeps every rim vertex on the ball; bad asks are refused and change nothing.

use genos_json::{parse, Value};
use genos_meshkernel::document::Documents;
use genos_meshkernel::{primitives, Mesh};

const BALL: f64 = 0.012;

/// A 60 mm skin sheet over a 12 mm-radius ball (wrapping it 1.5 mm off, as
/// lids do, then flat), with a small round hole over the ball's front.
fn eye() -> Mesh {
    let mut skin = primitives::grid(0.06, 0.06, 30, 30).unwrap_or_else(|e| panic!("{e}"));
    for p in skin.model.vertices.values_mut() {
        // Lid skin wraps the ball 1.5 mm off it, then runs flat beyond.
        let r = p[0].hypot(p[2]).min(0.0125);
        *p = [p[0], p[2], ((BALL + 0.0015) * (BALL + 0.0015) - r * r).sqrt()];
    }
    let hole: Vec<u64> = skin
        .model
        .faces
        .iter()
        .filter(|(_, c)| {
            let n = c.len().max(1);
            let (sx, sy) = c.iter().fold((0.0, 0.0), |(x, y), v| (x + skin.model.vertices[v][0], y + skin.model.vertices[v][1]));
            let k = f64::from(u32::try_from(n).unwrap_or(1));
            (sx / k).hypot(sy / k) < 0.004
        })
        .map(|(f, _)| *f)
        .collect();
    if let Err(e) = skin.delete_faces(&hole) {
        panic!("{e}");
    }
    let ball = primitives::uv_sphere(BALL, 24, 12).unwrap_or_else(|e| panic!("{e}"));
    let before: std::collections::BTreeSet<u64> = skin.model.vertices.keys().copied().collect();
    skin.append(&ball);
    let ball_ids: Vec<u64> = skin.model.vertices.keys().copied().filter(|v| !before.contains(v)).collect();
    if let Err(e) = skin.add_part("ball", None, &ball_ids, &[]) {
        panic!("{e}");
    }
    skin
}

fn go(docs: &mut Documents, text: &str) -> Result<Value, String> {
    docs.execute("e", "agent", &parse(text).unwrap_or(Value::Null), None).map(|v| v.get("reply").cloned().unwrap_or(v))
}

const RIM: &str = r#"{"command":"select","by":"sphere","center":[0,0,0.013],"radius":0.008}"#;

fn num(v: &Value, key: &str) -> f64 {
    v.get(key).and_then(Value::as_f64).unwrap_or(f64::NAN)
}

#[test]
fn the_rim_opens_to_the_asked_size_and_stays_on_the_ball() {
    let mut docs = Documents::new();
    docs.open("e", eye()).ok();
    let reply = go(&mut docs, &format!(r#"[{RIM},{{"command":"lid_open","ball":"ball","width":0.018,"height":0.007}}]"#)).unwrap_or_else(|e| panic!("{e}"));
    let last = reply.get("replies").and_then(Value::as_array).and_then(|r| r.last()).cloned().unwrap_or(Value::Null);
    assert!((num(&last, "width") - 0.018).abs() < 0.0005, "{last:?}");
    assert!((num(&last, "height") - 0.007).abs() < 0.0005, "{last:?}");
    assert!(num(&last, "off_ball") < 1e-9, "{last:?}");
    assert!(num(&last, "skin_moved") > 0.0, "the skin round the rim follows: {last:?}");
    let mesh = docs.value("e").unwrap_or_else(|e| panic!("{e}"));
    let ball = mesh.part_vertices("ball", false).unwrap_or_default();
    let inside = mesh.model.vertices.iter().filter(|(v, p)| !ball.contains(v) && (p[0] * p[0] + p[1] * p[1] + p[2] * p[2]).sqrt() < BALL - 1e-6).count();
    assert_eq!(inside, 0, "no skin vertex went inside the ball");
}

#[test]
fn bad_asks_are_refused_and_change_nothing() {
    let mut docs = Documents::new();
    docs.open("e", eye()).ok();
    for (lid, says) in [
        (r#"{"command":"lid_open","ball":"nope","width":0.018,"height":0.007}"#, "not a part"),
        (r#"{"command":"lid_open","ball":"ball","width":0.06,"height":0.007}"#, "cannot sit round a ball"),
        (r#"{"command":"lid_open","ball":"ball","width":0.02,"height":0.03}"#, "cannot sit round a ball"),
        (r#"{"command":"lid_open","ball":"ball","width":0.018}"#, "needs width and height"),
        (r#"{"command":"lid_open","ball":"ball","width":0.018,"height":0.007,"corner":1.5}"#, "corner is 0"),
    ] {
        let err = go(&mut docs, &format!("[{RIM},{lid}]")).err().unwrap_or_default();
        assert!(err.contains(says), "{lid}: {err}");
    }
    let none = go(&mut docs, r#"[{"command":"select","by":"sphere","center":[0.02,0.02,0.013],"radius":0.002},{"command":"lid_open","ball":"ball","width":0.018,"height":0.007}]"#).err().unwrap_or_default();
    assert!(none.contains("no selected vertices lie on an open boundary"), "{none}");
    let both = go(&mut docs, r#"[{"command":"select","by":"sphere","center":[0,0,0],"radius":1},{"command":"lid_open","ball":"ball","width":0.018,"height":0.007}]"#).err().unwrap_or_default();
    assert!(both.contains("more than one open loop") || both.contains("not one closed loop"), "{both}");
    assert_eq!(docs.revision("e"), Ok(1), "a refused lid_open changes nothing");
}

#[test]
fn a_fissure_wider_than_the_ball_puts_its_corners_on_the_skin_beyond_it() {
    // 28 mm corner to corner round a 24 mm ball, as on a real eye.
    let mut docs = Documents::new();
    docs.open("e", eye()).ok();
    let reply = go(&mut docs, &format!(r#"[{RIM},{{"command":"lid_open","ball":"ball","width":0.028,"height":0.01}}]"#)).unwrap_or_else(|e| panic!("{e}"));
    let last = reply.get("replies").and_then(Value::as_array).and_then(|r| r.last()).cloned().unwrap_or(Value::Null);
    assert!((num(&last, "width") - 0.028).abs() < 0.0005, "{last:?}");
    assert!(num(&last, "corners_off_ball") >= 2.0, "the corners lie past the ball: {last:?}");
    assert!(num(&last, "deepest_inside") < 1e-9, "no rim vertex inside the ball: {last:?}");
    assert!(num(&last, "off_ball") < 1e-9, "the rest of the rim sits on the ball: {last:?}");
}

/// The 4 mm ripple maximum over the skin after ringing the hole and opening
/// it, with the opening and the ball left out.
fn ringed_ripple(width: f64, height: f64) -> f64 {
    let mut docs = Documents::new();
    docs.open("e", eye()).ok();
    let text = format!(
        r#"[{{"command":"select_mode","mode":"vertex"}},{RIM_ONLY},{{"command":"rim_rings","rings":3,"width":0.003}},{{"command":"lid_open","ball":"ball","width":{width},"height":{height},"falloff":0.008}},{{"command":"select","by":"sphere","center":[0,0,0.013],"radius":0.02}},{{"command":"select","by":"part","name":"ball","op":"subtract"}},{{"command":"ripple_report","scales":[0.004],"exclude_openings":true,"exclude_parts":["ball"]}}]"#
    );
    let reply = go(&mut docs, &text).unwrap_or_else(|e| panic!("{e}"));
    let last = reply.get("replies").and_then(Value::as_array).and_then(|r| r.last()).cloned().unwrap_or(Value::Null);
    if std::env::var("LID_DEBUG").is_ok() {
        let lid = reply.get("replies").and_then(Value::as_array).and_then(|r| r.get(3)).cloned().unwrap_or(Value::Null);
        println!("lid {}", genos_json::encode(&lid).chars().filter(|_| true).collect::<String>().split("\"rim\"").nth(1).unwrap_or(""));
        println!("ripple {}", genos_json::encode(&last));
        let mesh = docs.value("e").unwrap_or_else(|e| panic!("{e}"));
        if let Some(w) = last.get("worst").and_then(Value::as_array) {
            for item in w.iter().take(5) {
                let v = item.get("vertex").and_then(Value::as_u64).unwrap_or(0);
                println!("worst {v} at {:?}", mesh.model.vertices.get(&v));
            }
        }
    }
    last.get("scales").and_then(Value::as_array).and_then(|s| s.first()).and_then(|s| s.get("max_deg")).and_then(Value::as_f64).unwrap_or(f64::NAN)
}

const RIM_ONLY: &str = r#"{"command":"select","by":"boundary"},{"command":"select","by":"sphere","center":[0,0,0.013],"radius":0.008,"op":"intersect"}"#;

#[test]
fn a_ringed_eye_opens_without_a_ripple_spike() {
    let before = {
        let mut docs = Documents::new();
        docs.open("e", eye()).ok();
        let reply = go(&mut docs, r#"[{"command":"select","by":"sphere","center":[0,0,0.013],"radius":0.02},{"command":"select","by":"part","name":"ball","op":"subtract"},{"command":"ripple_report","scales":[0.004],"exclude_openings":true,"exclude_parts":["ball"]}]"#).unwrap_or_else(|e| panic!("{e}"));
        let last = reply.get("replies").and_then(Value::as_array).and_then(|r| r.last()).cloned().unwrap_or(Value::Null);
        last.get("scales").and_then(Value::as_array).and_then(|s| s.first()).and_then(|s| s.get("max_deg")).and_then(Value::as_f64).unwrap_or(f64::NAN)
    };
    let after = ringed_ripple(0.022, 0.009);
    println!("4 mm ripple max: before {before:.1}, after {after:.1}");
    assert!(after < before + 25.0 && after < 60.0, "a ripple spike: {before:.1} -> {after:.1}");
}
