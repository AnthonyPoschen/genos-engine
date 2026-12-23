#![cfg(target_os = "windows")]

use genos_audio::{DevicePath, WasapiDevice};
use std::time::{Duration, Instant};

#[test]
#[ignore = "requires a Windows playback endpoint"]
fn ready_periods_reach_the_device_at_playback_speed() -> Result<(), String> {
    let mut device = WasapiDevice::new();
    let format = device.open()?;
    let frames = usize::try_from(format.period_frames).map_err(|_| "invalid period")?;
    let silence = vec![0; frames * usize::from(format.channels)];
    let start = Instant::now();
    for _ in 0..100 {
        while !device.ready() {
            assert!(start.elapsed() < Duration::from_secs(5), "output stalled");
        }
        device.write(&silence)?;
    }
    let elapsed = start.elapsed();
    device.close();
    assert!(
        elapsed >= Duration::from_millis(800),
        "queued one second in {elapsed:?}"
    );
    Ok(())
}
