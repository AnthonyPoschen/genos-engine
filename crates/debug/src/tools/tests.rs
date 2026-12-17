use std::collections::HashMap;

use genos_mcp::json::Value;

use genos_scene::MenuSettings;

use super::*;

/// Blocks this thread for ms (a receive that nothing sends to).
fn wait_ms(ms: u64) {
    let (_tx, rx) = std::sync::mpsc::channel::<()>();
    let _ = rx.recv_timeout(std::time::Duration::from_millis(ms));
}

fn stub_reference() -> Reference {
    Reference {
        image: Image {
            width: 1,
            height: 1,
            rgb: vec![0, 0, 0],
        },
        linear: vec![[0.0; 3]],
        hit: vec![true],
        spp: 1,
        seconds: 0.0,
        noise: 0.0,
        specular: None,
    }
}

fn stub_job(measure: bool, delay_ms: u64) -> RefJob {
    RefJob {
        cache: None,
        spp: 1,
        max_spp: 1,
        noise_target: 0.0,
        seconds: 0.0,
        block: 1,
        max_bounces: 1,
        triangles: false,
        geometry: "shapes",
        aov: Aov::Full,
        size: (1, 1),
        worker: Some(std::thread::spawn(move || {
            wait_ms(delay_ms);
            stub_reference()
        })),
        reference: None,
        frames_left: 0,
        shot: Some(Shot {
            look: Look::parse("full").unwrap(),
            ui: false,
        }),
        live: None,
        name: "reference".into(),
        prefix: None,
        grid: (1, 1),
        region: Region([0.0, 0.0, 1.0, 1.0]),
        paused: true,
        scene: None,
        legacy_display: true,
        timing: if measure {
            RefTiming::Measure
        } else {
            RefTiming::Interactive
        },
    }
}

/// Draws frames (draw i's picture is the byte i) until the job holds its
/// live picture and its trace. Returns the live byte and the frames drawn.
fn drive(job: &mut RefJob) -> (u8, u32) {
    let mut draws = 0u32;
    while job.live.is_none() || job.reference.is_none() {
        let img = Image {
            width: 1,
            height: 1,
            rgb: vec![u8::try_from(draws).unwrap_or(u8::MAX); 3],
        };
        job.on_draw(Some(&img));
        draws += 1;
        if job.reference.is_none() {
            wait_ms(5);
        }
        assert!(draws < 1000, "the reference job never finished");
    }
    (job.live.as_ref().unwrap().rgb[0], draws)
}

#[test]
fn view_parses_the_level0_voxel_mode() {
    let look = Look::parse("voxels").expect("voxels");
    assert_eq!(look.view.mode, ViewMode::Voxels);
    assert_eq!(look.name(), "voxels");
    assert!(Look::parse("not-a-view").unwrap_err().contains("voxels"));
}

#[test]
fn a_measured_reference_holds_the_requested_frame_whatever_the_trace_takes() {
    for delay_ms in [0, 40, 160] {
        let mut job = stub_job(true, delay_ms);
        assert_eq!(drive(&mut job), (0, 1), "trace delay {delay_ms} ms");
    }
}

/// Draws until the trace is held; the number of frames drawn.
fn drive_trace(job: &mut RefJob) -> u32 {
    let mut draws = 0u32;
    while job.reference.is_none() {
        job.on_draw(None);
        draws += 1;
        wait_ms(5);
        assert!(draws < 1000, "the trace never finished");
    }
    draws
}

#[test]
fn a_measured_trace_draws_one_frame_whatever_the_trace_takes() {
    for delay_ms in [0, 40, 160] {
        let mut job = stub_job(true, delay_ms);
        job.shot = None;
        assert_eq!(drive_trace(&mut job), 1, "trace delay {delay_ms} ms");
    }
}

#[test]
fn the_measure_argument_selects_measure_mode() {
    use genos_mcp::json::{object, Value};
    assert_eq!(ref_timing(&Args(&object([]))), Ok(RefTiming::Interactive));
    assert_eq!(
        ref_timing(&Args(&object([("measure", Value::Bool(true))]))),
        Ok(RefTiming::Measure)
    );
    assert_eq!(
        ref_timing(&Args(&object([("measure", Value::Bool(false))]))),
        Ok(RefTiming::Interactive)
    );
}

#[test]
fn an_interactive_reference_still_shows_the_frame_after_the_trace() {
    let mut job = stub_job(false, 160);
    let (live, draws) = drive(&mut job);
    assert!(
        draws > 1 && u32::from(live) == draws - 1,
        "live {live} after {draws} draws"
    );
}

#[test]
fn pause_holds_the_clock_until_a_step_is_requested() {
    let mut tools = Tools::new();
    tools.set_fixed_step(Some(DEFAULT_STEP));
    tools.pause();
    assert_eq!(tools.scene_dt(1.0), 0.0);
    tools.request_steps(1);
    let stepped = tools.scene_dt(1.0);
    assert!((stepped - DEFAULT_STEP).abs() < 1.0e-6);
    assert_eq!(tools.scene_dt(1.0), 0.0);
}

#[test]
fn a_capture_leaves_the_ui_out_unless_asked() {
    let tools = Tools::new();
    let plain = tools
        .shot_from(&Args(&genos_mcp::json::object([])), false)
        .unwrap();
    assert!(!plain.ui);
    assert!(
        tools
            .shot_from(&Args(&genos_mcp::json::object([])), true)
            .unwrap()
            .ui
    );
    let asked = tools
        .shot_from(
            &Args(&genos_mcp::json::object([(
                "ui",
                genos_mcp::json::bool(true),
            )])),
            false,
        )
        .unwrap();
    assert!(asked.ui);
    assert!(
        !tools
            .shot_from(
                &Args(&genos_mcp::json::object([(
                    "ui",
                    genos_mcp::json::bool(false)
                )])),
                true,
            )
            .unwrap()
            .ui
    );
    assert!(Tools::shot_ui(
        &Args(&genos_mcp::json::object([(
            "ui",
            genos_mcp::json::string("nope"),
        )])),
        false,
    )
    .is_err());
    assert!(!tools.show_capture_overlay(false));
    assert!(tools.show_capture_overlay(true));
    let mut tools = tools;
    tools.reading = Some(Shot {
        look: tools.look,
        ui: false,
    });
    assert!(!tools.show_capture_overlay(true));
    tools.reading = Some(Shot {
        look: tools.look,
        ui: true,
    });
    assert!(tools.show_capture_overlay(false));
    let capture = crate::commands::specs()
        .into_iter()
        .find(|spec| spec.name == "capture")
        .unwrap();
    assert!(capture.description.contains("ui"));
    assert!(capture.description.contains("default false"));
    let captures = crate::commands::specs()
        .into_iter()
        .find(|spec| spec.name == "captures")
        .unwrap();
    assert!(captures.description.contains("ui"));
    assert!(captures.description.contains("default false"));
}

#[test]
fn reflection_updates_report_water_reflections_and_crest_foam_in_json_and_text() -> Result<(), String> {
    let mut settings = genos_scene::ReflectionSettings::default();
    let args = genos_mcp::json::parse(r#"{"water_reflections":false,"crest_foam":true}"#)?;
    apply_reflection_update(&mut settings, &args)?;
    let reply = reflection_value(&settings.effective());
    assert_eq!(reply.get("water_reflections"), Some(&Value::Bool(false)));
    assert_eq!(reply.get("crest_foam"), Some(&Value::Bool(true)));
    let text = reply.get("text").and_then(Value::as_str).ok_or("missing settings text")?;
    assert!(text.lines().any(|line| line == "water_reflections=off"));
    assert!(text.lines().any(|line| line == "crest_foam=on"));
    let args = genos_mcp::json::parse(r#"{"text":"crest_foam=off"}"#)?;
    apply_reflection_update(&mut settings, &args)?;
    assert_eq!(reflection_value(&settings).get("crest_foam"), Some(&Value::Bool(false)));
    assert!(!settings.water_reflections);
    let args = genos_mcp::json::parse(r#"{"text":"water_reflections=on"}"#)?;
    apply_reflection_update(&mut settings, &args)?;
    assert!(settings.water_reflections);
    Ok(())
}

#[test]
fn a_fold_sent_with_a_tab_stays_in_collapsed() {
    let mut settings = MenuSettings::default();
    let args = genos_mcp::json::parse(r#"{"fold":"direct","tab":"GI"}"#).expect("json");
    apply_menu_update(&mut settings, &args).expect("update");
    assert_eq!(settings.tab, "GI");
    assert_eq!(settings.collapsed, vec!["direct".to_string()]);
    let text = settings.effective().to_text();
    assert!(text.contains("collapsed=direct"), "reply text was {text}");
    assert!(text.contains("tab=GI"), "{text}");
}

#[test]
fn solo_off_does_not_need_an_index() {
    let only = genos_mcp::json::parse(r#"{"solo_off":true}"#).expect("json");
    assert!(Tools::light_solo_off_is_complete(&Args(&only)).expect("solo_off"));
    let indexed = genos_mcp::json::parse(r#"{"solo_off":true,"index":1}"#).expect("json");
    assert!(!Tools::light_solo_off_is_complete(&Args(&indexed)).expect("index"));
    let added = genos_mcp::json::parse(r#"{"solo_off":true,"add":true}"#).expect("json");
    assert!(!Tools::light_solo_off_is_complete(&Args(&added)).expect("add"));
}

/// One present of the frame thread. `open` is the count `status` would
/// read at the start of the present, before this present completes.
fn present_wait(open: u64, left: &mut u32, accepted: u64) -> (u64, Option<Value>) {
    let frame = open + 1;
    (frame, frames_reply(frame, left, accepted))
}

#[test]
fn a_status_bracket_counts_the_present_already_in_flight() {
    // The 4070 capture: status read 309, wait(2) replied 312, the next
    // status read 312. The old require `after == before + 2` is false.
    let before = 309_u64;
    let mut open = before;
    open += 1;
    let accepted = open;
    let mut left = 2_u32;
    let (frame, reply) = present_wait(open, &mut left, accepted);
    assert!(reply.is_none());
    open = frame;
    let (frame, reply) = present_wait(open, &mut left, accepted);
    let reply = reply.expect("wait finished");
    assert_eq!(reply.get("accepted").and_then(Value::as_u64), Some(310));
    assert_eq!(reply.get("frame").and_then(Value::as_u64), Some(312));
    assert_eq!(frame, 312);
    assert_ne!(frame, before + 2);
    assert_eq!(frame, accepted + 2);
}

#[test]
fn an_extra_present_before_wait_is_accepted_widens_the_status_bracket() {
    let before = 309_u64;
    let mut open = before + 2;
    let accepted = open;
    let mut left = 2_u32;
    let (frame, reply) = present_wait(open, &mut left, accepted);
    assert!(reply.is_none());
    open = frame;
    let (frame, reply) = present_wait(open, &mut left, accepted);
    let reply = reply.expect("wait finished");
    assert_eq!(reply.get("frame").and_then(Value::as_u64), Some(before + 4));
    assert_eq!(
        reply.get("frame").and_then(Value::as_u64),
        reply.get("accepted").and_then(Value::as_u64).map(|n| n + 2)
    );
    assert_eq!(frame, before + 4);
}

fn pixel(frame: u64) -> Image {
    Image {
        width: 1,
        height: 1,
        rgb: vec![u8::try_from(frame).unwrap_or(255), 0, 0],
    }
}

fn full_look() -> Look {
    Look::parse("full").unwrap()
}

#[test]
fn the_settle_tail_saves_the_present_two_after_settle() {
    let dir = std::env::temp_dir().join(format!("genos-settle-tail-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("room-a-live.png");
    let mut left = 900_u32;
    let mut quiet = 0_u32;
    let mut frames = 0_u32;
    let mut wall = 0.0_f64;
    let mut capture = Some(FrameCapture {
        path: Some(path.clone()),
        size: None,
        look: full_look(),
        ui: false,
    });
    let mut hold = None;
    let mut captures = HashMap::new();
    let mut frame = 20_u64;
    let mut saved = None;
    for step in 0..8 {
        let settled_now = step >= 2;
        let still = if settled_now { step - 1 } else { 0usize };
        let due = hold
            .as_ref()
            .is_some_and(|hold: &SettleHold| hold.left == 1);
        frame += 1;
        let image = due.then(|| pixel(frame));
        let reply = settle_on_present(
            frame,
            image.as_ref(),
            settled_now,
            u32::try_from(still).unwrap_or(0),
            1.0,
            &mut left,
            &mut quiet,
            3,
            &mut frames,
            &mut wall,
            Some(2),
            &mut capture,
            &mut hold,
            &mut captures,
        );
        if let Some(reply) = reply {
            saved = Some((frame, reply.expect("tail")));
            break;
        }
    }
    let (saved_frame, reply) = saved.expect("the tail replies");
    assert_eq!(reply.get("settled").and_then(Value::as_bool), Some(true));
    assert_eq!(reply.get("frames").and_then(Value::as_u64), Some(5));
    assert_eq!(reply.get("settled_frame").and_then(Value::as_u64), Some(25));
    assert_eq!(reply.get("frame").and_then(Value::as_u64), Some(27));
    assert_eq!(saved_frame, 27);
    assert_eq!(reply.get("captured").and_then(Value::as_bool), Some(true));
    assert_eq!(reply.get("still_frames").and_then(Value::as_u64), Some(3));
    let loaded = Image::load(&path).expect("png");
    let byte = u8::try_from(saved_frame).unwrap();
    assert_eq!(loaded.rgb, vec![byte, 0, 0]);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_missing_tail_pixel_is_not_replaced_by_the_next_present() {
    let mut left = 900_u32;
    let mut quiet = 0_u32;
    let mut frames = 0_u32;
    let mut wall = 0.0_f64;
    let mut capture = Some(FrameCapture {
        path: Some(std::path::PathBuf::from("missing.png")),
        size: None,
        look: full_look(),
        ui: false,
    });
    let mut hold = None;
    let mut captures = HashMap::new();
    let mut frame = 0_u64;
    let mut saw_missing = false;
    for _step in 0..6 {
        frame += 1;
        let due = hold
            .as_ref()
            .is_some_and(|hold: &SettleHold| hold.left == 1);
        let image = (!due).then(|| pixel(frame));
        let reply = settle_on_present(
            frame,
            image.as_ref(),
            true,
            3,
            1.0,
            &mut left,
            &mut quiet,
            1,
            &mut frames,
            &mut wall,
            Some(2),
            &mut capture,
            &mut hold,
            &mut captures,
        );
        if let Some(reply) = reply {
            let err = reply.expect_err("missing pixels");
            assert!(err.contains("missing capture"), "{err}");
            assert!(err.contains(&frame.to_string()), "{err}");
            saw_missing = true;
            break;
        }
    }
    assert!(saw_missing);
    assert!(!std::path::Path::new("missing.png").exists());
    frame += 1;
    let late = pixel(frame);
    let reply = settle_on_present(
        frame,
        Some(&late),
        true,
        3,
        1.0,
        &mut left,
        &mut quiet,
        1,
        &mut frames,
        &mut wall,
        Some(2),
        &mut capture,
        &mut hold,
        &mut captures,
    );
    let err = reply.expect("job still held").expect_err("no later save");
    assert!(err.contains("is not settled frame"), "{err}");
    assert!(!std::path::Path::new("missing.png").exists());
}

#[test]
fn a_capture_rejects_a_past_present_and_a_later_stand_in() {
    assert!(capture_at(10, Some(10))
        .unwrap_err()
        .contains("already presented"));
    assert!(capture_at(10, Some(9))
        .unwrap_err()
        .contains("already presented"));
    assert_eq!(capture_at(10, Some(12)).unwrap(), Some(12));
    assert_eq!(capture_at(10, None).unwrap(), None);

    let dir = std::env::temp_dir().join(format!("genos-capture-at-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("shot.png");
    let shot = Shot {
        look: full_look(),
        ui: false,
    };
    let mut got = Vec::new();
    let then = Then::Save {
        paths: vec![Some(path.clone())],
        names: vec![None],
        size: None,
        region: Region::default(),
    };
    let mut captures = HashMap::new();
    let mut used = false;
    let early = pixel(11);
    assert!(shots_on_present(
        11,
        Some(&early),
        &mut used,
        &[shot],
        &mut got,
        &then,
        Some(12),
        &mut captures,
    )
    .is_none());
    assert!(!path.exists());
    used = false;
    let due = read_this_draw(
        11,
        &Job::Shots {
            shots: vec![shot],
            got: Vec::new(),
            then: Then::Save {
                paths: vec![Some(path.clone())],
                names: vec![None],
                size: None,
                region: Region::default(),
            },
            at: Some(12),
        },
    );
    assert!(due.is_some());
    let exact = pixel(12);
    let saved = shots_on_present(
        12,
        Some(&exact),
        &mut used,
        &[shot],
        &mut got,
        &then,
        Some(12),
        &mut captures,
    )
    .expect("target present")
    .expect("saved");
    assert_eq!(saved.get("frame").and_then(Value::as_u64), Some(12));
    let loaded = Image::load(&path).unwrap();
    assert_eq!(loaded.rgb, vec![12, 0, 0]);

    let mut got = Vec::new();
    let mut used = false;
    let missing = shots_on_present(
        14,
        None,
        &mut used,
        &[shot],
        &mut got,
        &then,
        Some(14),
        &mut captures,
    )
    .expect("missing")
    .expect_err("no pixels");
    assert!(missing.contains("missing capture at frame 14"), "{missing}");
    let mut got = Vec::new();
    let mut used = false;
    let later = pixel(15);
    let wrong = shots_on_present(
        15,
        Some(&later),
        &mut used,
        &[shot],
        &mut got,
        &then,
        Some(14),
        &mut captures,
    )
    .expect("past the target")
    .expect_err("not the scheduled present");
    assert!(wrong.contains("is not scheduled frame 14"), "{wrong}");
    let loaded = Image::load(&path).unwrap();
    assert_eq!(loaded.rgb, vec![12, 0, 0]);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Queue `call` only after `opened` is sent. The frame thread has already
/// taken this present, which is the gap a later `wait` cannot close.
fn call_after(opened: &std::sync::mpsc::Receiver<()>, args: Value) -> Result<Value, String> {
    let _ = opened.recv();
    genos_mcp::command::call("wait", args, std::time::Duration::from_secs(5))
}

fn take_until_job(tools: &mut Tools) -> bool {
    for _ in 0..100_000 {
        let before = tools.jobs.len();
        tools.accept_commands(None);
        if tools.jobs.len() > before {
            return true;
        }
        std::thread::yield_now();
    }
    false
}

/// One present after its `take`. The offered byte is the present being
/// drawn (`frame + 1`). `apply_present` keeps it only when `arm_readback`
/// asked, then numbers that same present.
fn draw(tools: &mut Tools, settled_now: bool, still: u32, device_read_back: bool) {
    let upcoming = tools.frame + 1;
    tools.arm_readback();
    let offered = device_read_back.then(|| pixel(upcoming));
    tools.apply_present(offered, settled_now, still, 1.0, None, None);
}

/// The command queue is process-wide. Tests that take it hold this for
/// the whole run so one does not answer the other's call.
fn script_queue() -> std::sync::MutexGuard<'static, ()> {
    static QUEUE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    match QUEUE.lock() {
        Ok(guard) => guard,
        Err(poison) => poison.into_inner(),
    }
}

/// The byte is the present the boundary is drawing. It is a synthetic
/// fixture, not a photographed room and not a physical grade.
#[test]
fn the_present_boundary_pairs_the_read_back_with_the_saved_frame() {
    let _queue = script_queue();
    let mut tools = Tools::new();
    tools.frame = 309;
    let (open_tx, open_rx) = std::sync::mpsc::channel();
    let worker = std::thread::spawn(move || {
        call_after(&open_rx, genos_mcp::json::object([("frames", genos_mcp::json::int(2))]))
    });
    tools.accept_commands(None);
    let before = tools.frame;
    let _ = open_tx.send(());
    draw(&mut tools, false, 0, true);
    assert_eq!(tools.frame, before + 1);
    assert!(take_until_job(&mut tools), "wait was not taken");
    assert_eq!(tools.frame, before + 1);
    draw(&mut tools, false, 0, true);
    tools.accept_commands(None);
    draw(&mut tools, false, 0, true);
    let reply = worker.join().unwrap().unwrap();
    assert_eq!(reply.get("accepted").and_then(Value::as_u64), Some(310));
    assert_eq!(reply.get("frame").and_then(Value::as_u64), Some(312));
    assert_ne!(
        reply.get("frame").and_then(Value::as_u64),
        Some(before + 2)
    );

    let dir = std::env::temp_dir().join(format!("genos-present-boundary-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let shot = dir.join("room-a-live.png");
    tools.frame = 0;
    tools.out_dir = dir.clone();
    let (open_tx, open_rx) = std::sync::mpsc::channel();
    let worker = std::thread::spawn(move || {
        let _ = open_rx.recv();
        genos_mcp::command::call(
            "wait_settled",
            genos_mcp::json::object([
                ("timeout_frames", genos_mcp::json::int(30)),
                ("quiet_frames", genos_mcp::json::int(1)),
                ("then_frames", genos_mcp::json::int(2)),
                ("path", genos_mcp::json::string("room-a-live.png")),
                ("width", genos_mcp::json::int(1)),
                ("height", genos_mcp::json::int(1)),
                ("ui", genos_mcp::json::bool(false)),
            ]),
            std::time::Duration::from_secs(5),
        )
    });
    let _ = open_tx.send(());
    assert!(take_until_job(&mut tools), "wait_settled was not taken");
    draw(&mut tools, true, 7, true);
    draw_taken(&mut tools, true, 7, true);
    draw_taken(&mut tools, true, 7, true);
    let saved = worker.join().unwrap().unwrap();
    let settled_frame = saved.get("settled_frame").and_then(Value::as_u64);
    let frame = saved.get("frame").and_then(Value::as_u64);
    assert_eq!(saved.get("captured").and_then(Value::as_bool), Some(true));
    assert_eq!(saved.get("frames").and_then(Value::as_u64), Some(1));
    assert_eq!(saved.get("still_frames").and_then(Value::as_u64), Some(7));
    assert_eq!(frame, settled_frame.map(|n| n + 2));
    let loaded = Image::load(&shot).unwrap();
    let byte = u8::try_from(frame.unwrap()).unwrap();
    assert_eq!(loaded.rgb, vec![byte, 0, 0]);
    assert_ne!(byte, u8::try_from(settled_frame.unwrap()).unwrap());

    let miss = dir.join("missing.png");
    tools.out_dir = dir.clone();
    let (open_tx, open_rx) = std::sync::mpsc::channel();
    let worker = std::thread::spawn(move || {
        let _ = open_rx.recv();
        genos_mcp::command::call(
            "wait_settled",
            genos_mcp::json::object([
                ("timeout_frames", genos_mcp::json::int(30)),
                ("quiet_frames", genos_mcp::json::int(1)),
                ("then_frames", genos_mcp::json::int(2)),
                ("path", genos_mcp::json::string("missing.png")),
                ("width", genos_mcp::json::int(1)),
                ("height", genos_mcp::json::int(1)),
                ("ui", genos_mcp::json::bool(false)),
            ]),
            std::time::Duration::from_secs(5),
        )
    });
    let _ = open_tx.send(());
    assert!(take_until_job(&mut tools), "missing wait_settled was not taken");
    draw(&mut tools, true, 7, false);
    draw_taken(&mut tools, true, 7, false);
    draw_taken(&mut tools, true, 7, false);
    let err = worker.join().unwrap().unwrap_err();
    assert!(err.contains("missing capture"), "{err}");
    assert!(!miss.exists());
    draw_taken(&mut tools, true, 7, true);
    assert!(!miss.exists());
    let _ = std::fs::remove_dir_all(&dir);
}

fn draw_taken(tools: &mut Tools, settled_now: bool, still: u32, device_read_back: bool) {
    tools.accept_commands(None);
    draw(tools, settled_now, still, device_read_back);
}

/// Settings text the capture catalogue resolves. This is `LightingSettings`
/// text, not a string written to satisfy the script's `contains` checks.
fn capture_settings_text() -> String {
    genos_scene::LightingSettings::preset(genos_scene::LightingPreset::High).to_text()
}

/// `wait_settled` was taken at the start of this present. Draw that present,
/// then later ones, until the real settle job replies. The offered byte is
/// the present being drawn. It is a synthetic fixture, not a room photograph.
fn drive_taken_settle(tools: &mut Tools) {
    let mut opening = true;
    for _ in 0..16 {
        if !opening {
            tools.accept_commands(None);
        }
        opening = false;
        let upcoming = tools.frame + 1;
        tools.arm_readback();
        tools.apply_present(Some(pixel(upcoming)), true, 7, 1.0, None, None);
        if tools.jobs.is_empty() {
            return;
        }
    }
    if let Some(running) = tools.jobs.pop() {
        genos_mcp::command::reply(
            running.id,
            Err("headless settle fixture ran out of presents".into()),
        );
    }
}

/// Headless answers for the commands this script sends. `wait_settled` is
/// the production job. `camera` uses the production argument parser and
/// `camera_value`. There is no renderer, so `status` and the lighting
/// pass counters are fixture values. The settings body is not.
fn serve_room_script(
    tools: &mut Tools,
    camera: &mut genos_scene::Camera,
    settings_text: &str,
    cmd: &genos_mcp::command::Pending,
) {
    let args = crate::value::Args(&cmd.args);
    let reply = match cmd.name.as_str() {
        "status" => Ok(crate::value::obj(vec![(
            "frame",
            crate::value::num(tools.frame as f64),
        )])),
        "time" => match (args.f64("fixed_dt"), args.bool("pause"), args.bool("real_time")) {
            (Ok(dt), Ok(_), Ok(_)) => Ok(crate::value::obj(vec![
                ("paused", Value::Bool(tools.paused)),
                ("fixed_dt", dt.map_or(Value::Null, crate::value::num)),
                ("frame", crate::value::num(tools.frame as f64)),
            ])),
            (Err(err), _, _) | (_, Err(err), _) | (_, _, Err(err)) => Err(err),
        },
        "view" => match args.str("mode") {
            Ok(Some(mode)) => match Look::parse(&mode) {
                Ok(look) => {
                    tools.look = look;
                    Ok(crate::value::obj(vec![(
                        "view",
                        crate::value::text(tools.look.name()),
                    )]))
                }
                Err(err) => Err(err),
            },
            Ok(None) => Ok(crate::value::obj(vec![(
                "view",
                crate::value::text(tools.look.name()),
            )])),
            Err(err) => Err(err),
        },
        "camera" => match (args.vec3("position"), args.f32("yaw"), args.f32("pitch")) {
            (Ok(position), Ok(yaw), Ok(pitch)) => {
                let pos = position.unwrap_or(camera.position);
                let yaw = yaw.unwrap_or(camera.yaw);
                let pitch = pitch.unwrap_or(camera.pitch);
                camera.set_pose(
                    pos,
                    yaw,
                    pitch.clamp(-genos_scene::PITCH_LIMIT, genos_scene::PITCH_LIMIT),
                );
                Ok(camera_value(camera))
            }
            (Err(err), _, _) | (_, Err(err), _) | (_, _, Err(err)) => Err(err),
        },
        "get_lighting_settings" => Ok(crate::value::obj(vec![
            ("text", crate::value::text(settings_text)),
            ("passes", crate::value::list(Vec::new())),
            ("post_ms_device", crate::value::num(0.0)),
            ("post_vram_device", crate::value::num(0.0)),
        ])),
        "wait" | "step" | "wait_settled" => match tools.frame_job(&cmd.name, &args, false) {
            Ok(Some(Step::Job(job))) => {
                tools.jobs.push(Running { id: cmd.id, job });
                drive_taken_settle(tools);
                return;
            }
            Ok(Some(Step::Reply(value))) => Ok(value),
            Ok(None) => Err(format!("{} is not a frame job", cmd.name)),
            Err(err) => Err(err),
        },
        other => Err(format!(
            "headless room-script fixture has no {other}"
        )),
    };
    genos_mcp::command::reply(cmd.id, reply);
}

/// Pid-scoped directory for one room-script test. Drop removes it, so a
/// failed assertion still clears the directory. `prepare` starts empty:
/// a missing directory is fine, and a leftover that cannot be removed
/// fails the test.
struct RoomScriptDir {
    path: std::path::PathBuf,
}

impl RoomScriptDir {
    fn prepare(path: std::path::PathBuf) -> Self {
        if let Err(err) = std::fs::remove_dir_all(&path) {
            assert_eq!(
                err.kind(),
                std::io::ErrorKind::NotFound,
                "could not empty room-script dir {}: {err}",
                path.display()
            );
        }
        std::fs::create_dir_all(&path).unwrap();
        Self { path }
    }
}

impl Drop for RoomScriptDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

struct HostRoomScript {
    ok: bool,
    result: String,
    report: String,
    seen: Vec<(String, Value)>,
    dir: RoomScriptDir,
}

/// The checked-in script through `run_script` and the commands it registers.
/// The settle job is the production one. Its saved byte is a fixture present,
/// not a room photograph and not a blotch grade.
fn run_room_script_on_host(label: &str, script: &std::path::Path) -> HostRoomScript {
    let _queue = script_queue();
    let dir = RoomScriptDir::prepare(std::env::temp_dir().join(format!(
        "genos-room-script-{label}-{}",
        std::process::id()
    )));
    let settings_text = capture_settings_text();
    let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::<(String, Value)>::new()));
    let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let fixture_seen = std::sync::Arc::clone(&seen);
    let fixture_stop = std::sync::Arc::clone(&stop);
    let fixture_text = settings_text;
    let fixture_dir = dir.path.clone();
    let fixture = std::thread::spawn(move || {
        let mut tools = Tools::new();
        tools.out_dir = fixture_dir;
        let mut camera = genos_scene::Camera::new(0.0, 0.0, 0.0);
        while !fixture_stop.load(std::sync::atomic::Ordering::SeqCst) {
            for cmd in genos_mcp::command::take_wait(std::time::Duration::from_millis(20))
                .unwrap_or_default() {
                match fixture_seen.lock() {
                    Ok(mut seen) => seen.push((cmd.name.clone(), cmd.args.clone())),
                    Err(poison) => poison
                        .into_inner()
                        .push((cmd.name.clone(), cmd.args.clone())),
                }
                serve_room_script(&mut tools, &mut camera, &fixture_text, &cmd);
            }
        }
    });
    let ok = crate::script::run_script(&crate::script::ScriptRun {
        script: script.to_path_buf(),
        report_dir: dir.path.clone(),
        trace: false,
    });
    stop.store(true, std::sync::atomic::Ordering::SeqCst);
    fixture.join().unwrap();
    let result = std::fs::read_to_string(dir.path.join("result.json")).unwrap();
    let report = std::fs::read_to_string(dir.path.join("report.md")).unwrap();
    let seen = match seen.lock() {
        Ok(seen) => seen.clone(),
        Err(poison) => poison.into_inner().clone(),
    };
    HostRoomScript {
        ok,
        result,
        report,
        seen,
        dir,
    }
}

fn room_blotch_path() -> std::path::PathBuf {
    let script = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/stress/scripts/room_blotch.rhai");
    let script = script.canonicalize().unwrap();
    assert!(
        script.ends_with("examples/stress/scripts/room_blotch.rhai"),
        "{}",
        script.display()
    );
    script
}

fn replace_once(text: &str, from: &str, to: &str) -> String {
    assert_eq!(
        text.matches(from).count(),
        1,
        "expected one occurrence of {from}"
    );
    text.replacen(from, to, 1)
}

fn write_room_script(label: &str, text: &str) -> RoomScriptDir {
    let dir = RoomScriptDir::prepare(std::env::temp_dir().join(format!(
        "genos-room-script-src-{label}-{}",
        std::process::id()
    )));
    std::fs::write(dir.path.join("script.rhai"), text).unwrap();
    dir
}

fn assert_room_eye(args: &Value, yaw: f64) {
    let eyes = [0.664_f64, 1.699, 9.629];
    let position = args.get("position").and_then(Value::as_array).unwrap();
    assert_eq!(position.len(), eyes.len(), "eye {position:?}");
    for (got, want) in position.iter().zip(eyes) {
        let got = got.as_f64().unwrap();
        assert!((got - want).abs() < 1.0e-9, "eye {got} {want}");
    }
    let got_yaw = args.get("yaw").and_then(Value::as_f64).unwrap();
    let got_pitch = args.get("pitch").and_then(Value::as_f64).unwrap();
    assert!((got_yaw - yaw).abs() < 1.0e-9, "yaw {got_yaw} {yaw}");
    assert!((got_pitch - -0.12).abs() < 1.0e-9, "pitch {got_pitch}");
}

/// The checked-in room script, through `run_script`'s engine. Earlier
/// harness tests read that file as text or drove a Rust helper, so a
/// name the function cannot see stayed green. Rhai functions do not
/// close over an outer `let` or a bare `const`.
///
/// Both poses request the capture the script requires: a path, two frames
/// after settle, and `captured=true`. The saved file is the fixture present.
#[test]
fn the_checked_in_room_script_runs_both_poses_through_the_host() {
    let script = room_blotch_path();
    let run = run_room_script_on_host("checked-in", &script);
    assert!(run.ok, "{}", run.result);
    let names: Vec<&str> = run.seen.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(
        names,
        [
            "status",
            "time",
            "view",
            "camera",
            "wait_settled",
            "get_lighting_settings",
            "camera",
            "wait_settled",
            "get_lighting_settings",
        ]
    );
    let cameras: Vec<&Value> = run
        .seen
        .iter()
        .filter(|(name, _)| name == "camera")
        .map(|(_, args)| args)
        .collect();
    let yaws = [-0.679_f64, -36.0 * 0.017_453_3];
    for (args, yaw) in cameras.iter().zip(yaws) {
        assert_room_eye(args, yaw);
    }
    for (_, args) in run.seen.iter().filter(|(name, _)| name == "wait_settled") {
        assert_eq!(args.get("timeout_frames").and_then(Value::as_i64), Some(900));
        assert_eq!(args.get("then_frames").and_then(Value::as_i64), Some(2));
        assert_eq!(args.get("width").and_then(Value::as_i64), Some(320));
        assert_eq!(args.get("height").and_then(Value::as_i64), Some(180));
    }
    let paths: Vec<&str> = run
        .seen
        .iter()
        .filter(|(name, _)| name == "wait_settled")
        .filter_map(|(_, args)| args.get("path").and_then(Value::as_str))
        .collect();
    assert_eq!(paths, ["room-a-live.png", "room-b-live.png"]);
    let settings_text = capture_settings_text();
    for name in ["room-a", "room-b"] {
        let resolved =
            std::fs::read_to_string(run.dir.path.join(format!("resolved-{name}.txt"))).unwrap();
        assert_eq!(resolved, settings_text);
        assert!(resolved.contains("cone_cascades=1"));
        assert!(run.dir.path.join(format!("{name}-live.png")).is_file());
    }
    assert!(run.report.contains("schedule pose=room-a"));
    assert!(run.report.contains("schedule pose=room-b"));
    assert!(run.report.contains("captured=true"));
}

/// `shoot` still names `eye`, and the outer `let eye` is still there.
/// The parameter and the call argument are gone, which is the miss that
/// reached a device as `Variable not found: eye`.
#[test]
fn an_undeclared_eye_inside_shoot_fails_the_room_script() {
    let text = std::fs::read_to_string(room_blotch_path()).unwrap();
    let text = replace_once(
        &text,
        "fn shoot(name, yaw, eye, pitch)",
        "fn shoot(name, yaw, pitch)",
    );
    let text = replace_once(
        &text,
        "shoot(\"room-a\", -0.679, eye, pitch);",
        "shoot(\"room-a\", -0.679, pitch);",
    );
    let text = replace_once(
        &text,
        "shoot(\"room-b\", -36.0 * 0.0174533, eye, pitch);",
        "shoot(\"room-b\", -36.0 * 0.0174533, pitch);",
    );
    assert!(text.contains("let eye = [0.664, 1.699, 9.629];"));
    assert!(text.contains("position: eye"));
    let script = write_room_script("undeclared-eye", &text);
    let run = run_room_script_on_host("undeclared-eye", &script.path.join("script.rhai"));
    assert!(!run.ok, "{}", run.result);
    assert!(
        run.result.contains("Variable not found: eye"),
        "{}",
        run.result
    );
    let names: Vec<&str> = run.seen.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(names, ["status", "time", "view"]);
    assert!(!run.dir.path.join("room-a-live.png").is_file());
    assert!(!run.report.contains("captured=true"));
}

/// The tail and the size stay. The path the contract saves is gone, so
/// the registered `wait_settled` rejects the call before any present is saved.
#[test]
fn a_room_script_without_its_capture_path_fails() {
    let text = std::fs::read_to_string(room_blotch_path()).unwrap();
    let text = replace_once(
        &text,
        "timeout_frames: 900,\n        then_frames: 2,\n        path: `${name}-live.png`,\n        width: 320,\n        height: 180",
        "timeout_frames: 900,\n        then_frames: 2,\n        width: 320,\n        height: 180",
    );
    assert!(text.contains("require(settled.captured == true, `missing-capture ${name}`)"));
    assert!(!text.contains("path: `${name}-live.png`"));
    let script = write_room_script("missing-capture", &text);
    let run = run_room_script_on_host("missing-capture", &script.path.join("script.rhai"));
    assert!(!run.ok, "{}", run.result);
    assert!(
        run.result.contains("wait_settled capture needs a path"),
        "{}",
        run.result
    );
    let names: Vec<&str> = run.seen.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(
        names,
        ["status", "time", "view", "camera", "wait_settled"]
    );
    let camera = run
        .seen
        .iter()
        .find(|(name, _)| name == "camera")
        .map(|(_, args)| args)
        .unwrap();
    assert_room_eye(camera, -0.679);
    let settle = run
        .seen
        .iter()
        .find(|(name, _)| name == "wait_settled")
        .map(|(_, args)| args)
        .unwrap();
    assert!(settle.get("path").is_none());
    assert_eq!(settle.get("then_frames").and_then(Value::as_i64), Some(2));
    assert_eq!(settle.get("width").and_then(Value::as_i64), Some(320));
    assert_eq!(settle.get("height").and_then(Value::as_i64), Some(180));
    assert!(!run.dir.path.join("room-a-live.png").is_file());
    assert!(!run.report.contains("captured=true"));
}
