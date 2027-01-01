use super::{connect, field, git, json, repository, revision, select, text, Sandbox, Value};

#[test]
fn mesh_edits_are_private_and_save_in_the_selected_project() {
    let sandbox = Sandbox::new();
    let root = repository(&sandbox);
    git(&root, &["worktree", "add", "-b", "river", "../river"]);
    let (mut client, stale) = connect(&sandbox, &root);
    let token = select(&mut client, &root);
    let catalog = client.tools();
    assert!(catalog
        .get("tools")
        .unwrap()
        .as_array()
        .unwrap()
        .iter()
        .any(|tool| text(tool, "name") == "mesh.doc_command"));
    let open = |id: &str| {
        json::object([
            ("selection_id", json::string(id)),
            ("name", json::string("cab")),
            ("native", json::object([])),
        ])
    };
    assert!(client
        .call("mesh.doc_open", open(&stale))
        .unwrap_err()
        .contains("selection_id"));
    let opened = client.call("mesh.doc_open", open(&token)).unwrap();
    let args = |body: &str| mesh_args(&token, body);
    let mut edit = args(
        r#"{"command":[{"command":"add_primitive","part":"roof","primitive":{"kind":"cuboid","size":[2,0.2,1]}},{"command":"set_part_material","name":"roof","material":"paint"}]}"#,
    );
    if let Value::Object(fields) = &mut edit {
        fields.push(("expect_revision".into(), json::int(revision(&opened))));
    }
    client.call("mesh.doc_command", edit.clone()).unwrap();
    assert!(client
        .call("mesh.doc_command", edit)
        .unwrap_err()
        .contains("revision"));
    let describe = || args(r#"{"command":{"command":"describe"}}"#);
    let saved = client.call("mesh.doc_command", describe()).unwrap();
    assert_eq!(field(&saved, "reply.faces").as_i64(), Some(6));
    client
        .call(
            "mesh.doc_command",
            args(r#"{"command":{"command":"save","path":"cab.gmesh"}}"#),
        )
        .unwrap();
    assert!(root.join("cab.gmesh").is_file());
    client.call("mesh.doc_undo", args("{}")).unwrap();
    let undone = client.call("mesh.doc_command", describe()).unwrap();
    assert_eq!(field(&undone, "reply.faces").as_i64(), Some(0));
    assert!(client
        .call(
            "mesh.doc_command",
            args(r#"{"command":[{"command":"save","path":"../cab.gmesh"}]}"#)
        )
        .unwrap_err()
        .contains("relative"));
    let river = select(&mut client, &sandbox.dir.join("river"));
    let docs = client
        .call(
            "mesh.docs",
            json::object([("selection_id", json::string(river))]),
        )
        .unwrap();
    assert_eq!(field(&docs, "documents").as_array().unwrap(), []);
    let token = select(&mut client, &root);
    let (mut other, id) = connect(&sandbox, &root);
    other
        .call(
            "mesh.doc_open",
            mesh_args(&id, r#"{"native":{"import":"cab.gmesh"}}"#),
        )
        .unwrap();
    client
        .call("mesh.doc_close", mesh_args(&token, "{}"))
        .unwrap();
    let loaded = other
        .call(
            "mesh.doc_command",
            mesh_args(&id, r#"{"command":{"command":"describe"}}"#),
        )
        .unwrap();
    assert_eq!(field(&loaded, "reply.faces").as_i64(), Some(6));
}

#[test]
fn a_new_client_can_discover_and_run_the_example() {
    let sandbox = Sandbox::new();
    let root = repository(&sandbox);
    let (mut other, id) = connect(&sandbox, &root);
    let index = other
        .call(
            "mesh.native_help",
            json::object([("selection_id", json::string(&id))]),
        )
        .unwrap();
    let opened = other
        .call("mesh.doc_open", mesh_args(&id, r#"{"native":{}}"#))
        .unwrap();
    let result = other
        .call(
            "mesh.doc_command",
            json::object([
                ("selection_id", json::string(&id)),
                ("name", json::string("cab")),
                ("expect_revision", json::int(revision(&opened))),
                ("command", field(&index, "example").clone()),
            ]),
        )
        .unwrap();
    let replies = field(&result, "reply.replies").as_array().unwrap();
    let png = text(replies.last().unwrap(), "png");
    assert!(std::fs::read(root.join(png))
        .unwrap()
        .starts_with(b"\x89PNG"));
    let help = other
        .call(
            "mesh.native_help",
            json::object([
                ("selection_id", json::string(id)),
                ("query", json::string("bevel")),
            ]),
        )
        .unwrap();
    assert!(field(&help, "matches")
        .as_array()
        .unwrap()
        .first()
        .is_some_and(|line| line.as_str().unwrap().contains("select_bevel")));
}

fn mesh_args(token: &str, body: &str) -> Value {
    let Value::Object(mut pairs) = json::parse(body).unwrap() else {
        unreachable!()
    };
    pairs.push(("selection_id".into(), json::string(token)));
    pairs.push(("name".into(), json::string("cab")));
    Value::Object(pairs)
}
