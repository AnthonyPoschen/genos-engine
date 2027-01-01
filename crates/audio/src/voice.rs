//! Push-to-talk capture and simultaneous voice playback.

use crate::{output::SharedOutput, quantize_into, DevicePath};
use std::{
    collections::{BTreeMap, VecDeque},
    sync::mpsc::{sync_channel, Receiver, SyncSender, TrySendError},
    thread,
    time::{Duration, Instant},
};

/// Twenty milliseconds of normalized mono PCM at 16 kHz.
pub type Frame = [f32; 320];

const AGE_LIMIT: Duration = Duration::from_millis(100);
const MAX_SPEAKERS: usize = 32;
const QUEUE: usize = 5;

struct Recording {
    frames: Receiver<(Instant, Frame)>,
    _stop_on_drop: SyncSender<()>,
}

type Packet = (Instant, u32, Frame, [f32; 2]);

/// Both devices start lazily. Dropping the chat disconnects both workers.
#[derive(Default)]
pub struct VoiceChat {
    recording: Option<Recording>,
    playback: Option<SyncSender<Packet>>,
    last_open: Option<Instant>,
    failures: Option<(SyncSender<String>, Receiver<String>)>,
}

impl VoiceChat {
    fn start(&mut self, name: &str, run: impl FnOnce() -> Result<(), String> + Send + 'static) {
        let (errors, _) = self.failures.get_or_insert_with(|| sync_channel(4));
        let tx = errors.clone();
        if let Err(e) = thread::Builder::new().name(name.into()).spawn(move || {
            if let Err(error) = run() {
                let _ = tx.try_send(error);
            }
        }) {
            let _ = errors.try_send(e.to_string());
        }
    }

    pub fn set_transmitting(&mut self, active: bool) {
        if !active {
            self.recording = None;
        } else if self.recording.is_none() {
            let (tx, frames) = sync_channel(QUEUE);
            let (cancel, stop) = sync_channel(0);
            self.recording = Some(Recording {
                frames,
                _stop_on_drop: cancel,
            });
            self.start("genos-microphone", move || record(&tx, &stop));
        }
    }

    #[must_use]
    pub fn capture(&self) -> Option<Frame> {
        self.recording
            .as_ref()?
            .frames
            .try_iter()
            .find(|(time, _)| time.elapsed() < AGE_LIMIT)
            .map(|(_, frame)| frame)
    }

    pub fn play(&mut self, speaker: u32, samples: Frame) {
        self.play_stereo(speaker, samples, [1.; 2]);
    }

    pub fn play_stereo(&mut self, speaker: u32, samples: Frame, gains: [f32; 2]) {
        let packet = (Instant::now(), speaker, samples, gains);
        if let Some(tx) = &self.playback {
            if !matches!(tx.try_send(packet), Err(TrySendError::Disconnected(_))) {
                return;
            }
        }
        if self
            .last_open
            .is_some_and(|time| time.elapsed() < Duration::from_secs(1))
        {
            return;
        }
        self.last_open = Some(packet.0);
        let (tx, rx) = sync_channel(QUEUE * MAX_SPEAKERS);
        let _ = tx.try_send(packet);
        self.playback = Some(tx);
        self.start("genos-voice", move || playback(&rx));
    }

    pub fn error(&mut self) -> Option<String> {
        self.failures.as_ref()?.1.try_recv().ok()
    }
}

#[cfg(target_os = "linux")]
fn record(tx: &SyncSender<(Instant, Frame)>, stop: &Receiver<()>) -> Result<(), String> {
    if stop.try_recv() != Err(std::sync::mpsc::TryRecvError::Empty) {
        return Ok(());
    }
    let mut mic = crate::device::Microphone::open()?;
    let mut pcm = [0i16; 320];
    let mut cursor = 0;
    while stop.try_recv() == Err(std::sync::mpsc::TryRecvError::Empty) {
        let read = mic.read(&mut pcm[cursor..])?;
        if read == 0
            && stop.recv_timeout(Duration::from_millis(2))
                != Err(std::sync::mpsc::RecvTimeoutError::Timeout)
        {
            break;
        }
        cursor += read;
        if cursor == pcm.len() {
            let _ = tx.try_send((Instant::now(), pcm.map(|s| f32::from(s) / 32768.)));
            cursor = 0;
        }
    }
    Ok(())
}

#[cfg(not(target_os = "linux"))]
fn record(_: &SyncSender<(Instant, Frame)>, _: &Receiver<()>) -> Result<(), String> {
    Err("Voice capture requires Linux ALSA".into())
}

fn playback(rx: &Receiver<Packet>) -> Result<(), String> {
    let mut output = SharedOutput::default();
    output.open()?;
    let mut mix = VoiceMix::default();
    loop {
        while !output.ready() {}
        loop {
            match rx.try_recv() {
                Ok((time, id, frame, gains)) if time.elapsed() < AGE_LIMIT => {
                    mix.push_stereo(id, frame, gains);
                }
                Ok(_) => (),
                Err(std::sync::mpsc::TryRecvError::Disconnected) => return Ok(()),
                Err(std::sync::mpsc::TryRecvError::Empty) => break,
            }
        }
        let stereo = mix.render();
        for period in stereo.as_chunks::<960>().0 {
            while !output.ready() {}
            output.write(period)?;
        }
    }
}

/// Per-speaker jitter buffers feeding the shared 48 kHz stereo endpoint.
#[derive(Default)]
pub struct VoiceMix {
    speakers: BTreeMap<u32, Speaker>,
}

struct Speaker {
    queue: VecDeque<(Frame, [f32; 2])>,
    previous: [f32; 2],
}

impl VoiceMix {
    pub fn push(&mut self, speaker: u32, frame: Frame) {
        self.push_stereo(speaker, frame, [1.; 2]);
    }

    pub fn push_stereo(&mut self, speaker: u32, frame: Frame, gains: [f32; 2]) {
        let gains = gains.map(|gain| {
            if gain.is_finite() {
                gain.clamp(0., 1.)
            } else {
                0.
            }
        });
        if gains.iter().all(|g| *g <= 0.)
            || (self.speakers.len() >= MAX_SPEAKERS && !self.speakers.contains_key(&speaker))
        {
            return;
        }
        let queue = &mut self
            .speakers
            .entry(speaker)
            .or_insert_with(|| Speaker {
                queue: VecDeque::from([([0.; 320], [0.; 2])]),
                previous: [0.; 2],
            })
            .queue;
        if queue.len() >= QUEUE {
            queue.pop_front();
        }
        queue.push_back((frame, gains));
    }

    #[must_use]
    pub fn render(&mut self) -> [i16; 1920] {
        let mut stereo = [0.; 1920];
        self.speakers.retain(|_, speaker| {
            if let Some((samples, gains)) = speaker.queue.pop_front() {
                for (target, sample) in stereo.as_chunks_mut::<6>().0.iter_mut().zip(samples) {
                    let sample = if sample.is_finite() {
                        sample.clamp(-1., 1.) * 32767.
                    } else {
                        0.
                    };
                    for (ear, gain) in gains.iter().enumerate() {
                        let previous = &mut speaker.previous[ear];
                        if *gain <= 0. {
                            *previous = 0.;
                            continue;
                        }
                        let level = sample * gain;
                        let step = (level - *previous) / 3.;
                        target[ear] += *previous + step;
                        target[2 + ear] += level - step;
                        target[4 + ear] += level;
                        *previous = level;
                    }
                }
            }
            !speaker.queue.is_empty()
        });
        let mut pcm = [0; 1920];
        quantize_into(&stereo, &mut pcm);
        pcm
    }
}
