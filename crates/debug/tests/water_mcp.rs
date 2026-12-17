use std::time::Duration;

use genos_debug::{Ctx, Tools};
use genos_mcp::{command, json};
use genos_render::Renderer;
use genos_scene::{Camera, Floor, Scene, Vec3};
use genos_window::{Lifecycle, Window};

#[test]
fn water_sample_uses_the_camera_or_an_explicit_point_in_an_open_scene() -> Result<(), String> {
    let mut window = Window::open_proof(320, 180)?;
    let frame = window.pump();
    let (renderer, permit) =
        Renderer::open(window.display, window.surface, frame.width, frame.height)?;
    let mut owner = Lifecycle::new(window, renderer, permit);
    let mut tools = Tools::new();
    let mut camera = Camera::opening();
    camera.set_pose(Vec3::new(1.0, 4.0, 1.0), 0.0, 0.0);
    let mut scene = Scene::empty(Floor {
        position: Vec3::ZERO,
        half_x: 10.0,
        half_z: 10.0,
        color: [0.5; 3],
    });
    let mut other = scene.clone();
    other.water.add_ocean(11.0, 30.0, vec![])?;
    genos_mcp::open_scenes::publish("lake", vec![("sea".into(), other)]);
    scene.water.add_lake(
        vec![[0.0, 0.0], [6.0, 0.0], [6.0, 6.0], [0.0, 6.0]],
        3.0,
        2.0,
    )?;
    scene.water_seconds = 8.0;
    let name = command::resolve("scene.water_sample").ok_or("missing command")?;
    let worker = std::thread::spawn(move || -> Result<(), String> {
        let request =
            |args: &str| command::call(&name, json::parse(args)?, Duration::from_secs(10));
        let eye = request("{}")?;
        assert_eq!(eye.get("immersion"), Some(&json::float(-1.0)));
        assert_eq!(eye.get("seconds"), Some(&json::float(8.0)));
        let shore = request(r#"{"x":9,"y":1,"z":9}"#)?;
        assert_eq!(shore.get("hit"), Some(&json::bool(false)));
        let sea = request(r#"{"scene":"sea","x":9,"y":10.75,"z":9,"seconds":2}"#)?;
        assert_eq!(sea.get("immersion"), Some(&json::float(0.25)));
        assert_eq!(sea.get("seconds"), Some(&json::float(2.0)));
        assert!(request(r#"{"x":9,"z":9}"#).is_err_and(|reason| reason.contains("x, y and z")));
        Ok(())
    });
    while !worker.is_finished() {
        tools.before_draw(&mut Ctx {
            renderer: &mut owner.device,
            camera: &mut camera,
            host: &mut scene,
        });
        std::thread::yield_now();
    }
    worker.join().map_err(|_| "water query thread failed")?
}
