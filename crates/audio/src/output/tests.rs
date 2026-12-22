use super::*;
use crate::{FakeCapture, FakeDevice};
use std::time::{Duration, Instant};

fn advance(capture: &FakeCapture) {
    let expected = capture.filled() + SAMPLES;
    let deadline = Instant::now() + Duration::from_secs(2);
    capture.release(1);
    while capture.filled() < expected {
        assert!(Instant::now() < deadline, "device stalled");
        thread::yield_now();
    }
}

#[test]
fn sums_stereo_and_keeps_playing_when_one_producer_stalls() -> Result<(), String> {
    let (device, capture) = FakeDevice::new(480, 1440);
    capture.hold();
    let endpoint = Endpoint::start(device)?;
    let mut a = SharedOutput::default();
    let mut b = SharedOutput::default();
    a.connect(Arc::clone(&endpoint))?;
    b.connect(Arc::clone(&endpoint))?;
    a.write(&[1000; SAMPLES])?;
    b.write(&[2000; SAMPLES])?;
    a.write(&[4000; SAMPLES])?;
    assert!(a.write(&[0; SAMPLES]).is_err());
    advance(&capture);
    advance(&capture);
    let loud = [30000, -15000].repeat(SAMPLES / 2);
    a.write(&loud)?;
    b.write(&loud)?;
    advance(&capture);
    assert_eq!(endpoint.state.underruns.load(Relaxed), 1);
    assert_eq!(endpoint.state.limited.load(Relaxed), 1);
    drop((a, b, endpoint));
    let pcm = capture.samples();
    assert_eq!(&pcm[..32], &[0; 32]);
    assert_eq!(pcm[32], 3000);
    assert_eq!(pcm[SAMPLES + 32], 4000);
    for pair in pcm[2 * SAMPLES + 32..].as_chunks::<2>().0 {
        assert!((15000..=25000).contains(&pair[0]));
        assert!((pair[0] + 2 * pair[1]).abs() <= 1);
    }
    Ok(())
}

#[test]
#[ignore = "needs three stereo s16le 48 kHz captures in genos-debug/audio/overlap"]
fn replay_shared_output() -> Result<(), Box<dyn std::error::Error>> {
    let dir = std::path::PathBuf::from("../../genos-debug/audio/overlap");
    let (device, capture) = FakeDevice::new(480, 480_000);
    capture.hold();
    let endpoint = Endpoint::start(device)?;
    let mut inputs = Vec::new();
    for name in ["1.raw", "2.raw", "3.raw"] {
        let mut port = SharedOutput::default();
        port.connect(Arc::clone(&endpoint))?;
        let data = std::fs::read(dir.join(name))?;
        let pcm: Vec<_> = data
            .as_chunks::<2>()
            .0
            .iter()
            .copied()
            .map(i16::from_le_bytes)
            .collect();
        assert!(pcm.len() >= 1000 * SAMPLES);
        inputs.push((port, pcm));
    }
    for i in 0..1000 {
        for (port, pcm) in &mut inputs {
            port.write(&pcm[i * SAMPLES..(i + 1) * SAMPLES])?;
        }
        advance(&capture);
    }
    assert_eq!(endpoint.state.underruns.load(Relaxed), 0);
    assert_eq!(endpoint.state.xruns.load(Relaxed), 0);
    eprintln!("limited periods {}", endpoint.state.limited.load(Relaxed));
    drop((inputs, endpoint));
    assert!(capture.samples().iter().all(|s| s.unsigned_abs() < 32767));
    std::fs::write(
        dir.join("protected.raw"),
        capture
            .samples()
            .iter()
            .flat_map(|s| s.to_le_bytes())
            .collect::<Vec<_>>(),
    )?;
    Ok(())
}

#[test]
#[ignore = "requires a desktop audio device"]
fn shared_desktop_silence() -> Result<(), String> {
    let mut streams = Vec::new();
    for _ in 0..3 {
        streams.push(crate::start_with(SharedOutput::default(), vec![], &[])?);
    }
    let deadline = Instant::now() + Duration::from_secs(5);
    while streams.iter().any(|s| s.stats().periods_written < 100) {
        assert!(Instant::now() < deadline);
        thread::park_timeout(Duration::from_millis(1));
    }
    let report = stats().ok_or("missing endpoint")?;
    eprintln!("{report:?}");
    assert!(report.periods >= 98);
    assert_eq!(report.xruns, 0);
    assert_eq!(report.underruns, 0);
    for stream in streams {
        assert_eq!(stream.stats().device_xrun, 0);
        stream.stop();
    }
    assert!(stats().is_none());
    Ok(())
}
