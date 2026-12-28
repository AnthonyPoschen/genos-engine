use super::{connect, fs, json, repository, symlink, text, Sandbox, SCENE};

#[test]
fn grades_reject_stale_replacements_and_preserve_the_survey() {
    let sandbox = Sandbox::new();
    let root = repository(&sandbox);
    let scene = "assets/scenes/island.scene";
    let source = "name island\nkind terrain\nterrain base.terrain\ncheckpoint open 0 1 8 look 0 1 0\ncheck open mean 8\n";
    fs::write(root.join(scene), source).unwrap();
    let file = root.join(scene).with_extension("grades.json");
    let (mut client, token) = connect(&sandbox, &root);
    let (mut peer, other) = connect(&sandbox, &root);
    let tool = "editor.terrain";
    let request = |key: &str, action: &str, revision: &str, height: i64| {
        json::object([
            ("scene", json::string(scene)),
            ("selection_id", json::string(key)),
            ("action", json::string(action)),
            ("expected_revision", json::string(revision)),
            ("id", json::string("pad")),
            (
                "modifier",
                json::object([
                    ("id", json::string("pad")),
                    (
                        "points",
                        json::parse("[[-20,0],[10,0],[10,2],[-20,2]]").unwrap(),
                    ),
                    ("height", json::int(height)),
                    ("slope", json::parse("[0,0.005]").unwrap()),
                    ("color", json::parse("[51,127,76]").unwrap()),
                ]),
            ),
        ])
    };
    let before = client.call(tool, request(&token, "read", "", 0)).unwrap();
    assert!(!file.exists());
    let initial = text(&before, "revision");
    assert!(client
        .call(tool, request(&other, "upsert", initial, 2))
        .is_err());
    let first = client
        .call(tool, request(&token, "upsert", initial, 2))
        .unwrap();
    assert!(peer
        .call(tool, request(&other, "delete", initial, 0))
        .is_err());
    let after = peer
        .call(tool, request(&other, "upsert", text(&first, "revision"), 3))
        .unwrap();
    let saved = genos_terrain::grade::Grades::load(&file).unwrap();
    assert_eq!(saved.modifiers.len(), 1);
    assert_eq!(saved.modifiers[0].height, 3.);
    assert_eq!(saved.modifiers[0].color, Some([51, 127, 76]));
    assert_eq!(saved.modifiers[0].slope, [0., 0.005]);
    assert_eq!(
        client.call(tool, request(&token, "read", "", 0)).unwrap(),
        after
    );
    let missing = client
        .call(
            tool,
            json::object([
                ("scene", json::string(scene)),
                ("selection_id", json::string(&token)),
                ("action", json::string("read")),
                ("id", json::string("missing")),
            ]),
        )
        .unwrap();
    assert_eq!(missing.get("modifiers"), Some(&json::array(vec![])));
    assert_eq!(text(&missing, "revision"), text(&after, "revision"));
    client
        .call(tool, request(&token, "delete", text(&after, "revision"), 0))
        .unwrap();
    assert!(genos_terrain::grade::Grades::load(&file)
        .unwrap()
        .modifiers
        .is_empty());
    assert_eq!(fs::read_to_string(root.join(scene)).unwrap(), source);
    fs::remove_file(&file).unwrap();
    symlink(root.join(SCENE), &file).unwrap();
    assert!(client.call(tool, request(&token, "read", "", 0)).is_err());
}
