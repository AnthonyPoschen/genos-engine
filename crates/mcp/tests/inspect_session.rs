//! Headless MCP session: entity catalogue, asset metadata, and a screenshot.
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

use genos_load::{
    Clip, GltfMesh, GltfScene, Joint, MeshInstance, PbrMaterial, Primitive, Sampler, Skin,
    TextureSlot, IDENTITY_BIND,
};
use genos_mcp::command;
use genos_mcp::json::{self, Value};
use genos_mcp::{inspect, Host, Server};
use genos_scene::{Camera, Floor, Light, Scene, Shape, Solid, Vec3};

const PNG_1X1: &[u8] = &[
    137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 1, 0, 0, 0, 1, 8, 2, 0,
    0, 0, 144, 119, 83, 222, 0, 0, 0, 12, 73, 68, 65, 84, 120, 156, 99, 248, 207, 192, 0, 0, 3, 1,
    1, 0, 201, 254, 146, 239, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
];

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../load/fixtures")
        .join(name)
}

fn room() -> Scene {
    Scene::from_lists(
        Floor {
            position: Vec3::ZERO,
            half_x: 8.0,
            half_z: 8.0,
            color: [0.4, 0.4, 0.4],
        },
        Vec::new(),
        vec![
            Solid {
                shape: Shape::Square,
                position: Vec3::ZERO,
                size: 1.0,
                height: 1.2,
                color: [0.8, 0.1, 0.1],
                absorption: 0.0,
                reflectance: -1.0,
                color_mix: -1.0,
            },
            Solid {
                shape: Shape::Square,
                position: Vec3::new(0.0, 0.0, 30.0),
                size: 1.0,
                height: 1.0,
                color: [0.1, 0.8, 0.1],
                absorption: 0.0,
                reflectance: -1.0,
                color_mix: -1.0,
            },
        ],
        vec![Light {
            position: Vec3::new(0.0, 2.0, 1.0),
            color: [1.0, 1.0, 1.0],
            direction: Vec3::ZERO,
        }],
    )
}

fn identity() -> [f32; 16] {
    let mut matrix = [0.0; 16];
    matrix[0] = 1.0;
    matrix[5] = 1.0;
    matrix[10] = 1.0;
    matrix[15] = 1.0;
    matrix
}

fn skinned() -> GltfScene {
    let mut scene = GltfScene::default();
    scene.image_uris.push(Some("albedo.png".into()));
    scene.materials.push(PbrMaterial {
        name: Some("hero".into()),
        base_color_texture: Some(TextureSlot {
            image: 0,
            texcoord: 1,
            sampler: Sampler::default(),
            scale: 1.0,
        }),
        metallic: 0.0,
        roughness: 0.4,
        ..PbrMaterial::default()
    });
    scene.meshes.push(GltfMesh {
        name: Some("body".into()),
        primitives: vec![Primitive {
            positions: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
            indices: vec![0, 1, 2],
            material: Some(0),
            ..Primitive::default()
        }],
    });
    scene.instances.push(MeshInstance {
        mesh: 0,
        node_name: Some("hero".into()),
        transform: identity(),
        skin: Some(0),
    });
    scene.skins.push(Skin {
        name: Some("rig".into()),
        joints: vec![Joint {
            name: "root".into(),
            parent: -1,
            inverse_bind: IDENTITY_BIND,
            translation: [0.0; 3],
            rotation: [0.0, 0.0, 0.0, 1.0],
            scale: [1.0, 1.0, 1.0],
            ancestor: IDENTITY_BIND,
            node: 0,
        }],
        notes: Vec::new(),
    });
    scene.clips.push(Clip {
        name: "idle".into(),
        duration: 0.5,
        skin: 0,
        animation: 0,
        channels: Vec::new(),
    });
    scene
}

struct Client {
    port: u16,
    session: String,
}

impl Client {
    fn open(port: u16) -> Self {
        let mut client = Self {
            port,
            session: String::new(),
        };
        let http = client.post(
            r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"inspect","version":"0"}}}"#,
            false,
        );
        assert_eq!(http.0, 200, "{}", http.1);
        client.session = header(&http.2, "mcp-session-id");
        let ready = client.post(
            r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
            true,
        );
        assert_eq!(ready.0, 202, "{}", ready.1);
        client
    }

    fn rpc(&self, body: &str) -> Value {
        let (status, text, _) = self.post(body, true);
        assert_eq!(status, 200, "{text}");
        json::parse(&text).expect("rpc json")
    }

    fn call(&self, id: i64, name: &str, arguments: &str) -> Value {
        let body = format!(
            r#"{{"jsonrpc":"2.0","id":{id},"method":"tools/call","params":{{"name":"{name}","arguments":{arguments}}}}}"#
        );
        self.rpc(&body)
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
        stream
            .set_read_timeout(Some(Duration::from_secs(10)))
            .expect("timeout");
        stream
            .write_all(head.as_bytes())
            .and_then(|()| stream.write_all(body.as_bytes()))
            .expect("write");
        let mut raw = Vec::new();
        stream.read_to_end(&mut raw).expect("read");
        let text = String::from_utf8_lossy(&raw);
        let (status, headers, body) = split_http(&text);
        (status, body, headers)
    }
}

fn header(headers: &[(String, String)], name: &str) -> String {
    headers
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case(name))
        .map_or(String::new(), |(_, value)| value.clone())
}

fn split_http(raw: &str) -> (u16, Vec<(String, String)>, String) {
    let (head, body) = raw.split_once("\r\n\r\n").unwrap_or((raw, ""));
    let mut lines = head.lines();
    let status = lines
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|code| code.parse().ok())
        .unwrap_or(0);
    let headers = lines
        .filter_map(|line| {
            let (name, value) = line.split_once(':')?;
            Some((name.trim().to_ascii_lowercase(), value.trim().to_string()))
        })
        .collect();
    (status, headers, body.to_string())
}

fn tool_text(reply: &Value) -> String {
    reply
        .get("result")
        .and_then(|value| value.get("content"))
        .and_then(Value::as_array)
        .and_then(|items| {
            items
                .iter()
                .find(|item| item.get("type").and_then(Value::as_str) == Some("text"))
        })
        .and_then(|item| item.get("text"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string()
}

fn is_error(reply: &Value) -> bool {
    reply
        .get("result")
        .and_then(|value| value.get("isError"))
        .and_then(Value::as_bool)
        .unwrap_or(true)
}

fn array_of(reply: &Value) -> Vec<Value> {
    let text = tool_text(reply);
    json::parse(&text)
        .expect("tool json")
        .as_array()
        .expect("array")
        .to_vec()
}

fn object_of(reply: &Value) -> Value {
    json::parse(&tool_text(reply)).expect("tool object")
}

#[test]
fn an_agent_lists_entities_assets_and_the_picture() {
    command::register(inspect::command_specs());
    command::publish(vec![
        ("scene.list_entities".into(), "list_entities".into()),
        ("scene.get_entity".into(), "get_entity".into()),
        ("scene.entities_in_view".into(), "entities_in_view".into()),
        ("scene.get_asset".into(), "get_asset".into()),
    ]);
    let host = Host::new(room(), Camera::new(0.0, 4.0, 0.0));
    inspect::publish_gltf(std::path::Path::new("hero.gltf"), &skinned());
    let server = Server::start(host).expect("server");
    let port = server
        .url()
        .trim_start_matches("http://127.0.0.1:")
        .trim_end_matches("/mcp")
        .parse()
        .expect("port");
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
    check_catalogue(&client);
    check_entities(&client);
    check_view(&client);
    check_assets(&client);
    check_picture(&client);
    stop.store(true, Ordering::SeqCst);
    pump.join().expect("pump");
}

fn check_catalogue(client: &Client) {
    let listed = client.rpc(r#"{"jsonrpc":"2.0","id":2,"method":"tools/list","params":{}}"#);
    let names = listed
        .get("result")
        .and_then(|value| value.get("tools"))
        .and_then(Value::as_array)
        .expect("tools");
    for name in [
        "scene.list_entities",
        "scene.get_entity",
        "scene.entities_in_view",
        "scene.get_asset",
        "screenshot",
    ] {
        assert!(
            names
                .iter()
                .any(|tool| tool.get("name").and_then(Value::as_str) == Some(name)),
            "missing {name}"
        );
    }
    let schema = names
        .iter()
        .find(|tool| tool.get("name").and_then(Value::as_str) == Some("scene.get_entity"))
        .and_then(|tool| tool.get("inputSchema"))
        .expect("schema");
    assert_eq!(
        schema.get("additionalProperties").and_then(Value::as_bool),
        Some(false)
    );
}

fn check_entities(client: &Client) {
    let entities = array_of(&client.call(3, "scene.list_entities", "{}"));
    let floor = entities
        .iter()
        .find(|entity| entity.get("name").and_then(Value::as_str) == Some("floor"))
        .expect("floor");
    assert_eq!(floor.get("id").and_then(Value::as_str), Some("0:1"));
    assert!(floor
        .get("components")
        .and_then(Value::as_array)
        .is_some_and(|items| items.iter().any(|item| item.as_str() == Some("floor"))));
    assert!(entities
        .iter()
        .any(|entity| entity.get("name").and_then(Value::as_str) == Some("hero")));
    let hero_id = entities
        .iter()
        .find(|entity| entity.get("name").and_then(Value::as_str) == Some("hero"))
        .and_then(|entity| entity.get("id").and_then(Value::as_str))
        .expect("hero id");
    assert!(hero_id.contains(':'));
    assert!(!hero_id.starts_with("gltf:"));
    let hero = object_of(&client.call(4, "scene.get_entity", &format!(r#"{{"id":"{hero_id}"}}"#)));
    assert_eq!(hero.get("name").and_then(Value::as_str), Some("hero"));
    let mesh = hero
        .get("meshes")
        .and_then(Value::as_array)
        .and_then(|items| items.first())
        .expect("mesh");
    assert_eq!(mesh.get("vertices").and_then(Value::as_u64), Some(3));
    assert_eq!(mesh.get("submeshes").and_then(Value::as_u64), Some(1));
    let albedo = hero
        .get("materials")
        .and_then(Value::as_array)
        .and_then(|items| items.first())
        .and_then(|material| material.get("slots"))
        .and_then(Value::as_array)
        .and_then(|items| items.first())
        .expect("slot");
    assert_eq!(
        albedo.get("slot").and_then(Value::as_str),
        Some("base_color")
    );
    assert_eq!(
        albedo.get("path").and_then(Value::as_str),
        Some("albedo.png")
    );
    assert_eq!(albedo.get("texcoord").and_then(Value::as_u64), Some(1));
    assert_eq!(
        hero.get("clips")
            .and_then(Value::as_array)
            .and_then(|items| items.first())
            .and_then(|clip| clip.get("name"))
            .and_then(Value::as_str),
        Some("idle")
    );
    assert_eq!(
        hero.get("skeleton")
            .and_then(|skeleton| skeleton.get("joints"))
            .and_then(Value::as_array)
            .and_then(|items| items.first())
            .and_then(|joint| joint.get("name"))
            .and_then(Value::as_str),
        Some("root")
    );
    assert!(hero
        .get("skeleton")
        .and_then(|skeleton| skeleton.get("joints"))
        .and_then(Value::as_array)
        .and_then(|items| items.first())
        .and_then(|joint| joint.get("parent"))
        .is_some_and(Value::is_null));
    let missing = client.call(5, "scene.get_entity", r#"{"id":"9:1"}"#);
    assert!(is_error(&missing), "{}", tool_text(&missing));
}

fn check_view(client: &Client) {
    let visible = array_of(&client.call(6, "scene.entities_in_view", r#"{"aspect":1}"#));
    assert!(visible.len() >= 2, "{visible:?}");
    let mut previous = f64::MAX;
    for hit in &visible {
        let coverage = hit
            .get("screen_coverage")
            .and_then(Value::as_f64)
            .expect("coverage");
        assert!(coverage <= previous + 1.0e-9, "coverage is not sorted");
        previous = coverage;
        assert_ne!(
            hit.get("id").and_then(Value::as_str),
            Some("2:1"),
            "solid 2:1 is behind the camera"
        );
    }
    assert!(visible.iter().any(|hit| {
        let id = hit.get("id").and_then(Value::as_str);
        id == Some("0:1") || id == Some("1:1")
    }));
}

fn check_assets(client: &Client) {
    let cube = object_of(&client.call(
        7,
        "scene.get_asset",
        &format!(r#"{{"path":"{}"}}"#, fixture("cube.gltf").display()),
    ));
    assert_eq!(cube.get("kind").and_then(Value::as_str), Some("gltf"));
    assert_eq!(
        cube.get("meshes")
            .and_then(Value::as_array)
            .and_then(|meshes| meshes.first())
            .and_then(|mesh| mesh.get("vertices"))
            .and_then(Value::as_u64),
        Some(8)
    );
    assert_eq!(
        cube.get("materials")
            .and_then(Value::as_array)
            .and_then(|materials| materials.first())
            .and_then(|material| material.get("name"))
            .and_then(Value::as_str),
        Some("red")
    );
    let metallic = cube
        .get("materials")
        .and_then(Value::as_array)
        .and_then(|materials| materials.first())
        .and_then(|material| material.get("metallic"))
        .and_then(Value::as_f64)
        .expect("metallic");
    assert!((metallic - 0.25).abs() < 1.0e-6, "{metallic}");
    let tri = object_of(&client.call(
        8,
        "scene.get_asset",
        &format!(r#"{{"path":"{}"}}"#, fixture("tri.gltf").display()),
    ));
    let paths: Vec<_> = tri
        .get("materials")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .flat_map(|material| {
            material
                .get("slots")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
        })
        .filter_map(|entry| entry.get("path").and_then(Value::as_str))
        .collect();
    assert!(paths.contains(&"quad.png"), "{paths:?}");
}

#[allow(
    clippy::disallowed_methods,
    reason = "the stand-in frame polls the shot flag. docs/LINT_RULES.md"
)]
fn check_picture(client: &Client) {
    let shot = std::thread::spawn(|| {
        for _ in 0..100 {
            if genos_mcp::take_shot_request() {
                genos_mcp::finish_shot(PNG_1X1);
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    });
    let picture = client.call(9, "screenshot", r#"{"picking":true}"#);
    assert!(!is_error(&picture), "{}", tool_text(&picture));
    let image = picture
        .get("result")
        .and_then(|value| value.get("content"))
        .and_then(Value::as_array)
        .and_then(|items| {
            items
                .iter()
                .find(|item| item.get("type").and_then(Value::as_str) == Some("image"))
        })
        .expect("image");
    assert_eq!(
        image.get("mimeType").and_then(Value::as_str),
        Some("image/png")
    );
    assert_eq!(
        image.get("data").and_then(Value::as_str),
        Some("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAIAAACQd1PeAAAADElEQVR4nGP4z8AAAAMBAQDJ/pLvAAAAAElFTkSuQmCC")
    );
    let meta = object_of(&picture);
    assert_eq!(meta.get("width").and_then(Value::as_u64), Some(1));
    assert_eq!(meta.get("height").and_then(Value::as_u64), Some(1));
    assert!(meta.get("picking").is_some_and(Value::is_null));
    assert!(meta
        .get("picking_reason")
        .and_then(Value::as_str)
        .is_some_and(|text| text.contains("entity-id")));
    shot.join().expect("shot");
}

#[test]
fn screenshot_base64_preserves_both_padded_tails() {
    // The final two bytes of the PNG checksum, with either padding length.
    assert_eq!(inspect::base64(&[0x82]), "gg==");
    assert_eq!(inspect::base64(&[0x60, 0x82]), "YII=");
}
