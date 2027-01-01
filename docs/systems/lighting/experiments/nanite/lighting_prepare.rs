use genos_render::World;
use genos_scene::{Floor, Scene, Vec3};
use std::time::Instant;
fn main() {
    let path = std::env::args().nth(1).unwrap();
    for _ in 0..8 {
        let mut world = World::from_scene(Scene::empty(Floor {
            position: Vec3::ZERO,
            half_x: 20.,
            half_z: 20.,
            color: [0.6; 3],
        }));
        let s = Instant::now();
        let model = genos_load::load_gltf_file(std::path::Path::new(&path)).unwrap();
        let load = s.elapsed();
        world.add_landscape(&model);
        println!(
            "{} {} {}",
            load.as_micros(),
            (s.elapsed() - load).as_micros(),
            s.elapsed().as_micros()
        );
        std::hint::black_box(&world);
        eprintln!(
            "{}",
            std::fs::read_to_string("/proc/self/status")
                .unwrap()
                .lines()
                .find(|s| s.starts_with("VmHWM"))
                .unwrap()
        );
    }
}
