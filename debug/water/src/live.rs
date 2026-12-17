//! The water worker owns the interacting bodies. It never touches the window or Vulkan.
use super::{picture, sound::Acoustics, Mode, Options, Trial, DT};
use genos_audio::environment::LiveAudio;
use genos_physics::water::{WaterAppearance, WaterRequest, WaterThread};
use genos_render::WaterFrame;

#[derive(Clone, PartialEq)]
pub(super) struct Input {
    pub options: Options,
    pub extent: [u32; 2],
    pub look: Option<WaterAppearance>,
    pub forces: (f32, f32),
    audio_generation: u64,
    audio_paused: bool,
}

pub(super) struct Snapshot {
    pub trial: Trial,
    pub picture: WaterFrame,
}

pub(super) fn request(options: &Options, extent: [u32; 2]) -> WaterRequest<Input> {
    WaterRequest {
        input: Input {
            options: options.clone(),
            extent,
            look: None,
            forces: (options.thrust, options.turn),
            audio_generation: 0,
            audio_paused: false,
        },
        generation: 0,
        paused: false,
        stop_at: options.steps,
    }
}

pub(super) fn playback(request: &mut WaterRequest<Input>, restart: bool, paused: bool) {
    if restart {
        request.generation += 1;
    }
    request.paused = paused;
    request.input.audio_generation = request.generation;
    request.input.audio_paused = paused;
}

pub(super) fn start(
    mut trial: Trial,
    request: WaterRequest<Input>,
) -> Result<WaterThread<Input, Box<Snapshot>>, String> {
    let mut models = None;
    let options = &request.input.options;
    let mut sound = (options.mode == Mode::Play && !options.screenshot)
        .then(|| LiveAudio::project(options.audio_bank.as_deref()))
        .flatten()
        .map(|output| (output, Acoustics::new(&trial)));
    WaterThread::start(request, move |input, batch| {
        let opts = &input.options;
        if batch.reset {
            trial = Trial::new(opts)?;
            models = None;
            if let Some((_, scene)) = &mut sound {
                *scene = Acoustics::new(&trial);
            }
        }
        let mut capture = |trial: &mut Trial, dt| {
            let velocity = trial.set_view(opts);
            if let Some((output, scene)) = &mut sound {
                let (frame, env) = scene.sample(trial, velocity, input.forces.0);
                output.update(input.audio_generation, dt, frame, env);
            }
        };
        if batch.reset {
            capture(&mut trial, 0.0);
        } else if batch.steps == 0 {
            trial.set_view(opts);
        }
        for _ in 0..batch.steps {
            trial.tick(input.forces.0, input.forces.1);
            capture(&mut trial, DT);
        }
        if let Some((output, _)) = &sound {
            let silent = input.audio_paused || opts.steps == Some(batch.tick);
            if silent || batch.steps > 0 {
                output.mute(silent);
            }
        }
        debug_assert_eq!(trial.ticks, batch.tick);
        let (world, first) = match &mut models {
            Some(pair) => pair,
            None => models.insert(picture::models(&trial)?),
        };
        let look = input
            .look
            .or_else(|| trial.scene.water.appearance(0))
            .ok_or("missing water region")?;
        world.scene.water.set_appearance(0, look)?;
        picture::update(world, *first, &trial, opts);
        Ok(Box::new(Snapshot {
            picture: WaterFrame::prepare(world.clone(), trial.camera.clone(), input.extent),
            trial: trial.clone(),
        }))
    })
}

/// Stop consuming frames for 250 ms while the boat keeps moving. Compare
/// every received state with the ordinary serial solver at exactly its tick.
pub(super) fn check() -> Result<(), String> {
    for scene in ["river", "lake", "ocean"] {
        stalled_renderer(scene)?;
    }
    Ok(())
}

fn stalled_renderer(scene: &str) -> Result<(), String> {
    use std::time::{Duration, Instant};
    let options = Options {
        scene: scene.into(),
        steps: Some(36),
        thrust: 4500.0,
        turn: 230.0,
        second: Some(0.6),
        view: "surface".into(),
        ..Options::default()
    };
    let mut serial = Trial::new(&options)?;
    let input = request(&options, [1152, 648]);
    let worker = start(serial.clone(), input.clone())?;
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut stalled_at = None;
    let mut advanced = 0;
    let mut polls = Vec::new();
    let mut work = Vec::new();
    let mut last = None;
    while Instant::now() < deadline {
        let start = Instant::now();
        if worker.refresh(&input, &mut last)? {
            polls.push(start.elapsed().as_nanos());
            let update = last.as_ref().ok_or("missing frame")?;
            work.push(update.compute.as_nanos());
            let frame = &update.frame;
            while serial.ticks < update.tick {
                serial.tick(options.thrust, options.turn);
            }
            serial.set_view(&options);
            let picture = &frame.picture;
            if frame.trial.metrics()? != serial.metrics()?
                || picture.camera().physics != serial.camera.physics
                || picture.camera().position != serial.camera.position
                || picture.world().scene.water_seconds.to_bits()
                    != serial.scene.water_seconds.to_bits()
                || picture.vertex_count() == 0
            {
                return Err(format!(
                    "{scene}: water frame diverged at tick {}",
                    update.tick
                ));
            }
            if let Some(before) = stalled_at {
                if advanced == 0 {
                    advanced = update.tick - before;
                }
            } else if update.tick >= 3 {
                stalled_at = Some(update.tick);
                let resume = Instant::now() + Duration::from_millis(250);
                while let Some(left) = resume.checked_duration_since(Instant::now()) {
                    std::thread::park_timeout(left);
                }
            }
            if options.steps == Some(update.tick) {
                if advanced < 2 || update.replaced == 0 {
                    return Err(format!("{scene}: no progress while rendering stopped"));
                }
                polls.sort_unstable();
                work.sort_unstable();
                println!(
                    r#"{{"scene":"{scene}","stall_ms":250,"ticks_during_stall":{advanced},"replaced":{},"updates":{},"handoff_median_ns":{},"worker_median_ns":{},"matched":true,"last":{}}}"#,
                    update.replaced,
                    polls.len(),
                    polls[polls.len() / 2],
                    work[work.len() / 2],
                    serial.metrics()?
                );
                return Ok(());
            }
        }
        // Simulate a 120 Hz consumer. Production draws never park here.
        std::thread::park_timeout(Duration::from_millis(8));
    }
    Err(format!("{scene}: timed out waiting for the water thread"))
}

#[test]
fn boat_and_camera_match_serial_after_a_render_stall() -> Result<(), String> {
    check()
}

#[test]
fn paused_changes_rebuild_the_picture_without_advancing_the_hull() -> Result<(), String> {
    use std::time::{Duration, Instant};
    let mut req = request(&Options::default(), [1152, 648]);
    playback(&mut req, false, true);
    let worker = start(Trial::new(&req.input.options)?, req.clone())?;
    let mut current = None;
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut next = |req: &WaterRequest<Input>, tick| {
        worker.submit(req)?;
        while Instant::now() < deadline {
            if worker.refresh(req, &mut current)? {
                let update = current.as_ref().ok_or("missing live frame")?;
                if update.tick == tick {
                    assert_eq!(update.generation, req.generation);
                    let frame = &update.frame;
                    let picture = &frame.picture;
                    assert_eq!(picture.extent(), req.input.extent);
                    assert_eq!(
                        !picture.world().water_motions.is_empty(),
                        req.input.options.wake
                    );
                    if let Some(look) = req.input.look {
                        assert_eq!(picture.world().scene.water.appearance(0), Some(look));
                    }
                    assert_eq!(frame.trial.wind, req.input.options.wind);
                    return frame.trial.metrics();
                }
            }
            std::thread::park_timeout(Duration::from_millis(1));
        }
        Err("timed out waiting for updated view".into())
    };
    next(&req, 0)?;
    playback(&mut req, true, true);
    req.input.options.scene = "ocean".into();
    req.input.options.wind = Some(super::WindSea {
        speed: 19.0,
        heading_degrees: 90.0,
        fetch: 6500.0,
    });
    req.input.forces = (4500.0, 230.0);
    next(&req, 0)?;
    playback(&mut req, false, false);
    req.stop_at = Some(16);
    let moving = next(&req, 16)?;
    playback(&mut req, false, true);
    req.input.extent = [800, 600];
    req.input.options.view = "surface".into();
    req.input.options.wake = false;
    req.input.look = Some(WaterAppearance {
        color: [0.1, 0.55, 0.44],
        clarity: 0.65,
    });
    assert_eq!(next(&req, 16)?, moving);
    Ok(())
}
