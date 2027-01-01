//! The typed command registry: group dispatch, culled names, lock rule.

use genos_json::{parse, Value};
use genos_meshkernel::document::registry::{self, Kind, SCOPE_KEY};
use genos_meshkernel::document::Documents;
use genos_meshkernel::primitives;

/// Build a command object. Unknown and culled names panic.
fn cmd(name: &str) -> String {
    if let Some(culled) = registry::culled(name) {
        unreachable!("{name} is culled; use {}", culled.instead);
    }
    assert!(registry::get(name).is_some(), "{name} is not a native command");
    format!(r#"{{"command":"{name}"}}"#)
}

fn run(docs: &mut Documents, command: &str) -> Result<Value, String> {
    docs.execute("g", "agent", &parse(command).unwrap_or(Value::Null), None)
        .map(|r| r.get("reply").cloned().unwrap_or(r))
}

fn docs() -> Documents {
    let mut docs = Documents::new();
    docs.open("g", primitives::uv_sphere(0.5, 16, 8).unwrap_or_default())
        .ok();
    docs
}

#[test]
fn group_is_registered_with_its_declaration() {
    let command = registry::get("group").expect("group");
    assert_eq!(command.kind, Kind::Edit);
    assert_eq!(
        command.doc,
        "Define, combine, grow, lock and stitch named vertex groups."
    );
    assert_eq!(SCOPE_KEY, "in_groups");
    assert!(registry::schema()[0].starts_with("group edit ["));
    assert!(!command
        .lock
        .subject(&parse(r#"{"command":"group","op":"set"}"#).unwrap()));
    assert!(command
        .lock
        .subject(&parse(r#"{"command":"group","op":"stitch"}"#).unwrap()));
}

#[test]
fn group_runs_through_the_registry() {
    let mut docs = docs();
    let reply = run(
        &mut docs,
        r#"{"command":"group","op":"set","name":"top","from":{"box":{"min":[-1,0.1,-1],"max":[1,1,1]}}}"#,
    )
    .unwrap_or(Value::Null);
    assert!(reply.get("vertices").is_some(), "{reply:?}");
    let list = run(&mut docs, r#"{"command":"group","op":"list"}"#).unwrap_or(Value::Null);
    assert_eq!(
        list.get("groups")
            .and_then(Value::as_array)
            .map(<[Value]>::len),
        Some(1)
    );
}

#[test]
fn a_culled_name_says_what_to_use() {
    let mut docs = docs();
    let err = run(&mut docs, r#"{"command":"delete_faces","faces":[1]}"#).unwrap_err();
    assert!(err.contains("delete_faces is culled; use select_delete"), "{err}");
    let err = run(&mut docs, r#"{"command":"thicken_part","name":"torso"}"#).unwrap_err();
    assert!(err.contains("thicken_part is culled; use inflate_part"), "{err}");
}

#[test]
fn unwrap_uvs_within_is_any_and_check_runs() {
    let unwrap = registry::get("unwrap_uvs").expect("unwrap_uvs");
    let within = unwrap.params.iter().find(|p| p.name == "within").expect("within");
    assert_eq!(within.ty, genos_meshkernel::document::registry::ParamType::Any);
    assert_eq!(registry::schema().len(), 181);
    assert!(registry::get("command_schema").is_some());
    assert!(registry::get("links").is_some());
    assert!(registry::get("set_socket").is_some());
    assert!(registry::get("add_bone").is_some());
    assert!(registry::get("fit_to_layer").is_some());
    assert!(registry::get("sample_clip").is_some());
    assert!(registry::get("voxel_remesh").is_some());
    assert!(registry::get("add_primitive").is_some());
    assert!(registry::get("mesh_settings").is_some());
    assert!(registry::get("select").is_some());
    assert_eq!(registry::get("save").map(|c| c.lock), Some(registry::LockRule::Exempt));
    assert_eq!(registry::get("load").map(|c| c.lock), Some(registry::LockRule::Exempt));
    assert!(registry::is_light("select"));
    assert!(registry::is_selecting("select_mode"));
    assert_eq!(registry::get("save").map(|c| c.history), Some(registry::History::Save));
    assert_eq!(registry::schema().len(), 181);
    assert!(registry::get("inflate_part").is_some());
    assert!(registry::get("retopo_strip").is_some());
    assert_eq!(registry::get("bake_maps").map(|c| c.lock), Some(registry::LockRule::Exempt));
    let mut docs = docs();
    assert!(run(&mut docs, r#"{"command":"check"}"#).is_ok());
    assert!(run(&mut docs, r#"{"command":"unwrap_uvs","within":false}"#).is_ok());
}

#[test]
fn group_stitch_is_the_only_lock_subject_op() {
    let mut docs = docs();
    run(
        &mut docs,
        r#"{"command":"group","op":"set","name":"top","from":{"box":{"min":[-1,0.1,-1],"max":[1,1,1]}}}"#,
    )
    .ok();
    run(&mut docs, r#"{"command":"select_mode","mode":"vertex"}"#).ok();
    run(&mut docs, r#"{"command":"select","by":"all"}"#).ok();
    run(
        &mut docs,
        r#"{"command":"group","op":"lock","names":["top"]}"#,
    )
    .ok();
    // set is exempt: it may rewrite the group while the lock is on.
    assert!(run(
        &mut docs,
        r#"{"command":"group","op":"set","name":"held","from":{"selection":true}}"#
    )
    .is_ok());
}

#[test]
fn command_schema_lists_the_registry() {
    let mut docs = docs();
    let reply = run(&mut docs, &cmd("command_schema")).unwrap_or(Value::Null);
    let lines = reply.get("commands").and_then(Value::as_array).expect("commands");
    assert_eq!(lines.len(), registry::schema().len());
    let one = run(&mut docs, r#"{"command":"command_schema","name":"select"}"#).unwrap_or(Value::Null);
    assert_eq!(one.get("commands").and_then(Value::as_array).map(<[Value]>::len), Some(1));
}

#[test]
fn the_checked_builder_rejects_culled_and_unknown_names() {
    assert!(cmd("select").contains("select"));
    let culled = std::panic::catch_unwind(|| cmd("delete_faces"));
    assert!(culled.is_err());
    let unknown = std::panic::catch_unwind(|| cmd("not_a_command"));
    assert!(unknown.is_err());
}

#[test]
fn every_edit_respects_the_lock() {
    for name in registry::names() {
        let Some(entry) = registry::get(name) else { continue };
        if entry.kind != Kind::Edit {
            continue;
        }
        if entry.lock == registry::LockRule::Exempt {
            continue;
        }
        let mut docs = docs();
        run(
            &mut docs,
            r#"{"command":"group","op":"set","name":"top","from":{"box":{"min":[-1,0.1,-1],"max":[1,1,1]}}}"#,
        )
        .ok();
        run(&mut docs, r#"{"command":"select_mode","mode":"vertex"}"#).ok();
        run(&mut docs, r#"{"command":"select","by":"all"}"#).ok();
        run(&mut docs, r#"{"command":"group","op":"lock","names":["top"]}"#).ok();
        let before = docs.value("g").cloned().unwrap_or_default();
        let body = if name == "group" {
            r#"{"command":"group","op":"stitch","name":"top"}"#.to_owned()
        } else {
            cmd(name)
        };
        let _ = run(&mut docs, &body);
        let after = docs.value("g").cloned().unwrap_or_default();
        for (v, p) in &before.model.vertices {
            let locked = before.groups.get("top").and_then(|g| g.get(v)).copied().unwrap_or(0.0) <= 0.0;
            if locked {
                assert_eq!(
                    after.model.vertices.get(v).map(|q| q.map(f64::to_bits)),
                    Some(p.map(f64::to_bits)),
                    "{name}: locked vertex {v} moved"
                );
            }
        }
    }
}
