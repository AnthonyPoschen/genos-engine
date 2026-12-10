//! Clip keyframes and sampling over a rig, through the same skinning as the pose check.

use genos_json::{parse, Value};
use genos_meshkernel::document::{starting_mesh, Documents};
use genos_meshkernel::{primitives, Key, Mesh, Track};

fn json(text: &str) -> Value {
    parse(text).unwrap_or(Value::Null)
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}

fn rigged_box() -> Mesh {
    let mut mesh = primitives::cuboid([2.0, 2.0, 2.0]).unwrap_or_default();
    mesh.add_bone("hip", None, [0.0, -1.0, 0.0], Some([0.0, 0.0, 0.0]))
        .ok();
    mesh.add_bone("spine", Some("hip"), [0.0, 0.0, 0.0], Some([0.0, 1.0, 0.0]))
        .ok();
    mesh.auto_weights(&[], 2).ok();
    mesh
}

#[test]
fn a_clip_samples_a_midpoint_rotation_and_moves_skinned_vertices() {
    let mut mesh = rigged_box();
    let rest = mesh.model.vertices.clone();
    mesh.set_clip(
        "wave",
        1.0,
        vec![Track {
            bone: "spine".into(),
            keys: vec![
                Key {
                    time: 0.0,
                    rotation: [0.0, 0.0, 0.0],
                    offset: [0.0; 3],
                },
                Key {
                    time: 1.0,
                    rotation: [0.0, 0.0, 90.0],
                    offset: [0.0; 3],
                },
            ],
        }],
    )
    .ok();
    let mid = mesh.sample_clip("wave", 0.5, false).unwrap_or_default();
    let end = mesh.sample_clip("wave", 1.0, false).unwrap_or_default();
    // Mid should not be rest: some vertex off the axis moved.
    let moved = mid.vertices.iter().any(|(id, p)| {
        rest.get(id)
            .is_some_and(|q| (p[0] - q[0]).abs() > 1e-6 || (p[2] - q[2]).abs() > 1e-6)
    });
    assert!(
        moved,
        "a 45 degree sample should move vertices off the y axis"
    );
    let mid_spine = mid.bones.get("spine").map(|b| b.position);
    let end_spine = end.bones.get("spine").map(|b| b.position);
    // The spine head sits at the rest pivot, so it stays put; the tail swings.
    let mid_tail = mid
        .bones
        .get("spine")
        .and_then(|b| b.tail)
        .unwrap_or([0.0; 3]);
    let end_tail = end
        .bones
        .get("spine")
        .and_then(|b| b.tail)
        .unwrap_or([0.0; 3]);
    assert!(close(mid_spine.unwrap_or([0.0; 3])[0], 0.0));
    assert!(
        end_tail[0].abs() > mid_tail[0].abs() || end_tail[2].abs() > 0.5,
        "90 deg moves the tail farther than 45 deg {mid_tail:?} {end_tail:?}"
    );
    let _ = end_spine;
}

#[test]
fn sampling_holds_the_last_key_and_looping_wraps_to_the_start() {
    let mut mesh = rigged_box();
    mesh.set_clip(
        "wave",
        1.0,
        vec![Track {
            bone: "spine".into(),
            keys: vec![
                Key {
                    time: 0.0,
                    rotation: [0.0, 0.0, 0.0],
                    offset: [0.0; 3],
                },
                Key {
                    time: 1.0,
                    rotation: [0.0, 0.0, 90.0],
                    offset: [0.0; 3],
                },
            ],
        }],
    )
    .ok();
    let at_end = mesh.sample_clip("wave", 1.0, false).unwrap_or_default();
    let past = mesh.sample_clip("wave", 4.0, false).unwrap_or_default();
    let wrapped = mesh.sample_clip("wave", 2.0, true).unwrap_or_default();
    let start = mesh.sample_clip("wave", 0.0, false).unwrap_or_default();
    assert_eq!(
        at_end.bones.get("spine").and_then(|b| b.tail),
        past.bones.get("spine").and_then(|b| b.tail)
    );
    assert_eq!(
        wrapped.bones.get("spine").and_then(|b| b.tail),
        start.bones.get("spine").and_then(|b| b.tail)
    );
}

#[test]
fn a_bad_clip_is_refused_and_nothing_changes() {
    let mut mesh = rigged_box();
    let before = mesh.clone();
    assert!(mesh.set_clip("", 1.0, vec![]).is_err());
    assert!(mesh
        .set_clip(
            "wave",
            1.0,
            vec![Track {
                bone: "missing".into(),
                keys: vec![Key {
                    time: 0.0,
                    rotation: [0.0; 3],
                    offset: [0.0; 3],
                }]
            }],
        )
        .is_err());
    assert!(mesh
        .set_clip(
            "wave",
            1.0,
            vec![Track {
                bone: "spine".into(),
                keys: vec![
                    Key {
                        time: 0.5,
                        rotation: [0.0; 3],
                        offset: [0.0; 3],
                    },
                    Key {
                        time: 0.25,
                        rotation: [0.0; 3],
                        offset: [0.0; 3],
                    }
                ],
            }],
        )
        .is_err());
    assert!(mesh.sample_clip("wave", 0.0, false).is_err());
    assert_eq!(mesh, before);
}

#[test]
fn a_document_clip_is_undone_and_a_sample_does_not_move_the_revision() {
    let mut docs = Documents::new();
    let mesh = starting_mesh(&json(r#"{"primitive":{"kind":"cuboid","size":[2,2,2]}}"#))
        .unwrap_or_default();
    docs.open("box", mesh).ok();
    let build = r#"[
        {"command":"add_bone","name":"hip","position":[0,-1,0],"tail":[0,0,0]},
        {"command":"add_bone","name":"spine","parent":"hip","position":[0,0,0],"tail":[0,1,0]},
        {"command":"auto_weights","count":2},
        {"command":"set_clip","name":"wave","duration":1,"tracks":[{"bone":"spine","keys":[{"time":0,"rotation":[0,0,0]},{"time":1,"rotation":[0,0,90]}]}]}
    ]"#;
    assert!(docs.execute("box", "agent", &json(build), None).is_ok());
    let at = docs.revision("box").unwrap_or(0);
    let sample = docs
        .execute(
            "box",
            "agent",
            &json(r#"{"command":"sample_clip","name":"wave","time":0.5}"#),
            None,
        )
        .unwrap_or(Value::Null);
    assert_eq!(docs.revision("box"), Ok(at), "sample is a read");
    let verts = sample
        .get("vertices")
        .and_then(Value::as_array)
        .map_or(0, <[Value]>::len);
    assert!(verts >= 8, "{sample:?}");
    let listed = docs
        .execute("box", "agent", &json(r#"{"command":"clips"}"#), None)
        .unwrap_or(Value::Null);
    assert_eq!(docs.revision("box"), Ok(at));
    assert!(
        listed
            .get("clips")
            .and_then(Value::as_array)
            .is_some_and(|c| c
                .iter()
                .any(|clip| clip.get("name").and_then(Value::as_str) == Some("wave"))),
        "{listed:?}"
    );
    assert!(docs.undo("box", "agent").is_ok());
    assert!(docs
        .execute(
            "box",
            "agent",
            &json(r#"{"command":"sample_clip","name":"wave","time":0}"#),
            None
        )
        .is_err());
}

/// The colour of `png` at pixel (`x`, `y`).
fn pixel(png: &std::path::Path, x: u32, y: u32) -> [u8; 3] {
    let bytes = std::fs::read(png).unwrap_or_default();
    genos_load::decode_image(&bytes).ok().and_then(|image| image.pixel(x, y)).map_or([0, 0, 0], |[r, g, b, _]| [r, g, b])
}

#[test]
fn render_view_draws_the_bones_posed_by_the_clip_through_the_skin() {
    let mut docs = Documents::new();
    docs.open("box", rigged_box()).ok();
    let wave = r#"{"command":"set_clip","name":"wave","duration":1,"tracks":[{"bone":"spine","keys":[{"time":0,"rotation":[0,0,0]},{"time":1,"rotation":[0,0,90]}]}]}"#;
    assert!(docs.execute("box", "agent", &json(wave), None).is_ok());
    let dir = std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
    let (rest, posed) = (dir.join("bones_rest.png"), dir.join("bones_posed.png"));
    let mut render = |png: &std::path::Path, extra: &str| {
        let text = format!(r#"{{"command":"render_view","yaw":0,"center":[0,0,0],"extent":2,"size":128,"png":"{}","bones":true{extra}}}"#, png.display());
        docs.execute("box", "agent", &json(&text), None).unwrap_or(Value::Null)
    };
    let reply = render(&rest, "");
    assert_eq!(reply.get("bones").and_then(Value::as_u64), Some(2), "{reply:?}");
    render(&posed, r#","clip":"wave","time":0.99"#);
    // Half the image is 2 m, so 0.5 m is 16 pixels. The spine runs up from
    // the centre at rest, inside the box (drawn at half strength over the
    // clay); the clip turns it to point at -X (time 0.99: render_view loops, so time 1 is time 0).
    let yellowish = |c: [u8; 3]| c[0] > 180 && c[1] > 150 && c[2] < 150;
    assert!(yellowish(pixel(&rest, 64, 48)), "rest: the spine is drawn above the centre, through the box: {:?}", pixel(&rest, 64, 48));
    assert!(!yellowish(pixel(&rest, 48, 64)), "rest: nothing left of the centre");
    assert!(yellowish(pixel(&posed, 48, 64)), "posed: the spine points left: {:?}", pixel(&posed, 48, 64));
    let missing = format!(r#"{{"command":"render_view","png":"{}","bones":["tail"]}}"#, rest.display());
    assert!(docs.execute("box", "agent", &json(&missing), None).is_err_and(|e| e.contains("tail")));
}

#[test]
fn clips_survive_a_save_and_load() {
    let mut mesh = rigged_box();
    let keys = vec![
        Key::turn(0.0, [0.0, 0.0, 0.0]),
        Key::turn(0.4, [10.0, -20.0, 30.5]),
    ];
    assert!(mesh.set_clip("wave", 0.8, vec![Track { bone: "spine".into(), keys }]).is_ok());
    let loaded = Mesh::load_text(&mesh.save_text()).unwrap_or_default();
    assert_eq!(loaded.clips(), mesh.clips());
    let posed = |m: &Mesh| m.sample_clip("wave", 0.3, false).unwrap_or_default().vertices;
    assert_eq!(posed(&loaded), posed(&mesh));
}

#[test]
fn a_root_added_above_the_hip_carries_the_whole_rig_and_a_cycle_is_refused() {
    let mut mesh = rigged_box();
    assert!(mesh.add_bone("root", None, [0.0, -3.0, -3.0], Some([0.0, -3.0, -2.0])).is_ok());
    assert!(mesh.set_bone_parent("hip", Some("root")).is_ok());
    let err = mesh.set_bone_parent("root", Some("spine")).err().unwrap_or_default();
    assert!(err.contains("ancestor"), "{err}");
    assert!(mesh.set_bone_parent("ghost", None).is_err());
    let turn = vec![Track {
        bone: "root".into(),
        keys: vec![Key::turn(0.0, [0.0, 0.0, 0.0]), Key::turn(1.0, [90.0, 0.0, 0.0])],
    }];
    assert!(mesh.set_clip("lean", 1.0, turn).is_ok());
    let posed = mesh.sample_clip("lean", 1.0, false).map_or_else(|_| std::collections::BTreeMap::new(), |p| p.vertices);
    let moved = mesh.model.vertices.iter().filter(|(id, rest)| posed.get(id).is_some_and(|p| (0..3).map(|k| (p[k] - rest[k]).powi(2)).sum::<f64>() > 1e-6)).count();
    assert_eq!(moved, mesh.model.vertices.len(), "turning the root moves every vertex, spine's included");
    assert!(mesh.set_bone_parent("hip", None).is_ok(), "back to a root");
}

#[test]
fn move_bone_updates_the_rotation_pivot_for_sampled_poses() {
    let mut mesh = rigged_box();
    assert!(mesh.move_bone("ghost", [0.0, 0.0, 0.0], None).is_err());
    let turn = vec![Track {
        bone: "spine".into(),
        keys: vec![Key::turn(0.0, [0.0, 0.0, 0.0]), Key::turn(1.0, [90.0, 0.0, 0.0])],
    }];
    assert!(mesh.set_clip("nod", 1.0, turn).is_ok());
    let before = mesh.sample_clip("nod", 1.0, false).unwrap_or_default().vertices;
    assert!(mesh.move_bone("spine", [0.0, 1.0, 0.0], Some([0.0, 2.0, 0.0])).is_ok());
    let after = mesh.sample_clip("nod", 1.0, false).unwrap_or_default().vertices;
    assert_ne!(before, after, "moving the bone pivot shifts how rotated vertices swing");
}

#[test]
fn an_offset_key_moves_the_bone_and_its_child_after_the_turn_and_survives_a_save() {
    let mut mesh = rigged_box();
    let keys = vec![
        Key { time: 0.0, rotation: [0.0, 0.0, 0.0], offset: [0.0, 0.0, 0.0] },
        Key { time: 1.0, rotation: [0.0, 0.0, 90.0], offset: [0.0, -0.2, 0.4] },
    ];
    assert!(mesh.set_clip("bob", 1.0, vec![Track { bone: "hip".into(), keys }]).is_ok());
    let head = |p: &genos_meshcheck::skin::SkinPose, bone: &str| p.bones.get(bone).map_or([f64::NAN; 3], |b| b.position);
    let near = |a: [f64; 3], b: [f64; 3]| (0..3).all(|k| (a[k] - b[k]).abs() < 1e-9);
    let half = mesh.sample_clip("bob", 0.5, false).unwrap_or_default();
    assert!(near(head(&half, "hip"), [0.0, -1.1, 0.2]), "half way the hip's head moved half the offset: {:?}", head(&half, "hip"));
    let end = mesh.sample_clip("bob", 1.0, false).unwrap_or_default();
    // The spine's head is 1 m above the hip's: the hip turns 90 degrees about Z, then moves.
    assert!(near(head(&end, "spine"), [-1.0, -1.2, 0.4]), "the child turns about the hip's head, then moves with it: {:?}", head(&end, "spine"));
    let text = Mesh::load_text(&mesh.save_text()).unwrap_or_default();
    assert_eq!(text.clips(), mesh.clips(), "the text form keeps the offset");
    let binary = genos_meshkernel::binary::decode_mesh(&genos_meshkernel::binary::encode_mesh(&mesh)).unwrap_or_default();
    assert_eq!(binary.clips(), mesh.clips(), "the binary form keeps the offset");
    let palette = mesh.sample_clip_palette("bob", 1.0, false).unwrap_or_default();
    assert!(palette.bones.get("spine").is_some_and(|b| near(b.position, [-1.0, -1.2, 0.4])), "the GPU palette moves as the pose does");
}
