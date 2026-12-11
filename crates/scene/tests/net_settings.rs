//! `Scene::net` is the networking settings value.

#![expect(clippy::expect_used, reason = "a test aborts when a fixture fails")]

use genos_net::NetSettings;
use genos_scene::{EngineSettings, Floor, Scene, Vec3};

#[test]
fn scene_net_settings_round_trip() {
    let mut scene = Scene::empty(Floor {
        position: Vec3::ZERO,
        half_x: 4.0,
        half_z: 4.0,
        color: [1.0, 1.0, 1.0],
    });
    assert_eq!(scene.net, NetSettings::default());
    EngineSettings::set_key(&mut scene.net, "snapshot_bytes", "1500").expect("bytes");
    EngineSettings::set_key(&mut scene.net, "net.link_loss_pct", "2").expect("loss");
    let text = EngineSettings::to_text(&scene.net);
    let back: NetSettings = EngineSettings::parse(&text).expect("parse");
    assert_eq!(back, scene.net);
    let kept = scene.replace_parts(Vec::new(), Vec::new(), Vec::new());
    assert_eq!(kept.net.snapshot_bytes, 1500, "a part swap keeps the value");
}
