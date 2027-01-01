use super::{
    effects::Chain, limiter::Limiter, Effects, Filter, Group, Monitor, Reading, Return, Update,
    COUNT,
};

#[derive(Default, Clone, Copy)]
pub(crate) struct Track {
    pub group: u8,
    pub event: u64,
    pub layer: u8,
    pub effects: Effects,
    pub sends: [f32; 8],
    pub start: u64,
    pub headphones: bool,
    pub transmission_hz: f32,
    pub ear: crate::acoustics::EarFilter,
    pub began: bool,
    pub drain: usize,
    pub pitch: f32,
    chain: Chain,
}
impl Track {
    fn heard(&self, mode: Monitor, clip: u16) -> bool {
        let key = match mode {
            Monitor::All => return true,
            Monitor::Solo(f) | Monitor::Mute(f) => f,
        };
        let hit = match key {
            Filter::Group(g) => g == self.group,
            Filter::Event(e) => e == self.event,
            Filter::Layer(l) => l == self.layer,
            Filter::Clip(c) => c == clip,
        };
        hit == matches!(mode, Monitor::Solo(_))
    }
}
#[derive(Default)]
struct Strip {
    data: Vec<f32>,
    monitor: Vec<f32>,
    fx: Chain,
    solo: Chain,
    active: u32,
    gain: Option<f32>,
    settings: Group,
}
pub(crate) struct Rack {
    strips: Vec<Strip>,
    order: [usize; COUNT],
    index: usize,
    returns: Vec<Return>,
    wet: Vec<Vec<f32>>,
    monitor_returns: Vec<Return>,
    monitor_wet: Vec<Vec<f32>>,
    audition: Vec<f32>,
    pub monitor_previous: [f32; 2],
    envelope: Vec<f32>,
    side: Vec<Vec<f32>>,
    limiter: Limiter,
    ceiling: f32,
    pub release: f32,
    mode: Monitor,
}
impl Rack {
    pub fn new(n: usize, returns: Vec<Return>) -> Self {
        Self {
            strips: (0..COUNT)
                .map(|_| Strip {
                    data: vec![0.; 2 * n],
                    monitor: vec![0.; 2 * n],
                    ..Strip::default()
                })
                .collect(),
            order: std::array::from_fn(|i| i),
            index: 0,
            wet: vec![vec![0.; n]; returns.len()],
            monitor_wet: vec![vec![0.; n]; returns.len()],
            monitor_returns: returns.clone(),
            audition: vec![0.; 2 * n],
            monitor_previous: [0.; 2],
            returns,
            envelope: vec![0.; n],
            side: vec![vec![0.; 2 * n]; COUNT],
            limiter: Limiter::default(),
            ceiling: 0.,
            release: 0.,
            mode: Monitor::All,
        }
    }
    pub fn update(&mut self, u: Update) {
        self.strips[u.index].settings = u.group;
        self.order[self.index] = u.index;
        self.index = (self.index + 1) % COUNT;
        self.release = u.release_ms * 48.;
        if self.ceiling != 0. && u.ceiling == 0. {
            self.limiter = Limiter::default();
        }
        self.ceiling = u.ceiling;
    }
    pub fn monitor(&mut self, mode: Monitor) {
        self.mode = mode;
        self.monitor_previous = [0.; 2];
        self.limiter.clear_audition();
        for ir in &mut self.monitor_returns {
            ir.clear();
        }
        for strip in &mut self.strips {
            strip.solo = Chain::default();
        }
    }
    pub fn audition(&mut self) -> &mut [f32] {
        if matches!(self.mode, Monitor::All) {
            &mut []
        } else {
            &mut self.audition
        }
    }
    pub fn dry(&self) -> bool {
        self.strips.iter().all(|s| {
            let g = s.settings;
            g.gain.to_bits() == 1f32.to_bits()
                && s.gain.is_none_or(|v| v.to_bits() == 1f32.to_bits())
                && g.width.to_bits() == 1f32.to_bits()
                && g.send.is_none()
                && g.impulse.is_none()
                && g.effects.bypassed()
                && s.fx.bypassed()
        })
    }
    pub fn reset(&mut self) {
        for strip in &mut self.strips {
            strip.data.fill(0.);
            strip.monitor.fill(0.);
            strip.active = 0;
        }
        if !matches!(self.mode, Monitor::All) {
            self.audition.fill(0.);
            for wet in &mut self.monitor_wet {
                wet.fill(0.);
            }
        }
        for wet in &mut self.wet {
            wet.fill(0.);
        }
    }
    pub fn add(&mut self, t: &mut Track, clip: u16, data: &mut [f32]) {
        let strip = &mut self.strips[usize::from(t.group)];
        strip.active += 1;
        t.chain
            .run(t.effects, data, None, &mut self.envelope, false);
        accumulate(&mut strip.data, data, 1.);
        let selected = !matches!(self.mode, Monitor::All) && t.heard(self.mode, clip);
        if selected {
            accumulate(&mut strip.monitor, data, 1.);
        }
        for (i, &gain) in t.sends.iter().take(self.wet.len()).enumerate() {
            if gain > 0. {
                send(&mut self.wet[i], data, gain);
                if selected {
                    send(&mut self.monitor_wet[i], data, gain);
                }
            }
        }
    }
    pub fn mix(&mut self, out: &mut [f32], meters: &[Reading], dry: bool) -> u32 {
        let isolate = !matches!(self.mode, Monitor::All);
        let mut count = 0;
        for (copy, s) in self.side.iter_mut().zip(&self.strips) {
            copy.copy_from_slice(&s.data);
        }
        for i in self.order {
            let strip = &mut self.strips[i];
            let g = strip.settings;
            count += strip.active;
            let key = g
                .effects
                .compressor
                .and_then(|c| c.sidechain)
                .map(|k| self.side[usize::from(k)].as_slice());
            let reduction =
                strip
                    .fx
                    .run(g.effects, &mut strip.data, key, &mut self.envelope, false);
            if isolate {
                strip.solo.run(
                    g.effects,
                    &mut strip.monitor,
                    None,
                    &mut self.envelope,
                    true,
                );
            }
            let start = strip.gain.replace(g.gain).unwrap_or(g.gain);
            let target = g.send.map(|s| usize::from(s.target));
            if let Some(s) = g.send.filter(|s| s.pre) {
                self.forward(i, usize::from(s.target), s.gain, isolate);
            }
            let strip = &mut self.strips[i];
            fader(&mut strip.data, start, g);
            if isolate {
                fader(&mut strip.monitor, start, g);
            }
            meters[i].publish(&strip.data, strip.active, reduction);
            if let Some(id) = g.impulse {
                send(&mut self.wet[usize::from(id)], &strip.data, 1.);
                if isolate {
                    send(&mut self.monitor_wet[usize::from(id)], &strip.monitor, 1.);
                }
            } else {
                if !dry {
                    accumulate(out, &strip.data, 1.);
                }
                if isolate {
                    accumulate(&mut self.audition, &strip.monitor, 1.);
                }
            }
            if let (Some(s), Some(to)) = (g.send.filter(|s| !s.pre), target) {
                self.forward(i, to, s.gain, isolate);
            }
        }
        for (ir, buf) in self.returns.iter_mut().zip(&self.wet) {
            ir.add(buf, out);
        }
        if isolate {
            for (ir, buf) in self.monitor_returns.iter_mut().zip(&self.monitor_wet) {
                ir.add(buf, &mut self.audition);
            }
        }
        count
    }
    fn forward(&mut self, from: usize, to: usize, gain: f32, isolate: bool) {
        if let Ok([a, b]) = self.strips.get_disjoint_mut([from, to]) {
            accumulate(&mut b.data, &a.data, gain);
            if isolate {
                accumulate(&mut b.monitor, &a.monitor, gain);
            }
        }
    }
    pub fn finish(&mut self, data: &mut [f32], meter: &Reading, active: u32, legacy: f32) {
        let isolate = !matches!(self.mode, Monitor::All);
        let selected = if isolate {
            self.audition.as_mut_slice()
        } else {
            &mut []
        };
        let red = self.limiter.run(data, self.ceiling, selected);
        if isolate {
            data.copy_from_slice(selected);
        }
        meter.publish(data, active, red - 20. * legacy.max(0.000_001).log10());
    }
}
fn accumulate(dst: &mut [f32], src: &[f32], gain: f32) {
    for (d, s) in dst.iter_mut().zip(src) {
        *d += s * gain;
    }
}
fn send(dst: &mut [f32], src: &[f32], gain: f32) {
    for (d, s) in dst.iter_mut().zip(src.as_chunks::<2>().0) {
        *d += f32::midpoint(s[0], s[1]) * gain;
    }
}
fn fader(buf: &mut [f32], mut gain: f32, g: Group) {
    if gain.to_bits() == 1f32.to_bits()
        && g.gain.to_bits() == 1f32.to_bits()
        && g.width.to_bits() == 1f32.to_bits()
    {
        return;
    }
    let step = (g.gain - gain) / f32::from(u16::try_from(buf.len() / 2).unwrap_or(u16::MAX).max(1));
    for [l, r] in buf.as_chunks_mut::<2>().0 {
        gain += step;
        let diff = (*l - *r) * (g.width - 1.) * 0.5;
        *l = (*l + diff) * gain;
        *r = (*r - diff) * gain;
    }
}
