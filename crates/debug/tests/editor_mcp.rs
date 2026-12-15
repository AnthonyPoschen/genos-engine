#![expect(clippy::expect_used, reason = "a test aborts when a fixture fails")]

use std::time::Duration;

use genos_mcp::command;
use genos_mcp::json::{self, Value};

const EDITOR: &[&str] = &["editor_context", "editor_tool", "editor_ui"];

#[test]
fn editor_tools_describe_the_request_and_slider_inputs() {
    let specs = genos_debug::commands::specs();
    let fields = |name| {
        let spec = specs
            .iter()
            .find(|spec| genos_debug::commands::public_name(&spec.name) == name)
            .expect("published editor tool");
        assert_eq!(
            spec.schema.get("additionalProperties"),
            Some(&json::bool(false))
        );
        spec.schema.get("properties").expect("tool inputs")
    };
    let ack = fields("editor.context").get("ack").expect("request id");
    assert_eq!(ack.get("type").and_then(Value::as_str), Some("integer"));
    for field in ["register", "agent", "listening", "claim", "audio", "events", "offset"] {
        assert!(fields("editor.context").get(field).is_some(), "{field}");
    }
    assert!(fields("editor.ui").get("patch").is_some());
    let tool = fields("editor.tool");
    let sliders = tool.get("sliders").expect("sliders");
    assert_eq!(sliders.get("maxItems").and_then(Value::as_i64), Some(4));
    let slider = sliders
        .get("items")
        .and_then(|item| item.get("properties"))
        .expect("slider inputs");
    for bound in ["min", "max"] {
        assert_eq!(
            slider
                .get(bound)
                .and_then(|v| v.get("type"))
                .and_then(Value::as_str),
            Some("number")
        );
    }
}

#[test]
fn late_editor_calls_reach_the_next_frame_once() {
    let _tools = genos_debug::Tools::new();
    command::reserve(EDITOR);
    for (public, registered, body) in [
        ("editor.context", "editor_context", "{}"),
        ("editor.context", "editor_context", r#"{"ack":2}"#),
        ("editor.context", "editor_context", r#"{"register":"Lighting"}"#),
        ("editor.context", "editor_context", r#"{"events":1,"offset":0}"#),
        ("editor.ui", "editor_ui", r#"{"action":"bindings"}"#),
        (
            "editor.tool",
            "editor_tool",
            r#"{"name":"Height","scene":"room","targets":[{"kind":"solid","id":"2:1"}],
                "sliders":[{"label":"Height","field":"height","min":0.1,"max":3}]}"#,
        ),
    ] {
        assert!(command::take_named(EDITOR).is_empty());
        let caller = std::thread::spawn(move || {
            let name = command::resolve(public).expect("public editor command");
            command::call(
                &name,
                json::parse(body).expect("input"),
                Duration::from_secs(5),
            )
        });
        let pending = loop {
            assert!(command::take_wait(Duration::from_millis(2))
                .expect("debug host")
                .is_empty());
            assert!(command::take().expect("debug frame").is_empty());
            let mut ready = command::take_named(EDITOR);
            if let Some(cmd) = ready.pop() {
                assert!(ready.is_empty(), "duplicate delivery of {public}");
                break cmd;
            }
            assert!(!caller.is_finished(), "editor did not receive {public}");
        };
        assert_eq!(pending.name, registered);
        assert_eq!(pending.args, json::parse(body).expect("expected input"));
        command::reply(pending.id, Ok(json::string("received")));
        assert_eq!(caller.join().expect("caller"), Ok(json::string("received")));
        assert!(command::take_named(EDITOR).is_empty());
    }
    let other = std::thread::spawn(|| {
        command::call("list_entities", json::object([]), Duration::from_secs(5))
    });
    let pending = command::take_wait(Duration::from_secs(5)).expect("debug host");
    let cmd = pending.first().expect("unreserved command");
    assert_eq!(cmd.name, "list_entities");
    command::reply(cmd.id, Ok(json::array(Vec::new())));
    assert_eq!(other.join().expect("caller"), Ok(json::array(Vec::new())));
}
