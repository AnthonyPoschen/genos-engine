//! `Scene::jobs` is the scheduler settings value.

#![expect(clippy::expect_used, reason = "a test aborts when a fixture fails")]

use genos_jobs::{JobSettings, Order};
use genos_scene::{EngineSettings, Floor, Scene, Vec3};

fn scene() -> Scene {
    Scene::empty(Floor {
        position: Vec3::ZERO,
        half_x: 4.0,
        half_z: 4.0,
        color: [1.0, 1.0, 1.0],
    })
}

#[test]
fn scene_job_settings_round_trip() {
    let mut scene = scene();
    assert_eq!(scene.jobs, JobSettings::low());
    assert_eq!(scene.jobs.workers, 3);
    assert_eq!(scene.jobs.order, Order::Parallel);
    let text = EngineSettings::to_text(&scene.jobs);
    scene.jobs = JobSettings::parse(&text).expect("parse");
    assert_eq!(EngineSettings::to_text(&scene.jobs), text);
    scene.jobs.set_key("workers", "0").expect("workers");
    scene.jobs.set_key("order", "serial").expect("order");
    scene.jobs.set_key("slack", "off").expect("slack");
    assert_eq!(scene.jobs.workers, 0);
    assert_eq!(scene.jobs.order, Order::Serial);
    assert!(!scene.jobs.slack);
    assert_eq!(scene.jobs.frame_budget_ms.to_bits(), 6.0_f32.to_bits());
    let kept = scene.replace_parts(Vec::new(), Vec::new(), Vec::new());
    assert_eq!(kept.jobs, scene.jobs);
    assert_ne!(kept.jobs, JobSettings::low());
}
