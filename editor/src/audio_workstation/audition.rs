//! Offline one-shot monitor. The game supplies the recording and a stereo room response.
use genos_audio::{acoustics::Transmission, start_with_impulses, Bus, Command, FakeDevice, Vec3};
use genos_load::Pcm;
use std::time::{Duration, Instant};

/// Stereo PCM at 48 kHz. The transport can skip the leading travel time.
pub struct Audition {
    pub samples: Vec<i16>,
    pub delay_seconds: f32,
    pub cutoff_hz: f32,
    pub gain: f32,
    pub send: f32,
}

/// Render one centred source through the normal transmission and convolution stages.
/// Tail trim is a recording correction, reaching full strength after 200 ms.
/// The preview uses a compressed outdoor distance curve for audibility.
///
/// # Errors
/// Rejects out-of-range controls, invalid assets and incomplete device output.
pub fn audition(
    mut clip: Pcm,
    response: Option<Vec<[f32; 2]>>,
    metres: f32,
    reflections: f32,
    tail_db: f32,
) -> Result<Audition, String> {
    if !(0.5..=2000.).contains(&metres)
        || !(0.0..=2.0).contains(&reflections)
        || !(-24.0..=0.0).contains(&tail_db)
        || clip.channels != 1
        || clip.sample_rate != 48000
        || !(1..=480_000).contains(&clip.samples.len())
    {
        return Err(
            "Expected 0.5–2000 m, 0–200% reflections, −24–0 dB tail and mono 48 kHz PCM up to 10 s"
                .into(),
        );
    }
    if tail_db != 0. {
        let floor = 10_f32.powf(tail_db / 20.);
        for (i, sample) in clip.samples.iter_mut().enumerate().skip(1200) {
            let x = ((i - 1200) as f32 / 8400.).min(1.);
            let gain = 1. + (floor - 1.) * x * x * (3. - 2. * x);
            *sample = (f32::from(*sample) * gain).round() as i16;
        }
    }
    let cutoff_hz = Transmission::air(metres).cutoff_hz();
    let gain = metres.max(1.).sqrt().recip();
    let delay_seconds = metres / genos_audio::SPEED_OF_SOUND;
    let mut commands = vec![
        Command::Play {
            voice: 0,
            clip: 0,
            bus: Bus::World,
            positional: false,
            looping: false,
            gain,
            position: Vec3::ZERO,
            velocity: Vec3::ZERO,
        },
        Command::Spatial {
            voice: 0,
            start_frame: 0,
            headphones: false,
            transmission_hz: cutoff_hz,
        },
    ];
    let mut send = 0.;
    let mut responses = Vec::new();
    if let Some(ir) = response {
        // Distant sound has a smaller direct-to-reflected ratio.
        send = reflections * (0.18 + 0.36 * (1. - gain));
        commands.push(Command::Reverb {
            voice: 0,
            impulse: 0,
            gain: send,
        });
        responses.push(ir);
    }
    let frames = clip.samples.len() + responses.first().map_or(0, Vec::len) + 512;
    let periods = frames.div_ceil(480);
    let (device, capture) = FakeDevice::new(480, (periods * 480) as u32);
    capture.hold();
    let stream = start_with_impulses(device, vec![clip], &[], &responses)?;
    stream.set_peak_limit(0.90);
    if !stream.push_batch(&commands) {
        return Err("Audition commands rejected".into());
    }
    capture.release(periods);
    let start = Instant::now();
    while capture.filled() < periods * 960 {
        if start.elapsed() > Duration::from_secs(4) {
            return Err("Audition timed out".into());
        }
        std::thread::yield_now();
    }
    let stats = stream.stats();
    stream.stop();
    if stats.audio_voice_drop + stats.audio_command_drop + stats.audio_underrun > 0 {
        return Err("Incomplete audio capture".into());
    }
    Ok(Audition {
        samples: capture.samples().to_vec(),
        delay_seconds,
        cutoff_hz,
        gain,
        send,
    })
}

#[test]
fn distance_filters_the_attack_and_the_room_adds_a_delayed_return() {
    let pulse = || {
        let mut samples = vec![0; 4800];
        samples[32] = 16000;
        samples[3600] = 12000;
        Pcm {
            samples,
            channels: 1,
            sample_rate: 48000,
        }
    };
    let near = audition(pulse(), None, 1., 1., 0.).unwrap();
    let far = audition(pulse(), None, 343., 1., 0.).unwrap();
    assert_eq!(far.delay_seconds, 1.);
    let peak = |s: &[i16]| f32::from(s.iter().map(|x| x.unsigned_abs()).max().unwrap());
    assert!(peak(&near.samples) > 10000.);
    assert!(peak(&far.samples) > 0. && peak(&far.samples) / far.gain < peak(&near.samples) * 0.8);
    let mut ir = vec![[0.; 2]; 2000];
    ir[1200] = [0.7, 0.3];
    let room = audition(pulse(), Some(ir), 1., 1., -18.).unwrap();
    assert!(peak(&room.samples[2400..4000]) > 100.);
    assert_eq!(peak(&near.samples[2400..4000]), 0.);
    assert!(peak(&room.samples[7200..8000]) < peak(&near.samples[7200..8000]));
    assert!(audition(pulse(), None, f32::NAN, 1., 0.).is_err());
}
