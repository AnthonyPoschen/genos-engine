//! The scene-load stall test, in its own file so lib.rs stays under its size ceiling.

#[test]
fn a_scene_load_returns_inside_the_pump_budget() {
    use std::sync::{Condvar, Mutex};
    use std::time::{Duration, Instant};
    fn wait_ms(ms: u64) {
        let pair = (Mutex::new(()), Condvar::new());
        let guard = pair
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let _ = pair.1.wait_timeout(guard, Duration::from_millis(ms));
    }
    let root = genos_scene_lib::repo_root();
    let entries = genos_scene_lib::load_dir(&genos_scene_lib::scenes_dir()).expect("scenes");
    let sponza = entries
        .iter()
        .find(|entry| entry.name == "sponza")
        .expect("sponza")
        .clone();
    let before = Instant::now();
    let sync = super::build_entry(&root, &sponza);
    let before_ms = before.elapsed().as_secs_f64() * 1000.0;
    println!("MEASURE before_load_stall_ms={before_ms:.1}");
    let absent = sync
        .as_ref()
        .err()
        .is_some_and(|err| super::gltf_bytes_absent(err));
    let log =
        std::fs::File::create(std::env::temp_dir().join("genos-stall-load.log")).expect("log");
    let mut app = super::App::open(entries, root, log).expect("app");
    let meter = genos_window::StallMeter::new();
    meter.mark();
    let begin = Instant::now();
    app.start_load("sponza").expect("begin");
    let begin_elapsed = begin.elapsed();
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        meter.mark();
        match app.take_load() {
            Ok(genos_debug::LoadPace::Pending) => {
                assert!(Instant::now() <= deadline, "scene load did not finish");
                wait_ms(16);
            }
            Ok(genos_debug::LoadPace::Ready) => break,
            Err(err) if super::gltf_bytes_absent(&err) || absent => {
                meter.mark();
                println!(
                    "MEASURE after_begin_ms={:.1} after_load_stall_ms={:.1} note=gltf bytes absent",
                    begin_elapsed.as_secs_f64() * 1000.0,
                    meter.longest_ms()
                );
                assert!(
                    begin_elapsed <= Duration::from_millis(100),
                    "begin_load blocked {begin_elapsed:?}"
                );
                assert!(
                    meter.longest_ms() <= genos_scene::EventLoopSettings::BUDGET_MS,
                    "poll stalled {:.1} ms",
                    meter.longest_ms()
                );
                return;
            }
            Err(err) => panic!("{err}"),
        }
    }
    meter.mark();
    println!(
        "MEASURE after_begin_ms={:.1} after_load_stall_ms={:.1}",
        begin_elapsed.as_secs_f64() * 1000.0,
        meter.longest_ms()
    );
    assert!(begin_elapsed <= Duration::from_millis(100));
    assert!(meter.longest_ms() <= genos_scene::EventLoopSettings::BUDGET_MS);
}
