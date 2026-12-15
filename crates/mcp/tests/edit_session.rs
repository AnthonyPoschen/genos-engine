//! Headless MCP session: edit tools write the bound scene and count one undo step each.
//!
//! A stand-in frame drains the command queue. No window and no device.

#![allow(
    clippy::expect_used,
    clippy::unwrap_used,
    reason = "a test aborts when a fixture fails"
)]

use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use genos_mcp::command;
use genos_mcp::json::{self, Value};
use genos_mcp::{inspect, open_scenes, Host, Server};
use genos_scene::{Camera, Floor, Light, Scene, Shape, Solid, Vec3};

fn room() -> Scene {
    Scene::from_lists(
        Floor {
            position: Vec3::ZERO,
            half_x: 8.0,
            half_z: 8.0,
            color: [0.4, 0.4, 0.4],
        },
        Vec::new(),
        vec![Solid {
            shape: Shape::Square,
            position: Vec3::ZERO,
            size: 1.0,
            height: 1.0,
            color: [0.8, 0.1, 0.1],
            absorption: 0.0,
            reflectance: -1.0,
            color_mix: -1.0,
        }],
        vec![Light {
            position: Vec3::new(0.0, 2.0, 0.0),
            color: [1.0, 1.0, 1.0],
            direction: Vec3::ZERO,
        }],
    )
}

struct Client {
    port: u16,
    session: String,
}

impl Client {
    fn open(port: u16) -> Self {
        let client = Self { port, session: String::new() };
        let (status, body, headers) = client.post(
            r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-03-26","capabilities":{},"clientInfo":{"name":"edit","version":"0"}}}"#,
            false,
        );
        assert_eq!(status, 200, "{body}");
        let session = headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case("mcp-session-id"))
            .map(|(_, value)| value.clone())
            .expect("session");
        Self { port, session }
    }

    fn call(&self, id: u64, name: &str, args: &str) -> Value {
        let body = format!(
            r#"{{"jsonrpc":"2.0","id":{id},"method":"tools/call","params":{{"name":"{name}","arguments":{args}}}}}"#
        );
        let (status, body, _) = self.post(&body, true);
        assert_eq!(status, 200, "{body}");
        json::parse(&body).expect("json")
    }

    fn post(&self, body: &str, session: bool) -> (u16, String, Vec<(String, String)>) {
        let mut head = format!(
            "POST /mcp HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nContent-Type: application/json\r\nAccept: application/json, text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n",
            self.port,
            body.len()
        );
        if session {
            head = format!("{head}Mcp-Session-Id: {}\r\n", self.session);
        }
        head.push_str("\r\n");
        let mut stream = TcpStream::connect(("127.0.0.1", self.port)).expect("connect");
        stream.set_read_timeout(Some(Duration::from_secs(10))).expect("timeout");
        stream.write_all(head.as_bytes()).and_then(|()| stream.write_all(body.as_bytes())).expect("write");
        let mut raw = Vec::new();
        stream.read_to_end(&mut raw).expect("read");
        let text = String::from_utf8_lossy(&raw);
        let (head, body) = text.split_once("\r\n\r\n").unwrap_or((text.as_ref(), ""));
        let mut lines = head.lines();
        let status = lines.next().and_then(|line| line.split_whitespace().nth(1)).and_then(|code| code.parse().ok()).unwrap_or(0);
        let headers = lines
            .filter_map(|line| {
                let (name, value) = line.split_once(':')?;
                Some((name.trim().to_ascii_lowercase(), value.trim().to_string()))
            })
            .collect();
        (status, body.to_string(), headers)
    }
}

fn tool_text(reply: &Value) -> String {
    reply
        .get("result")
        .and_then(|value| value.get("content"))
        .and_then(Value::as_array)
        .and_then(|items| items.iter().find(|item| item.get("type").and_then(Value::as_str) == Some("text")))
        .and_then(|item| item.get("text"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string()
}

fn is_error(reply: &Value) -> bool {
    reply.get("result").and_then(|value| value.get("isError")).and_then(Value::as_bool).unwrap_or(true)
}

fn object_of(reply: &Value) -> Value {
    json::parse(&tool_text(reply)).expect("tool object")
}

fn array_of(reply: &Value) -> Vec<Value> {
    json::parse(&tool_text(reply)).expect("tool json").as_array().expect("array").to_vec()
}

#[test]
fn an_agent_edits_the_bound_scene_one_step_at_a_time() {
    command::register(inspect::command_specs());
    command::publish(vec![
        ("scene.list_entities".into(), "list_entities".into()),
        ("scene.get_entity".into(), "get_entity".into()),
        ("scene.set_transform".into(), "set_transform".into()),
        ("scene.set_material".into(), "set_material".into()),
        ("scene.spawn".into(), "spawn".into()),
        ("scene.delete".into(), "delete".into()),
        ("scene.undo".into(), "undo".into()),
    ]);
    let file = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/edit-scene.scene");
    let launch = "name edit\nkind rhai\nrhai examples/stress/scenes/room.rhai\ncheckpoint open 0 1.7 8 look 0 1 0\ncheck open mean 8\n";
    std::fs::write(&file, launch).expect("scene file");
    inspect::set_scene_file(&file);
    let host = Host::new(room(), Camera::new(0.0, 4.0, 0.0));
    let server = Server::start(host).expect("server");
    let port = server.url().trim_start_matches("http://127.0.0.1:").trim_end_matches("/mcp").parse().expect("port");
    let stop = Arc::new(AtomicBool::new(false));
    let flag = Arc::clone(&stop);
    let pump = std::thread::spawn(move || {
        while !flag.load(Ordering::SeqCst) {
            let pending = command::take_wait(Duration::from_millis(200)).expect("queue");
            for cmd in pending {
                command::reply(cmd.id, inspect::dispatch(&cmd.name, &cmd.args));
            }
        }
    });
    let client = Client::open(port);
    let entities = array_of(&client.call(2, "scene.list_entities", "{}"));
    let solid = entities.iter().find(|entity| entity.get("name").and_then(Value::as_str) == Some("solid")).expect("solid");
    let solid_id = solid.get("id").and_then(Value::as_str).expect("id");
    let floor_id = entities.iter().find(|entity| entity.get("name").and_then(Value::as_str) == Some("floor")).and_then(|entity| entity.get("id")).and_then(Value::as_str).expect("floor");

    // A concurrent agent write must never serialize the author's temporary slider values.
    inspect::set_editor_preview(true);
    let movement = format!(r#"{{"id":"{solid_id}","translation":[4,0,1]}}"#);
    for blocked in [client.call(20, "scene.set_transform", &movement), client.call(21, "scene.undo", "{}")] {
        assert!(is_error(&blocked) && tool_text(&blocked).contains("preview"), "{blocked:?}");
    }
    assert_eq!(std::fs::read_to_string(&file).expect("unmodified file"), launch);
    assert_eq!(open_scenes::take_undo_requests(), Vec::<Option<String>>::new());
    inspect::set_editor_preview(false);
    let moved = object_of(&client.call(3, "scene.set_transform", &movement));
    assert_eq!(moved.get("undo_steps").and_then(Value::as_u64), Some(1));
    let placed = object_of(&client.call(4, "scene.get_entity", &format!(r#"{{"id":"{solid_id}"}}"#)));
    let translation = placed.get("transform").and_then(|value| value.get("translation")).and_then(Value::as_array).expect("translation");
    assert_eq!(translation.first().and_then(Value::as_f64), Some(4.0));

    let painted = object_of(&client.call(5, "scene.set_material", &format!(r#"{{"id":"{solid_id}","base_color":[0,0,1]}}"#)));
    assert_eq!(painted.get("undo_steps").and_then(Value::as_u64), Some(2));
    let written = std::fs::read_to_string(&file).expect("scene file");
    assert!(written.starts_with(launch), "the edit keeps the scene's launch lines: {written}");
    assert!(written.contains(genos_scene::saved::MARKER) && written.contains("\nsolid "), "{written}");
    assert!(written.contains('4'), "{written}");

    let undone = object_of(&client.call(6, "scene.undo", "{}"));
    assert_eq!(undone.get("undo_steps").and_then(Value::as_u64), Some(1));
    assert_eq!(open_scenes::take_undo_requests(), [None], "an undo is a request the editor answers");

    let asset = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../load/fixtures/tri.gltf");
    let spawned = object_of(&client.call(8, "scene.spawn", &format!(r#"{{"asset":"{}"}}"#, asset.display())));
    let spawned_id = spawned.get("id").and_then(Value::as_str).expect("spawned id");
    assert!(spawned_id.contains(':'));
    let created = object_of(&client.call(9, "scene.get_entity", &format!(r#"{{"id":"{spawned_id}"}}"#)));
    assert!(created.get("asset").and_then(Value::as_str).is_some_and(|path| path.contains("tri.gltf")));
    let steps_after_spawn = spawned.get("undo_steps").and_then(Value::as_u64).expect("steps");

    let removed = object_of(&client.call(10, "scene.delete", &format!(r#"{{"id":"{spawned_id}"}}"#)));
    assert_eq!(removed.get("undo_steps").and_then(Value::as_u64), Some(steps_after_spawn + 1));
    assert!(is_error(&client.call(11, "scene.get_entity", &format!(r#"{{"id":"{spawned_id}"}}"#))));
    let _ = client.call(12, "scene.undo", "{}");
    assert_eq!(open_scenes::take_undo_requests().len(), 1);

    assert!(is_error(&client.call(14, "scene.delete", &format!(r#"{{"id":"{floor_id}"}}"#))));

    let metallic = client.call(
        15,
        "scene.set_material",
        &format!(r#"{{"id":"{solid_id}","metallic":1}}"#),
    );
    assert!(is_error(&metallic));
    let message = tool_text(&metallic);
    assert!(message.contains("base_color"), "{message}");
    assert!(!message.contains("unknown"), "{message}");

    stop.store(true, Ordering::SeqCst);
    pump.join().expect("pump");
    let _ = std::fs::remove_file(&file);
}
