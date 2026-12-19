use super::{
    connect, context, process, project, read, resize, revision, size, text, Client, Sandbox,
};
use genos_json::{self as json, Value};
use genos_load::Image;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const WIDTH: u32 = 320;
const HEIGHT: u32 = 180;

fn output(name: &str) -> PathBuf {
    let out = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../genos-debug/project-server");
    fs::create_dir_all(&out).unwrap();
    out.join(name)
}

fn dimensions() -> Value {
    json::object([
        ("width", json::int(i64::from(WIDTH))),
        ("height", json::int(i64::from(HEIGHT))),
    ])
}

pub(super) fn capture(client: &mut Client, view: &Value, name: &str) -> Image {
    let id = client.send_tool("screenshot", dimensions());
    let reply = client.reply(id);
    assert_ne!(reply.get("isError"), Some(&json::bool(true)), "{reply:?}");
    let content = reply.get("content").unwrap().as_array().unwrap();
    let part = |kind| {
        content
            .iter()
            .find(|item| text(item, "type") == kind)
            .unwrap()
    };
    let meta = json::parse(text(part("text"), "text")).unwrap();
    assert_eq!(revision(&meta), revision(view));
    assert_eq!(text(&meta, "client"), text(view, "client"));
    assert_eq!(text(&meta, "scene"), text(view, "path"));
    assert_eq!(meta.get("camera"), view.get("camera"));
    assert_eq!(meta.get("width").unwrap().as_u64(), Some(u64::from(WIDTH)));
    assert_eq!(
        meta.get("height").unwrap().as_u64(),
        Some(u64::from(HEIGHT))
    );

    let path = Path::new(text(&meta, "path"));
    assert!(
        path.parent().unwrap().ends_with(text(view, "capture_dir")),
        "unexpected capture directory for {}",
        path.display()
    );
    let png = fs::read(path).unwrap();
    let image = part("image");
    assert_eq!(text(image, "mimeType"), "image/png");
    assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));
    assert!(
        text(image, "data") == json::base64(&png),
        "MCP image differs from {}",
        path.display()
    );
    fs::write(output(&format!("{name}.png")), &png).unwrap();
    let decoded = genos_load::decode_image(&png).unwrap();
    assert_eq!((decoded.width, decoded.height), (WIDTH, HEIGHT));
    decoded
}

fn set_eye(client: &mut Client, token: &str, x: i64) {
    let camera = json::object([
        ("selection_id", json::string(token)),
        (
            "position",
            json::array(vec![json::int(x), json::int(2), json::int(8)]),
        ),
    ]);
    client.call("set_camera", camera).unwrap();
}

fn solid_width(frame: &Image, empty: &Image) -> u32 {
    let differs = |x| {
        let pixel = frame.pixel(x, HEIGHT / 2).unwrap();
        let sky = empty.pixel(x, HEIGHT / 2).unwrap();
        (0..3).any(|i| pixel[i].abs_diff(sky[i]) > 16)
    };
    assert!(
        differs(WIDTH / 2),
        "solid absent from the center of the frame"
    );
    assert!(
        !differs(0) && !differs(WIDTH - 1),
        "background changed at the edges"
    );
    (0..WIDTH)
        .filter(|&x| differs(x))
        .count()
        .try_into()
        .unwrap()
}

#[test]
fn headless_captures_show_private_cameras_and_shared_edits_without_idle_frames() {
    let sandbox = Sandbox::new();
    let root = project(&sandbox, "capture", 1);
    let _backend = sandbox.backend(&root);
    let (mut a, first) = connect(&sandbox, &root);
    let (mut b, second) = connect(&sandbox, &root);
    set_eye(&mut a, &first, 2);
    set_eye(&mut b, &second, 20);
    let before = read(&mut a);
    let cold = sandbox.status(&root);
    assert_eq!(cold.get("gpu_bytes"), Some(&json::int(0)));
    assert_eq!(cold.get("frame_count"), Some(&json::int(0)));
    assert_eq!(cold.get("window_open"), Some(&json::bool(false)));

    let narrow = capture(&mut a, &before, "narrow");
    let other = context(&mut b);
    let empty = capture(&mut b, &other, "away");
    b.call("set_object", resize(&second, revision(&before), 4))
        .unwrap();
    let after = read(&mut a);
    assert_eq!(revision(&after), revision(&before) + 1);
    let wide = capture(&mut a, &after, "wide");
    let small = solid_width(&narrow, &empty);
    let large = solid_width(&wide, &empty);
    assert!(small > 4 && large > small * 2, "widths {small} and {large}");

    let rendered = sandbox.status(&root);
    assert!(rendered.get("gpu_bytes").unwrap().as_u64().unwrap() > 0);
    assert_eq!(rendered.get("frame_count"), Some(&json::int(3)));
    assert_eq!(rendered.get("window_open"), Some(&json::bool(false)));
    let deadline = Instant::now() + Duration::from_millis(250);
    while let Some(remaining) = deadline.checked_duration_since(Instant::now()) {
        std::thread::park_timeout(remaining);
    }
    let idle = sandbox.status(&root);
    assert_eq!(idle.get("frame_count"), rendered.get("frame_count"));
    a.disconnect();
    b.disconnect();
    let detached = sandbox.wait_for_status(&root, |s| s.get("clients") == Some(&json::int(0)));
    assert_eq!(detached.get("gpu_bytes"), Some(&json::int(0)));
    let trace = json::object([
        ("cold", cold),
        ("rendered", rendered),
        ("idle", idle),
        ("detached", detached),
        ("narrow_px", json::int(i64::from(small))),
        ("wide_px", json::int(i64::from(large))),
    ]);
    fs::write(output("captures.json"), json::encode(&trace)).unwrap();
}

fn check_worker(sandbox: &Sandbox, root: &Path, before: &Value, error: &str) {
    let after = sandbox.status(root);
    assert_eq!(text(&after, "instance"), text(before, "instance"));
    assert_eq!(after.get("worker_pid"), before.get("worker_pid"));
    assert_eq!(after.get("window_open"), Some(&json::bool(false)));
    assert!(error.contains(text(&after, "last_render_error")), "{error}");
}

#[test]
fn failed_gpu_initialization_preserves_inspection_and_edits() {
    let mut sandbox = Sandbox::new();
    sandbox.vulkan_drivers = Some(sandbox.dir.join("no-driver.json").into_os_string());
    let root = project(&sandbox, "no-device", 3);
    let _backend = sandbox.backend(&root);
    let (mut client, token) = connect(&sandbox, &root);
    let before = sandbox.status(&root);
    let error = client.call("screenshot", dimensions()).unwrap_err();
    assert!(error.contains("Vulkan"), "{error}");
    check_worker(&sandbox, &root, &before, &error);
    let scene = read(&mut client);
    client
        .call("set_object", resize(&token, revision(&scene), 6))
        .unwrap();
    assert_eq!(size(&mut client), 6);
    client.disconnect();
}

#[test]
fn failed_gui_attach_preserves_the_worker_unsaved_scene_and_client() {
    let sandbox = Sandbox::new();
    let root = project(&sandbox, "lost-window", 3);
    let _backend = sandbox.backend(&root);
    let (mut client, token) = connect(&sandbox, &root);
    let base = revision(&read(&mut client));
    client.call("set_object", resize(&token, base, 5)).unwrap();
    let before = sandbox.status(&root);
    let error = process::run(
        sandbox
            .command(&root)
            .env("WAYLAND_DISPLAY", "wayland-does-not-exist")
            .args(["editor", "--project"])
            .arg(&root),
    )
    .unwrap_err();
    assert!(error.contains("cannot open editor display"), "{error}");
    check_worker(&sandbox, &root, &before, &error);
    assert_eq!(size(&mut client), 5);
    client
        .call("set_object", resize(&token, base + 1, 7))
        .unwrap();
    assert_eq!(size(&mut client), 7);
    client.disconnect();
}
