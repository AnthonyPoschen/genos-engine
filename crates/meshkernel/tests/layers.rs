//! Clothing slots, the layer-penetration check and the push-inside fix.

use genos_meshkernel::layers::{Poses, Slot};
use genos_meshkernel::primitives;
use genos_meshkernel::Mesh;

/// A shirt cube of side 2 inside a vest cuboid `vest` in size.
fn dressed(vest: [f64; 3]) -> Mesh {
    let mut mesh = primitives::cuboid([2.0, 2.0, 2.0]).unwrap_or_default();
    let shirt: Vec<u64> = mesh.model.vertices.keys().copied().collect();
    let outer = primitives::cuboid(vest).unwrap_or_default();
    let added = mesh.append(&outer);
    assert!(mesh.add_part("shirt", None, &shirt, &[]).is_ok());
    assert!(mesh
        .add_part("vest", None, &added.added_vertices, &[])
        .is_ok());
    let slot = |name: &str, order: u32, part: &str| Slot {
        name: name.into(),
        order,
        optional: false,
        options: vec![genos_meshkernel::layers::SlotOption::part(part)],
        active: Some(part.into()),
        none: None,
    };
    assert!(mesh.set_slot(slot("torso_inner", 1, "shirt")).is_ok());
    assert!(mesh.set_slot(slot("torso_outer", 3, "vest")).is_ok());
    mesh
}

#[test]
fn a_vest_that_covers_everything_hides_the_shirt_and_passes() {
    let mesh = dressed([2.2, 2.2, 2.2]);
    let found = mesh.layer_check(0.2).unwrap_or_default();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].vertices.len(), 0);
    assert_eq!(found[0].occluded_faces.len(), 6);
}

#[test]
fn a_band_covers_part_of_the_shirt_and_is_not_a_failure() {
    let mesh = dressed([2.2, 1.0, 2.2]);
    let found = mesh.layer_check(0.05).unwrap_or_default();
    assert!(
        found[0].vertices.is_empty(),
        "the shirt shows around the band"
    );
    assert_eq!(found[0].occluded_faces.len(), 0);
}

#[test]
fn a_shirt_poking_through_is_reported_then_pushed_inside() {
    let mut mesh = dressed([1.9, 1.9, 1.9]);
    let found = mesh.layer_check(0.2).unwrap_or_default();
    assert_eq!(found[0].vertices.len(), 8);
    assert!((found[0].max_depth - 0.05 * 3.0_f64.sqrt()).abs() < 1e-9);
    assert_eq!(mesh.push_inside("shirt", "vest", 0.2, 0.01).unwrap_or(0), 8);
    let after = mesh.layer_check(0.2).unwrap_or_default();
    assert_eq!(after[0].vertices.len(), 0);
    let corner = mesh
        .model
        .vertices
        .values()
        .take(8)
        .map(|p| p[0].abs())
        .fold(0.0, f64::max);
    assert!(
        (corner - (0.95 - 0.01 / 3.0_f64.sqrt())).abs() < 1e-9,
        "a gap of 0.01 under the vest"
    );
}

#[test]
fn swapping_needs_a_known_alternative() {
    let mut mesh = dressed([2.2, 2.2, 2.2]);
    assert!(mesh.set_active("torso_outer", "shirt").is_err());
    assert!(mesh.set_active("torso_outer", "vest").is_ok());
    assert_eq!(
        mesh.active_layers(),
        vec![(1, "shirt".to_owned()), (3, "vest".to_owned())]
    );
}

#[test]
fn without_a_rig_only_rest_is_checked() {
    let mesh = dressed([1.9, 1.9, 1.9]);
    let reports = mesh.layer_check_posed(0.2, Poses::All).unwrap_or_default();
    assert_eq!(reports[0].poses, 0);
    assert_eq!(reports[0].rest.vertices.len(), 8);
}

#[test]
fn a_shirt_clear_at_rest_pokes_through_mid_animation() {
    let mut mesh = dressed([2.2, 2.2, 2.2]);
    assert!(mesh
        .add_bone("root", None, [0.0, -1.5, 0.0], Some([0.0, 0.0, 0.0]))
        .is_ok());
    assert!(mesh
        .add_bone(
            "chest",
            Some("root"),
            [0.0, 0.0, 0.0],
            Some([0.0, 1.0, 0.0])
        )
        .is_ok());
    let shirt = mesh.part_vertices("shirt", false).unwrap_or_default();
    let vest = mesh.part_vertices("vest", false).unwrap_or_default();
    let (top, bottom): (Vec<u64>, Vec<u64>) =
        shirt.iter().partition(|v| mesh.model.vertices[*v][1] > 0.0);
    assert!(mesh.set_weights(&top, &[("chest".into(), 1.0)]).is_ok());
    assert!(mesh.set_weights(&bottom, &[("root".into(), 1.0)]).is_ok());
    assert!(mesh
        .set_weights(
            &vest.into_iter().collect::<Vec<_>>(),
            &[("root".into(), 1.0)]
        )
        .is_ok());
    let reports = mesh.layer_check_posed(0.5, Poses::All).unwrap_or_default();
    assert_eq!(reports.len(), 1);
    assert_eq!(reports[0].rest.vertices.len(), 0, "clear at rest");
    assert_eq!(
        reports[0].poses, 6,
        "the one parented bone, both ways about each axis"
    );
    let worst = reports[0].worst_pose.clone().unwrap_or_default();
    assert!(
        !worst.1.vertices.is_empty(),
        "turning the chest 30 degrees pushes the shirt through the vest"
    );
    assert!(worst.1.max_depth > 0.0);
    assert_eq!(
        reports,
        mesh.layer_check_posed(0.5, Poses::All).unwrap_or_default(),
        "deterministic"
    );
}

/// A shirt inside a vest, and a sleeve cube on a swinging arm bone that is
/// clear of the vest at rest (x 1.25 to 1.45, the vest's side at 1.1). The
/// arm is a root bone, so only clip frames pose it.
fn dressed_with_a_sleeve() -> Mesh {
    let mut mesh = dressed([2.2, 2.2, 2.2]);
    let mut sleeve = primitives::cuboid([0.2, 0.2, 0.2]).unwrap_or_default();
    for p in sleeve.model.vertices.values_mut() {
        p[0] += 1.35;
    }
    let added = mesh.append(&sleeve);
    let shirt = mesh.part_vertices("shirt", false).unwrap_or_default();
    let mut with_sleeve: Vec<u64> = shirt.into_iter().collect();
    with_sleeve.extend(added.added_vertices.iter().copied());
    assert!(mesh.remove_part("shirt").is_ok());
    assert!(mesh.add_part("shirt", None, &with_sleeve, &[]).is_ok());
    assert!(mesh.add_bone("root", None, [0.0, -1.5, 0.0], Some([0.0, 0.0, 0.0])).is_ok());
    assert!(mesh.add_bone("arm", None, [0.0, 2.0, 0.0], Some([1.35, 0.0, 0.0])).is_ok());
    let all: Vec<u64> = mesh.model.vertices.keys().copied().filter(|v| !added.added_vertices.contains(v)).collect();
    assert!(mesh.set_weights(&all, &[("root".into(), 1.0)]).is_ok());
    assert!(mesh.set_weights(&added.added_vertices, &[("arm".into(), 1.0)]).is_ok());
    mesh
}

#[test]
fn a_sleeve_clear_of_the_vest_at_rest_may_lie_against_it_in_a_clip() {
    use genos_meshkernel::{Key, Track};
    let mut mesh = dressed_with_a_sleeve();
    // The arm comes down 3.6 degrees: the sleeve's far side ends up 0.22 from
    // the vest's side, outside it, within the 0.5 reach.
    let keys = vec![
        Key::turn(0.0, [0.0, 0.0, 0.0]),
        Key::turn(1.0, [0.0, 0.0, -3.6]),
    ];
    assert!(mesh.set_clip("arms_down", 1.0, vec![Track { bone: "arm".into(), keys }]).is_ok());
    let down = mesh.sample_clip("arms_down", 1.0, false).unwrap_or_default();
    let unrestricted = mesh.penetration("shirt", "vest", 0.5, &down.vertices).unwrap_or_default();
    // The sleeve's far side looks back through the sleeve itself at the vest:
    // its own near side lies between, so even the unrestricted check clears it.
    assert_eq!(unrestricted.vertices, Vec::<u64>::new(), "the sleeve's own near side is between its far side and the vest");
    let reports = mesh.layer_check_posed(0.5, Poses::All).unwrap_or_default();
    assert_eq!(reports[0].rest.vertices.len(), 0);
    assert_eq!(reports[0].poses, 2, "the clip's two keys (a root bone gets no stress poses)");
    assert_eq!(reports[0].worst_pose, None, "the vest never covered the sleeve, so no pose counts it");
    assert_eq!(reports[0].worst_clip_frame, None);
}

/// A shirt whose top follows a chest bone, inside a vest on the root, and a
/// clip "twist" that turns the chest 40 degrees: more than any stress pose.
fn twisted() -> Mesh {
    use genos_meshkernel::{Key, Track};
    let mut mesh = dressed([2.2, 2.2, 2.2]);
    assert!(mesh.add_bone("root", None, [0.0, -1.5, 0.0], Some([0.0, 0.0, 0.0])).is_ok());
    assert!(mesh.add_bone("chest", Some("root"), [0.0, 0.0, 0.0], Some([0.0, 1.0, 0.0])).is_ok());
    let shirt = mesh.part_vertices("shirt", false).unwrap_or_default();
    let vest: Vec<u64> = mesh.part_vertices("vest", false).unwrap_or_default().into_iter().collect();
    let (top, bottom): (Vec<u64>, Vec<u64>) = shirt.iter().partition(|v| mesh.model.vertices[*v][1] > 0.0);
    assert!(mesh.set_weights(&top, &[("chest".into(), 1.0)]).is_ok());
    assert!(mesh.set_weights(&bottom, &[("root".into(), 1.0)]).is_ok());
    assert!(mesh.set_weights(&vest, &[("root".into(), 1.0)]).is_ok());
    // A 40 degree twist: more than any stress pose turns the chest.
    let keys = vec![
        Key::turn(0.0, [0.0, 0.0, 0.0]),
        Key::turn(0.5, [0.0, 40.0, 0.0]),
    ];
    assert!(mesh.set_clip("twist", 0.5, vec![Track { bone: "chest".into(), keys }]).is_ok());
    mesh
}

#[test]
fn a_clip_frame_that_pushes_the_shirt_through_is_named_by_clip_and_time() {
    let mesh = twisted();
    let reports = mesh.layer_check_posed(0.5, Poses::All).unwrap_or_default();
    let (name, worst) = reports[0].worst_clip_frame.clone().unwrap_or_default();
    assert_eq!(name, "twist@0.5");
    assert_ne!(worst.vertices, Vec::<u64>::new());
}

#[test]
fn a_zero_reach_is_refused_not_answered_with_nothing_found() {
    let mesh = dressed([1.9, 1.9, 1.9]);
    let err = mesh.layer_check(0.0).err().unwrap_or_default();
    assert!(err.contains("above 0"), "{err}");
    assert!(mesh.layer_check_posed(-1.0, Poses::All).is_err());
}

#[test]
fn pushing_a_part_into_its_own_child_is_refused() {
    let mut mesh = dressed([1.9, 1.9, 1.9]);
    let pocket: Vec<u64> = mesh.part_vertices("vest", false).unwrap_or_default().into_iter().take(4).collect();
    assert!(mesh.add_part("pocket", Some("vest"), &pocket, &[]).is_ok());
    let before = mesh.model.vertices.clone();
    let err = mesh.push_inside("vest", "pocket", 0.2, 0.01).err().unwrap_or_default();
    assert!(err.contains("leaf parts"), "{err}");
    assert!(mesh.push_inside("pocket", "vest", 0.2, 0.01).is_err(), "either way round");
    assert_eq!(mesh.model.vertices, before, "nothing moved");
    assert!(mesh.push_inside("shirt", "vest", 0.2, 0.01).is_ok(), "siblings still push");
}

#[test]
fn a_slot_is_removed_and_its_parts_stay() {
    let mut mesh = dressed([2.2, 2.2, 2.2]);
    assert!(mesh.remove_slot("torso_outer").is_ok());
    assert_eq!(mesh.slots.len(), 1);
    assert!(mesh.parts.contains_key("vest"));
    assert!(mesh.remove_slot("torso_outer").is_err(), "it is gone");
    assert!(mesh.layer_check(0.2).unwrap_or_default().is_empty(), "one layer has no pair");
}

#[test]
fn the_check_can_judge_only_the_clips_and_reply_with_the_failing_pairs() {
    use genos_json::{parse, Value};
    use genos_meshkernel::document::Documents;
    let mesh = twisted();
    let all = mesh.layer_check_posed(0.5, Poses::All).unwrap_or_default();
    let clips = mesh.layer_check_posed(0.5, Poses::Clips).unwrap_or_default();
    let rest = mesh.layer_check_posed(0.5, Poses::Rest).unwrap_or_default();
    assert!(all[0].poses > 2, "stress poses and the clip's keys");
    assert_eq!(clips[0].poses, 2, "the clip's two keys only");
    assert_eq!(rest[0].poses, 0);
    assert_eq!(clips[0].worst_clip_frame.as_ref().map(|(n, _)| n.as_str()), Some("twist@0.5"));
    let mut docs = Documents::new();
    docs.open("d", mesh).ok();
    let go = |docs: &mut Documents, c: &str| docs.execute("d", "agent", &parse(c).unwrap_or(Value::Null), None);
    let summary = go(&mut docs, r#"{"command":"layer_check","reach":0.5,"poses":"clips","summary":true}"#).unwrap_or(Value::Null);
    assert_eq!(summary.get("failing").and_then(Value::as_u64), Some(1), "{summary:?}");
    let pair = summary.get("pairs").and_then(Value::as_array).and_then(|p| p.first().cloned()).unwrap_or(Value::Null);
    assert_eq!(pair.get("worst_frame").and_then(Value::as_str), Some("twist@0.5"), "{pair:?}");
    assert!(pair.get("worst").and_then(|w| w.get("vertices")).and_then(Value::as_u64).is_some_and(|n| n > 0));
    assert!(go(&mut docs, r#"{"command":"layer_check","poses":"walk"}"#).is_err());
}

#[test]
fn a_check_by_clips_reads_the_clips_of_the_clip_sets_the_document_opts_in_to() {
    use genos_docstore::Editable;
    let mut mesh = dressed([2.2, 2.2, 2.2]);
    assert!(mesh.add_bone("root", None, [0.0, -1.5, 0.0], Some([0.0, 0.0, 0.0])).is_ok());
    assert!(mesh.add_bone("chest", Some("root"), [0.0, 0.0, 0.0], Some([0.0, 1.0, 0.0])).is_ok());
    let shirt: Vec<u64> = mesh.part_vertices("shirt", false).unwrap_or_default().into_iter().collect();
    let vest: Vec<u64> = mesh.part_vertices("vest", false).unwrap_or_default().into_iter().collect();
    assert!(mesh.set_weights(&shirt, &[("chest".into(), 1.0)]).is_ok());
    assert!(mesh.set_weights(&vest, &[("root".into(), 1.0)]).is_ok());
    // The clip turns the shirt 45 degrees inside the vest: its corners come through the sides.
    let set = "target/test-clips/layer_check_turn.clips";
    assert!(std::fs::create_dir_all("target/test-clips").is_ok());
    let clips = r#"{"format":"genos-clip-set","version":1,"skeleton":{"path":"x.skeleton"},"clips":[{"name":"turn","duration":1,"tracks":[{"bone":"chest","keys":[{"time":0,"rotation":[0,45,0]}]}]}]}"#;
    assert!(std::fs::write(set, clips).is_ok());
    let check = |mesh: &mut Mesh| mesh.run(&genos_json::parse(r#"{"command":"layer_check","poses":"clips","reach":0.5}"#).unwrap_or(genos_json::Value::Null)).map(|r| r.1);
    let alone = check(&mut mesh).unwrap_or(genos_json::Value::Null);
    assert_eq!(alone.get("ok").and_then(genos_json::Value::as_bool), Some(true), "no clip of its own, so only rest: {alone:?}");
    let opted = mesh.run(&genos_json::parse(&format!(r#"{{"command":"set_clip_sets","clip_sets":[{{"path":"{set}"}}]}}"#)).unwrap_or(genos_json::Value::Null));
    assert!(opted.is_ok(), "{opted:?}");
    let reply = check(&mut mesh).unwrap_or(genos_json::Value::Null);
    assert_eq!(reply.get("clip_sets").and_then(genos_json::Value::as_u64), Some(1), "{reply:?}");
    assert_eq!(reply.get("poses").and_then(genos_json::Value::as_u64), Some(1), "the clip set's one key: {reply:?}");
    assert_eq!(reply.get("ok").and_then(genos_json::Value::as_bool), Some(false), "the turned shirt comes through the vest: {reply:?}");
    assert!(mesh.clips().is_empty(), "the check does not copy the clips into the document");
}

/// An eye cube of side 0.024 behind a wide lens slab 8 mm in front of it.
fn eye_behind_lens() -> Mesh {
    let mut mesh = primitives::cuboid([0.024, 0.024, 0.024]).unwrap_or_default();
    let eye: Vec<u64> = mesh.model.vertices.keys().copied().collect();
    let mut lens = primitives::cuboid([0.2, 0.2, 0.002]).unwrap_or_default();
    for p in lens.model.vertices.values_mut() {
        p[2] += 0.02;
    }
    let added = mesh.append(&lens);
    assert!(mesh.add_part("eye", None, &eye, &[]).is_ok());
    assert!(mesh.add_part("lens", None, &added.added_vertices, &[]).is_ok());
    let slot = |name: &str, order: u32, part: &str| Slot {
        name: name.into(),
        order,
        optional: false,
        options: vec![genos_meshkernel::layers::SlotOption::part(part)],
        active: Some(part.into()),
        none: None,
    };
    assert!(mesh.set_slot(slot("body", 0, "eye")).is_ok());
    assert!(mesh.set_slot(slot("eyewear", 11, "lens")).is_ok());
    mesh
}

#[test]
fn the_back_of_an_eye_is_not_through_the_lens_in_front_of_it() {
    // The back corners look backward through the eye itself to the lens: the
    // eye's own front lies between them, so they are not through it.
    let mesh = eye_behind_lens();
    let found = mesh.layer_check(0.1).unwrap_or_default();
    assert_eq!(found.len(), 1);
    assert!(found[0].vertices.is_empty(), "reported {:?}", found[0].vertices);
}

#[test]
fn a_real_poke_through_is_still_reported_on_a_part_that_hides_itself_elsewhere() {
    // The eye behind the lens (its back corners see the lens only through the
    // eye itself), and a side panel of the same outer part that the eye's +x
    // face pokes through by 2 mm: those four corners are through.
    let mut mesh = eye_behind_lens();
    let mut panel = primitives::cuboid([0.002, 0.2, 0.2]).unwrap_or_default();
    for p in panel.model.vertices.values_mut() {
        p[0] += 0.010;
    }
    let added = mesh.append(&panel);
    let mut lens = mesh.part_vertices("lens", false).unwrap_or_default();
    lens.extend(added.added_vertices.iter().copied());
    let lens: Vec<u64> = lens.into_iter().collect();
    assert!(mesh.remove_part("lens").is_ok());
    assert!(mesh.add_part("lens", None, &lens, &[]).is_ok());
    let found = mesh.layer_check(0.1).unwrap_or_default();
    let eye_out: Vec<u64> = mesh
        .model
        .vertices
        .iter()
        .filter(|(_, p)| (p[0] - 0.012).abs() < 1e-9 && p[1].abs() < 0.0121 && p[2].abs() < 0.0121)
        .map(|(v, _)| *v)
        .collect();
    assert_eq!(eye_out.len(), 4);
    for v in &eye_out {
        assert!(found[0].vertices.contains(v), "corner {v} pokes through the panel");
    }
}

/// A sheet folded to 30 degrees along x = 0 (its tip edge on the z axis, both
/// halves toward -x) beside a box at x 0.02 to 0.3. The tip's mean normal
/// runs along the fold, toward -x: a ray behind it (+x) met the box. Along the
/// normal of each of its two faces the box is not behind it: it is not through.
#[test]
fn a_folded_rim_beside_a_box_is_not_through_it() {
    let mut mesh = primitives::cuboid([0.28, 0.1, 2.0]).unwrap_or_default();
    for p in mesh.model.vertices.values_mut() {
        *p = [p[0] + 0.16, p[1], p[2] + 0.5];
    }
    let block: Vec<u64> = mesh.model.vertices.keys().copied().collect();
    let (s, c) = (150.0_f64.to_radians().sin(), 150.0_f64.to_radians().cos());
    for (k, z) in [0.0, 1.0].into_iter().enumerate() {
        let k = u64::try_from(k).unwrap_or(0);
        mesh.model.vertices.insert(101 + k, [0.0, 0.0, z]);
        mesh.model.vertices.insert(103 + k, [-1.0, 0.0, z]);
        // The right half, turned 150 degrees about z onto the left one.
        mesh.model.vertices.insert(105 + k, [c, s, z]);
    }
    mesh.model.faces.insert(101, vec![101, 103, 104, 102]);
    mesh.model.faces.insert(102, vec![101, 102, 106, 105]);
    let fin: Vec<u64> = (101..=106).collect();
    assert!(mesh.add_part("fin", None, &fin, &[]).is_ok());
    assert!(mesh.add_part("block", None, &block, &[]).is_ok());
    let slot = |name: &str, order: u32, part: &str| Slot {
        name: name.into(),
        order,
        optional: false,
        options: vec![genos_meshkernel::layers::SlotOption::part(part)],
        active: Some(part.into()),
        none: None,
    };
    assert!(mesh.set_slot(slot("inner", 1, "fin")).is_ok());
    assert!(mesh.set_slot(slot("outer", 3, "block")).is_ok());
    let found = mesh.layer_check(0.05).unwrap_or_default();
    assert_eq!(found.len(), 1);
    assert!(found[0].vertices.is_empty(), "the fold's tip is beside the box, not in it: {:?} at {}", found[0].vertices, found[0].max_depth);
}
