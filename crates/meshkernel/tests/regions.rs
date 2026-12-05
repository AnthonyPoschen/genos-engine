//! Regions: an inventory of reference details ticked off and saved with the
//! document, and `focus` rendering a region beside its reference crop.

mod common;

use genos_json::{parse, Value};
use genos_meshkernel::document::Documents;
use genos_meshkernel::primitives;

fn go(docs: &mut Documents, name: &str, text: &str) -> Result<Value, String> {
    docs.execute(name, "agent", &parse(text).unwrap_or(Value::Null), None)
}

fn sphere() -> Documents {
    let mut docs = Documents::new();
    docs.open("s", primitives::uv_sphere(0.5, 24, 16).unwrap_or_default())
        .ok();
    docs
}

fn dir(name: &str) -> std::path::PathBuf {
    let d = common::unique_temp_dir().join(format!("genos-regions-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&d).ok();
    d
}

#[test]
fn an_inventory_is_ticked_off_and_saved() {
    let mut docs = sphere();
    let set = r#"{"command":"region_set","name":"hatch","center":[0,0,0.5],"radius":0.2,"details":["rivets","seam","bevel"]}"#;
    let list = go(&mut docs, "s", set).unwrap_or(Value::Null);
    assert_eq!(list.get("todo").and_then(Value::as_u64), Some(3));
    let tick = r#"{"command":"region_tick","name":"hatch","detail":"seam","status":"reads","note":"even width"}"#;
    let list = go(&mut docs, "s", tick).unwrap_or(Value::Null);
    assert_eq!(list.get("reads").and_then(Value::as_u64), Some(1));
    assert!(go(
        &mut docs,
        "s",
        r#"{"command":"region_tick","name":"hatch","detail":"bolt","status":"reads"}"#
    )
    .is_err());
    assert!(go(
        &mut docs,
        "s",
        r#"{"command":"region_tick","name":"hatch","detail":"seam","status":"fine"}"#
    )
    .is_err());
    let path = dir("save").join("s.json");
    let save = format!(r#"{{"command":"save","path":"{}"}}"#, path.display());
    assert!(go(&mut docs, "s", &save).is_ok());
    let mut other = Documents::new();
    other.open("t", genos_meshkernel::Mesh::new()).ok();
    let load = format!(r#"{{"command":"load","path":"{}"}}"#, path.display());
    assert!(go(&mut other, "t", &load).is_ok());
    let back = go(
        &mut other,
        "t",
        r#"{"command":"region_list","name":"hatch"}"#,
    )
    .unwrap_or(Value::Null);
    assert_eq!(back.get("reads").and_then(Value::as_u64), Some(1));
    assert_eq!(back.get("todo").and_then(Value::as_u64), Some(2));
}

#[test]
fn focus_draws_the_region_beside_the_reference_crop() {
    let mut docs = sphere();
    let d = dir("focus");
    let red: Vec<u8> = [200_u8, 20, 20].repeat(16 * 16);
    let reference = d.join("ref.png");
    std::fs::write(&reference, genos_meshkernel::raster::png(&red, 16, 16)).ok();
    let set = format!(
        r#"{{"command":"region_set","name":"front","center":[0,0,0.5],"radius":0.2,"reference":"{}","crop":[0.25,0.25,0.75,0.75],"details":["dome"]}}"#,
        reference.display()
    );
    assert!(go(&mut docs, "s", &set).is_ok());
    let out = d.join("focus.png");
    let focus = format!(
        r#"{{"command":"focus","region":"front","size":64,"png":"{}"}}"#,
        out.display()
    );
    let reply = go(&mut docs, "s", &focus).unwrap_or(Value::Null);
    assert_eq!(
        reply
            .get("checklist")
            .and_then(|c| c.get("todo"))
            .and_then(Value::as_u64),
        Some(1)
    );
    let image = genos_load::decode_image(&std::fs::read(&out).unwrap_or_default());
    let Ok(image) = image else {
        return assert!(image.is_ok(), "focus wrote no image");
    };
    assert_eq!((image.width, image.height), (128, 64));
    assert_eq!(
        image.pixel(96, 32).map(|p| [p[0], p[1], p[2]]),
        Some([200, 20, 20]),
        "the crop is on the right"
    );
    let left = image.pixel(32, 32).unwrap_or([0; 4]);
    assert!(
        left[0] > 60 && left[0].abs_diff(left[2]) < 30,
        "the region is drawn on the left: {left:?}"
    );
}
