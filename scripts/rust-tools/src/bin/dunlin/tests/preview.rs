use super::super::{
    body::Body,
    motion::{Clip, Key, Track},
    preview::export,
    Result,
};
use serde_json::{json, Value};
use std::{collections::HashMap, fs};
fn example() -> Result<(Body, Clip)> {
    let mut body = Body::build()?;
    body.points = vec![
        [9000.; 3],
        [2000., 1000., 0.],
        [3000., 1000., 0.],
        [3000., 2000., 0.],
        [2000., 2000., 0.],
    ];
    body.faces = vec![[0, 1, 2], [1, 2, 3], [1, 3, 4]];
    body.parts = HashMap::from([("front".into(), vec![1, 2, 3, 4]), ("back".into(), vec![0])]);
    body.parents.clear();
    body.slots = vec![
        json!({"default":"worn","options":[{"name":"worn","parts":["front"]},{"name":"spare","parts":["back"]}]}),
    ];
    body.rig.bones = serde_json::from_value(json!([
        {"name":"base","parent":null,"position":[2,1,0],"tail":[3,1,0],"dqs_blend":0},
        {"name":"hinge","parent":"base","position":[3,1,0],"tail":[3,2,0],"dqs_blend":0}]))?;
    body.rig.weights = vec![vec![("base".into(), 1.)]; 5];
    body.rig.weights[2] = vec![("hinge".into(), 1.)];
    body.rig.weights[3] = vec![("base".into(), 0.25), ("hinge".into(), 0.75)];
    let tracks = [
        ("base", [0., 0., 90.], [0., 1., 0.]),
        ("hinge", [90., 0., 90.], [1., 0., 0.]),
    ]
    .map(|(bone, rotation, offset)| Track {
        bone: bone.into(),
        keys: vec![
            Key {
                time: 0.,
                rotation: [0.; 3],
                offset: None,
            },
            Key {
                time: 1.,
                rotation,
                offset: Some(offset),
            },
        ],
    });
    let clip = Clip {
        name: "fold".into(),
        duration: 2.,
        tracks: tracks.into(),
    };
    Ok((body, clip))
}
#[test]
fn portable_pose() -> Result<()> {
    let (mut body, clip) = example()?;
    let uv = [
        [[0., 0.], [0.5, 0.], [0., 0.5]],
        [[0.5, 0.], [1., 0.], [0.5, 0.5]],
        [[0.5, 0.5], [0., 1.], [0., 0.5]],
    ];
    let dir = tempfile::tempdir()?;
    for layer in ["albedo", "normal", "orm"] {
        let path = dir.path().join(format!("dunlin_{layer}.png"));
        let mut encoder = png::Encoder::new(fs::File::create(path)?, 16, 16);
        encoder.set_color(png::ColorType::Rgb);
        encoder.write_header()?.write_image_data(&[0; 768])?;
    }
    for rigged in [true, false] {
        if !rigged {
            body.rig.bones.clear();
        }
        export(&body, &uv, std::slice::from_ref(&clip), dir.path(), 16)?;
        let bytes = fs::read(dir.path().join("dunlin.glb"))?;
        let end = 20 + usize::try_from(u32::from_le_bytes(bytes[12..16].try_into()?))?;
        let tree: Value = serde_json::from_slice(&bytes[20..end])?;
        let prim = &tree["meshes"][0]["primitives"][0];
        let access = |i: &Value| -> Result<&Value> {
            Ok(&tree["accessors"][serde_json::from_value::<usize>(i.clone())?])
        };
        assert_eq!(access(&prim["indices"])?["count"], 6);
        assert_eq!(access(&prim["attributes"]["POSITION"])?["count"], 6);
        if !rigged {
            assert!(tree["skins"].is_null() && tree["animations"].is_null());
            continue;
        }
        assert_eq!(tree["skins"][0]["joints"], json!([2, 3]));
        let anim = &tree["animations"][0];
        assert_eq!(anim["name"], "fold");
        let data = |i: &Value| -> Result<&[u8]> {
            let view = &tree["bufferViews"]
                [serde_json::from_value::<usize>(access(i)?["bufferView"].clone())?];
            let start = end + 8 + serde_json::from_value::<usize>(view["byteOffset"].clone())?;
            Ok(&bytes[start..start + serde_json::from_value::<usize>(view["byteLength"].clone())?])
        };
        let floats = |i: &Value| -> Result<Vec<f32>> {
            Ok(data(i)?
                .as_chunks::<4>()
                .0
                .iter()
                .map(|b| f32::from_le_bytes(*b))
                .collect())
        };
        for sampler in anim["samplers"].as_array().ok_or("samplers")? {
            assert_eq!(floats(&sampler["input"])?.last(), Some(&2.));
        }
        let weights = floats(&prim["attributes"]["WEIGHTS_0"])?;
        let joints = data(&prim["attributes"]["JOINTS_0"])?;
        let positions = floats(&prim["attributes"]["POSITION"])?;
        let posed = pose(&tree, &floats)?;
        let mut seam = 0;
        for (i, p) in positions.as_chunks::<3>().0.iter().enumerate() {
            if (p[0] - 3.).abs() < 1e-6 && (p[1] - 2.).abs() < 1e-6 && p[2].abs() < 1e-6 {
                assert_eq!(&weights[i * 4..i * 4 + 4], &[0.25, 0.75, 0., 0.]);
                assert_eq!(&joints[i * 8..i * 8 + 4], &[0, 0, 1, 0]);
                let blended = super::super::math::add(
                    super::super::math::mul(posed[0], f64::from(weights[i * 4])),
                    super::super::math::mul(posed[1], f64::from(weights[i * 4 + 1])),
                );
                assert!(
                    super::super::math::len(super::super::math::sub(blended, [1.75, 3.75, 0.75]))
                        < 1e-6
                );
                seam += 1;
            }
        }
        assert_eq!(seam, 2);
    }
    Ok(())
}

use super::super::math::{add, cross, mul, Point};
fn pose(tree: &Value, read: &impl Fn(&Value) -> Result<Vec<f32>>) -> Result<[Point; 2]> {
    let anim = &tree["animations"][0];
    let mut turns = [[0.; 4]; 2];
    let mut translations = [[0.; 3]; 2];
    for channel in anim["channels"].as_array().ok_or("channels")? {
        let node = serde_json::from_value::<usize>(channel["target"]["node"].clone())? - 2;
        let index = serde_json::from_value::<usize>(channel["sampler"].clone())?;
        let values = read(&anim["samplers"][index]["output"])?;
        if channel["target"]["path"] == "rotation" {
            turns[node] = std::array::from_fn(|i| f64::from(values[values.len() - 4 + i]));
        } else {
            translations[node] = std::array::from_fn(|i| f64::from(values[values.len() - 3 + i]));
        }
    }
    let inverse = read(&tree["skins"][0]["inverseBindMatrices"])?;
    Ok([0, 1].map(|joint| {
        let offset = std::array::from_fn(|i| f64::from(inverse[16 * joint + 12 + i]));
        let mut pt = add([3., 2., 0.], offset);
        for node in (0..=joint).rev() {
            let [x, y, z, w] = turns[node];
            let axis = [x, y, z];
            let twice = mul(cross(axis, pt), 2.);
            pt = add(
                translations[node],
                add(pt, add(mul(twice, w), cross(axis, twice))),
            );
        }
        pt
    }))
}
