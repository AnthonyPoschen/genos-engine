use genos_physics::water::{WaterRequest, WaterThread};
use std::sync::mpsc;
use std::time::{Duration, Instant};

fn request() -> WaterRequest<u32> {
    WaterRequest {
        generation: 0,
        input: 1,
        paused: false,
        stop_at: Some(8),
    }
}

#[test]
fn the_frame_can_poll_while_water_is_blocked_and_a_reset_supersedes_it() -> Result<(), String> {
    let (entered, ready) = mpsc::channel();
    let (release, wait) = mpsc::channel();
    let mut control = request();
    let worker = WaterThread::start(control.clone(), move |input, batch| {
        if *input == 1 {
            entered.send(()).map_err(|e| e.to_string())?;
            wait.recv_timeout(Duration::from_secs(3))
                .map_err(|e| e.to_string())?;
        }
        Ok((*input, batch.reset, batch.steps))
    })?;
    ready
        .recv_timeout(Duration::from_secs(3))
        .map_err(|e| e.to_string())?;
    control.generation = 1;
    control.paused = true;
    for i in 2..102 {
        control.input = i;
        assert!(worker.poll(&control)?.is_none());
    }
    release.send(()).map_err(|e| e.to_string())?;
    let deadline = Instant::now() + Duration::from_secs(3);
    while Instant::now() < deadline {
        if let Some(update) = worker.poll(&control)? {
            assert_eq!(update.generation, 1);
            assert_eq!(update.tick, 0);
            assert_eq!(update.frame, (101, true, 0));
            return Ok(());
        }
        std::thread::yield_now();
    }
    Err("no frame for the replacement world".into())
}

#[test]
fn stalled_consumer_retains_one_complete_frame_and_a_fixed_clock() -> Result<(), String> {
    let (tx, rx) = mpsc::channel();
    let control = request();
    let mut sum = 0;
    let worker = WaterThread::start(control.clone(), move |input, batch| {
        assert_eq!(std::thread::current().name(), Some("genos-water"));
        sum += input * batch.steps;
        if batch.tick == 8 {
            tx.send(()).map_err(|e| e.to_string())?;
        }
        Ok(sum)
    })?;
    // No render calls until all eight ticks have completed.
    rx.recv_timeout(Duration::from_secs(3))
        .map_err(|e| e.to_string())?;
    let deadline = Instant::now() + Duration::from_secs(3);
    while Instant::now() < deadline {
        if let Some(update) = worker.poll(&control)? {
            if update.tick == 8 {
                assert_eq!(update.frame, 8);
                assert!(update.replaced > 0);
                assert!(worker.poll(&control)?.is_none());
                return Ok(());
            }
        }
        std::thread::yield_now();
    }
    Err("the water clock stopped with the frame".into())
}

#[test]
fn failed_capture_surfaces_on_the_next_poll() -> Result<(), String> {
    let control = request();
    let worker = WaterThread::start(control.clone(), |_, _| Err::<(), _>("bad input".into()))?;
    let deadline = Instant::now() + Duration::from_secs(3);
    while Instant::now() < deadline {
        if let Err(e) = worker.poll(&control) {
            assert_eq!(e, "bad input");
            return Ok(());
        }
        std::thread::yield_now();
    }
    Err("missed the worker error".into())
}
