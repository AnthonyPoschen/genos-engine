//! Per-voice playback speed and gain. Both reach a new target in five milliseconds.

use genos_math::f32_from_f64;

#[derive(Clone, Copy)]
struct Ramp {
    target: f64,
    step: f64,
    remaining: u32,
}

impl Ramp {
    const fn unity() -> Self {
        Self {
            target: 1.0,
            step: 0.0,
            remaining: 0,
        }
    }

    fn value(self) -> f64 {
        self.target - self.step * f64::from(self.remaining)
    }

    fn set(&mut self, target: f32, frames: u32) {
        let target = f64::from(target);
        if self.target.to_bits() == target.to_bits() {
            return;
        }
        self.step = (target - self.value()) / f64::from(frames.max(1));
        self.target = target;
        self.remaining = frames;
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Modulation {
    volume: Ramp,
    pitch: Ramp,
    started: bool,
}

impl Modulation {
    pub(crate) const fn new() -> Self {
        Self {
            volume: Ramp::unity(),
            pitch: Ramp::unity(),
            started: false,
        }
    }

    pub(crate) fn target(&mut self, volume: f32, pitch: f32, rate: u32) {
        let frames = if self.started { rate.div_ceil(200) } else { 0 };
        self.volume.set(volume, frames);
        self.pitch.set(pitch, frames);
        self.started = true;
    }

    pub(crate) fn silent(self) -> bool {
        self.volume.remaining == 0 && self.volume.target == 0.0
    }

    pub(crate) fn advance(&mut self, frames: u32) {
        self.volume.remaining = self.volume.remaining.saturating_sub(frames);
        self.pitch.remaining = self.pitch.remaining.saturating_sub(frames);
    }

    pub(crate) fn current(self) -> (f32, f64) {
        (f32_from_f64(self.volume.value()), self.pitch.value())
    }

    pub(crate) fn next(&mut self) -> (f32, f64) {
        let values = self.current();
        self.advance(1);
        values
    }
}

const SPANS: usize = 128;

#[derive(Clone, Copy, Default)]
pub(crate) struct Playhead {
    frame: f64,
    position: f64,
}

#[derive(Clone, Copy)]
struct Span {
    start: Playhead,
    pitch: Ramp,
}

impl Span {
    fn position(self, frame: f64) -> f64 {
        let age = frame - self.start.frame;
        let duration = f64::from(self.pitch.remaining);
        let ramp = age.min(duration);
        // Sum the speeds used at the start of each frame, including any partial ramp.
        let correction = 0.5 * self.pitch.step * ramp * (2.0 * duration + 1.0 - ramp);
        self.start.position + age * self.pitch.target - correction
    }
}

/// Only a new speed target consumes another span. All arrivals read this one timeline.
#[derive(Clone)]
pub(crate) struct PitchHistory {
    spans: [Span; SPANS],
    first: usize,
    len: usize,
}

impl PitchHistory {
    pub(crate) fn new() -> Self {
        Self {
            spans: [Span {
                start: Playhead::default(),
                pitch: Ramp::unity(),
            }; SPANS],
            first: 0,
            len: 0,
        }
    }

    fn span(&self, index: usize) -> &Span {
        &self.spans[(self.first + index) % SPANS]
    }

    pub(crate) fn record(&mut self, frame: f64, controls: &Modulation) {
        let pitch = controls.pitch;
        if frame == 0.0 {
            self.first = 0;
            self.len = 0;
        }
        let position = if self.len == 0 {
            0.0
        } else {
            let last = self.span(self.len - 1);
            if last.pitch.target.to_bits() == pitch.target.to_bits() {
                return;
            }
            last.position(frame)
        };
        let write = (self.first + self.len) % SPANS;
        self.spans[write] = Span {
            start: Playhead { frame, position },
            pitch,
        };
        if self.len < SPANS {
            self.len += 1;
        } else {
            self.first = (self.first + 1) % SPANS;
        }
    }

    pub(crate) fn reader(&self, previous: Playhead, earliest: f64) -> PitchReader<'_> {
        let mut index = self.len - 1;
        while index > 0 && self.span(index).start.frame > earliest {
            index -= 1;
        }
        PitchReader {
            history: self,
            index,
            previous,
        }
    }
}

pub(crate) struct PitchReader<'a> {
    history: &'a PitchHistory,
    index: usize,
    previous: Playhead,
}

impl PitchReader<'_> {
    pub(crate) fn position(&mut self, frame: f64, last: &mut Playhead, missed: &mut bool) -> f64 {
        while self.index + 1 < self.history.len
            && self.history.span(self.index + 1).start.frame <= frame
        {
            self.index += 1;
        }
        let span = self.history.span(self.index);
        let position = if frame < span.start.frame {
            // History expired. Join the last audible phase to the oldest retained phase continuously.
            *missed = true;
            let fraction = (frame - self.previous.frame) / (span.start.frame - self.previous.frame);
            self.previous.position + fraction * (span.start.position - self.previous.position)
        } else {
            span.position(frame)
        };
        *last = Playhead { frame, position };
        position
    }
}
