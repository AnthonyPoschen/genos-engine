//! The combination gate on a small kit: a body, a thick shell top and a vest
//! with a rigid pouch, the vest fitted to the bare body for top = none.

use genos_character_debug::{parse_args, run_on, Options};
use genos_docstore::Editable;
use genos_json::parse;
use genos_meshkernel::{primitives, Mesh};

fn ok(mesh: &mut Mesh, command: &str) {
    let reply = mesh.run(&parse(command).unwrap_or(genos_json::Value::Null));
    assert!(reply.is_ok(), "{command}: {reply:?}");
}

/// The vertex of `part` farthest along `axis`.
fn extreme(mesh: &Mesh, part: &str, axis: usize) -> u64 {
    mesh.part_vertices(part, false).unwrap_or_default().into_iter().max_by(|a, b| mesh.model.vertices[a][axis].total_cmp(&mesh.model.vertices[b][axis])).unwrap_or(0)
}

fn kit(fitted: bool) -> Mesh {
    let mut mesh = Mesh::default();
    let body = mesh.append(&primitives::uv_sphere(0.15, 24, 16).unwrap_or_default()).added_vertices;
    let shell = mesh.append(&primitives::uv_sphere(0.20, 24, 16).unwrap_or_default()).added_vertices;
    let outer = mesh.append(&primitives::uv_sphere(0.215, 24, 16).unwrap_or_default()).added_vertices;
    let inner = mesh.append(&primitives::uv_sphere(0.205, 24, 16).unwrap_or_default());
    assert!(mesh.flip_faces(&inner.added_faces).is_ok());
    let mut pouch = primitives::cuboid([0.06, 0.08, 0.03]).unwrap_or_default();
    for p in pouch.model.vertices.values_mut() {
        p[2] += 0.23;
    }
    let pouch = mesh.append(&pouch).added_vertices;
    let vest: Vec<u64> = outer.iter().chain(&inner.added_vertices).copied().collect();
    for (name, parent, vertices) in [("body", None, &body), ("shell", None, &shell), ("vest", None, &vest), ("pouch", Some("vest"), &pouch)] {
        assert!(mesh.add_part(name, parent, vertices, &[]).is_ok());
    }
    let (body_side, shell_side) = (extreme(&mesh, "body", 0), extreme(&mesh, "shell", 0));
    let vest_side = outer.iter().copied().max_by(|a, b| mesh.model.vertices[a][0].total_cmp(&mesh.model.vertices[b][0])).unwrap_or(0);
    ok(&mut mesh, &format!(r#"{{"command":"set_socket","name":"shoulder_pocket_r","surface":{{"vertex":{body_side}}}}}"#));
    ok(&mut mesh, r#"{"command":"set_slot","name":"body","order":0,"options":[{"name":"body","parts":["body"]}]}"#);
    ok(&mut mesh, &format!(r#"{{"command":"set_slot","name":"top","order":1,"optional":true,"default":"shell","options":[{{"name":"shell","parts":["shell"],"sockets":[{{"name":"shoulder_pocket_r","surface":{{"vertex":{shell_side}}}}}]}}]}}"#));
    ok(&mut mesh, &format!(r#"{{"command":"set_slot","name":"vest","order":3,"optional":true,"default":"vest","options":[{{"name":"vest","parts":["vest"],"sockets":[{{"name":"shoulder_pocket_r","surface":{{"vertex":{vest_side}}}}}]}}]}}"#));
    if fitted {
        ok(&mut mesh, r#"{"command":"fit_to_layer","parts":["vest"],"under":["shell","body"],"option":{"slot":"top","option":"none"},"rigid":["pouch"]}"#);
    }
    mesh
}

fn options(out: &str) -> Options {
    let args = ["--slot", "top=shell,none", "--slot", "vest=vest,none", "--contact", "vest:shell,body", "--except", "pouch", "--poses", "rest", "--gap-max", "0.008"].map(String::from);
    let mut options = parse_args(args).unwrap_or_default();
    options.out = Some(std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(out));
    options
}

#[test]
fn every_combination_passes_with_the_fit_shape_and_the_bare_vest_fails_without_it() {
    let report = run_on(&kit(true), &options("gate-fitted"));
    let Ok(report) = report else {
        assert_eq!(format!("{report:?}"), "ok");
        return;
    };
    let labels: Vec<String> = report.rows.iter().map(genos_character_debug::Row::label).collect();
    assert_eq!(labels, ["top=shell vest=vest", "top=shell vest=none", "top=none vest=vest", "top=none vest=none"]);
    assert!(report.passed(), "{}", report.summary());
    let bare = &report.rows[2];
    assert!(bare.contacts.first().is_some_and(|c| c.inside == 0 && c.p95_gap < 0.005), "the fitted vest sits on the body: {bare:?}");
    let pocket = bare.pocket.map_or(f64::NAN, |p| p.0);
    assert!(pocket.abs() < 1e-6, "the vest's pocket rides on the fitted vest: {pocket}");
    assert!(options("gate-fitted").out.is_some_and(|o| o.join("summary.json").exists()));

    let unfitted = run_on(&kit(false), &options("gate-unfitted")).unwrap_or_else(|_| report.clone());
    assert!(!unfitted.rows[2].failures.is_empty() && unfitted.rows[2].failures.iter().any(|f| f.starts_with("contact")), "without the fit the vest stands off the bare body: {}", unfitted.summary());
    assert!(unfitted.rows[0].failures.is_empty(), "{}", unfitted.summary());
}

#[test]
fn arguments_read_and_a_bad_one_is_named() {
    let args = ["--doc", "x.gmesh", "--slot", "top=none,tshirt", "--contact", "vest,belt:tshirt,body", "--pocket", "-", "--poses", "all", "--gate"].map(String::from);
    let o = parse_args(args).unwrap_or_default();
    assert_eq!((o.slots.len(), o.contacts[0].0.len(), o.pocket.is_none(), o.gate), (1, 2, true, true));
    assert!(parse_args(["--nope".to_owned()]).is_err_and(|e| e.contains("--nope")));
    assert!(parse_args(["--slot".to_owned(), "top".to_owned()]).is_err());
}

#[test]
fn a_slot_that_follows_the_vest_comes_off_with_it() {
    let mut mesh = kit(true);
    let mut tag = primitives::cuboid([0.02, 0.02, 0.01]).unwrap_or_default();
    for p in tag.model.vertices.values_mut() {
        p[2] += 0.26;
    }
    let tag = mesh.append(&tag).added_vertices;
    assert!(mesh.add_part("tag", None, &tag, &[]).is_ok());
    ok(&mut mesh, r#"{"command":"set_slot","name":"tag","order":4,"optional":true,"default":"tag","options":[{"name":"tag","parts":["tag"]}]}"#);
    let run = |follow: bool| {
        let mut args = vec!["--slot", "vest=vest,none", "--poses", "rest", "--pocket", "-"];
        if follow {
            args.extend(["--follow", "vest:tag"]);
        }
        let mut o = parse_args(args.into_iter().map(String::from)).unwrap_or_default();
        o.out = Some(std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(if follow { "gate-follow" } else { "gate-no-follow" }));
        run_on(&mesh, &o).map_or_else(|_| Vec::new(), |r| r.rows.iter().map(|row| row.layer_checked).collect::<Vec<_>>())
    };
    let (with, without) = (run(true), run(false));
    assert_eq!(with.len(), 2);
    assert_eq!(with[0], without[0], "with the vest on, the tag is worn either way");
    assert!(with[1] < without[1], "with the vest off, --follow takes the tag off too: {with:?} vs {without:?}");
    assert!(parse_args(["--follow".to_owned(), "vest".to_owned()]).is_err());
}
