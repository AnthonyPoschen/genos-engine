//! CPU animation: settings, a compiled graph, and one character component.
//!
//! Pose time is `tick / 60`. The frame does not read a clock and does not
//! allocate. Conditions are a compiled predicate, not a Rhai call. Root motion
//! is taken off joint 0 and added to the physics body. A drawn pose past
//! `far_distance_m` keeps the last full sample except the root, which stays
//! on the sim tick. `pelvis_offset` is the visual foot plant; this stage leaves
//! it at zero. Foot IK writes it later and does not move the body.

use genos_json::Value;
use genos_load::{sample_clip, Clip};
use genos_math::{Quat, Vec3};
use genos_physics::Body;

use crate::EngineSettings;

/// Sim steps per second. Pose time is the tick divided by this.
pub const SIM_HZ: u32 = 60;

/// GPU bytes for one skinned vertex: position, normal, tangent.
pub const VERTEX_BYTES: u64 = 40;

/// GPU bytes for one palette joint, a `mat3x4`.
pub const JOINT_BYTES: u64 = 48;

/// Low budget for the skinned vertex buffer plus joint palettes.
pub const SKIN_BUDGET_BYTES: u64 = 64 * 1024 * 1024;

const PARAMS: [&str; 4] = ["speed", "heading", "vx", "vz"];

/// Quality row from ADR 0038 Addition C. The table is the only branch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AnimQuality {
    Low,
    Medium,
    High,
}

/// Knobs any system can read. The debug binary and the command catalogue edit them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AnimationSettings {
    pub max_skinned: u32,
    pub update_rate_far_hz: u32,
    pub far_distance_m: f32,
    pub dqs: bool,
    pub ik: bool,
    /// Pull each joint inside its skeleton range of motion after the layers,
    /// the look and the IK (on by default). Off, the animator still reports
    /// the joints past their limits and keeps the pose the clips asked for.
    pub limits: bool,
}

impl AnimationSettings {
    /// The row for `quality`. Low is the GTX 1060 ceiling.
    #[must_use]
    pub const fn preset(quality: AnimQuality) -> Self {
        match quality {
            AnimQuality::Low => Self {
                max_skinned: 32,
                update_rate_far_hz: 15,
                far_distance_m: 25.0,
                dqs: false,
                ik: false,
                limits: true,
            },
            AnimQuality::Medium => Self {
                max_skinned: 96,
                update_rate_far_hz: 60,
                far_distance_m: 25.0,
                dqs: false,
                ik: true,
                limits: true,
            },
            AnimQuality::High => Self {
                max_skinned: 256,
                update_rate_far_hz: 60,
                far_distance_m: 25.0,
                dqs: false,
                ik: true,
                limits: true,
            },
        }
    }

    /// Vertex buffer plus palettes. Clip bytes are not included.
    #[must_use]
    pub fn skin_bytes(characters: u32, joints: u32, verts: u32) -> u64 {
        u64::from(characters) * u64::from(verts) * VERTEX_BYTES
            + u64::from(characters) * u64::from(joints) * JOINT_BYTES
    }

    /// True when `skin_bytes` fits in [`SKIN_BUDGET_BYTES`].
    #[must_use]
    pub fn within_budget(characters: u32, joints: u32, verts: u32) -> bool {
        Self::skin_bytes(characters, joints, verts) <= SKIN_BUDGET_BYTES
    }

    #[must_use]
    pub fn to_text(&self) -> String {
        format!(
            "max_skinned={}\nupdate_rate_far_hz={}\nfar_distance_m={}\ndqs={}\nik={}\nlimits={}",
            self.max_skinned,
            self.update_rate_far_hz,
            self.far_distance_m,
            on_off(self.dqs),
            on_off(self.ik),
            on_off(self.limits),
        )
    }

    /// # Errors
    ///
    /// A missing key, an unknown key, or a value outside the table.
    pub fn parse(text: &str) -> Result<Self, String> {
        let mut settings = Self::preset(AnimQuality::Low);
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            let Some((key, value)) = line.split_once('=') else {
                return Err(format!("use key=value, got {line}"));
            };
            settings.set_key(key, value)?;
        }
        Ok(settings)
    }

    /// # Errors
    ///
    /// An unknown key or a value the table does not accept.
    pub fn set_key(&mut self, key: &str, value: &str) -> Result<(), String> {
        match key.trim() {
            "max_skinned" | "animation.max_skinned" => {
                self.max_skinned = parse_count(value, 1, 256, "max_skinned")?;
            }
            "update_rate_far_hz" | "animation.update_rate_far_hz" => {
                self.update_rate_far_hz = parse_count(value, 1, SIM_HZ, "update_rate_far_hz")?;
            }
            "far_distance_m" | "animation.far_distance_m" => {
                self.far_distance_m = parse_distance(value)?;
            }
            "dqs" | "animation.dqs" => self.dqs = parse_switch(value, "dqs")?,
            "ik" | "animation.ik" => self.ik = parse_switch(value, "ik")?,
            "limits" | "animation.limits" => self.limits = parse_switch(value, "limits")?,
            other => return Err(format!("unknown animation setting {other}")),
        }
        Ok(())
    }
}

impl EngineSettings for AnimationSettings {
    fn to_text(&self) -> String {
        AnimationSettings::to_text(self)
    }

    fn parse(text: &str) -> Result<Self, String> {
        AnimationSettings::parse(text)
    }

    fn set_key(&mut self, key: &str, value: &str) -> Result<(), String> {
        AnimationSettings::set_key(self, key, value)
    }
}

/// Seconds since tick 0. `tick / 60`, split so the conversion stays exact for
/// a tick that fits in `u16` seconds.
#[must_use]
pub fn pose_time(tick: u32) -> f32 {
    let seconds = tick / SIM_HZ;
    let frames = tick % SIM_HZ;
    let seconds = u16::try_from(seconds).map_or(f32::from(u16::MAX), f32::from);
    let frames = u16::try_from(frames).map_or(0.0, f32::from);
    seconds + frames / f32::from(u16::try_from(SIM_HZ).unwrap_or(60))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Cmp {
    Gt,
    Ge,
    Lt,
    Le,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Instr {
    param: u8,
    cmp: Cmp,
    value: f32,
}

/// Conjunction compiled once. An empty list is always true.
#[derive(Clone, Debug, PartialEq)]
pub struct Predicate {
    instrs: Vec<Instr>,
}

impl Predicate {
    /// # Errors
    ///
    /// A token that is not `name op number`, or a name outside speed, heading, vx, vz.
    pub fn compile(text: &str) -> Result<Self, String> {
        Self::compile_with(text, &Names::default())
    }

    fn compile_with(text: &str, names: &Names) -> Result<Self, String> {
        let text = text.trim();
        if text.is_empty() {
            return Ok(Self { instrs: Vec::new() });
        }
        let mut instrs = Vec::new();
        for part in text.split("&&") {
            instrs.push(split_cmp(part.trim(), names)?);
        }
        Ok(Self { instrs })
    }

    fn holds(&self, params: &[f32]) -> bool {
        self.instrs.iter().all(|instr| {
            let value = params.get(usize::from(instr.param)).copied().unwrap_or(0.0);
            match instr.cmp {
                Cmp::Gt => value > instr.value,
                Cmp::Ge => value >= instr.value,
                Cmp::Lt => value < instr.value,
                Cmp::Le => value <= instr.value,
            }
        })
    }
}

#[derive(Clone, Debug, PartialEq)]
enum Node {
    Clip(u16),
    Blend1D {
        param: u8,
        keys: Vec<(f32, u16)>,
    },
    Blend2D {
        x: u8,
        y: u8,
        min: [f32; 2],
        max: [f32; 2],
        clips: [u16; 4],
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct AnimState {
    pub name: String,
    node: Node,
}

impl AnimState {
    /// The clip a single-clip state plays; `None` for a blend.
    #[must_use]
    pub fn clip(&self) -> Option<u16> {
        match self.node {
            Node::Clip(c) => Some(c),
            Node::Blend1D { .. } | Node::Blend2D { .. } => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
struct Transition {
    from: u16,
    to: u16,
    duration: f32,
    when: Predicate,
    /// Seconds in the `from` state before the transition may start (0: at once).
    /// A one-shot state (a re-grip) hands over to the next state when its clip ends.
    after: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AnimCue {
    pub clip: u16,
    pub time: f32,
    pub name: String,
}

/// States, transitions, and cues. Built once from JSON. The tick only reads it.
#[derive(Clone, Debug, PartialEq)]
pub struct AnimGraph {
    pub states: Vec<AnimState>,
    transitions: Vec<Transition>,
    pub cues: Vec<AnimCue>,
}

impl AnimGraph {
    /// # Errors
    ///
    /// JSON that is not the graph object, or a predicate that does not compile.
    pub fn parse(text: &str) -> Result<Self, String> {
        graph_from(&genos_json::parse(text)?, &Names::default())
    }

    /// A graph whose predicates and blends name `params`, and whose states
    /// and cues may name a clip in `clips` instead of giving its index.
    ///
    /// # Errors
    ///
    /// JSON that is not the graph object, an unknown parameter, state or clip name.
    pub fn parse_with(value: &Value, params: &[String], clips: &[String]) -> Result<Self, String> {
        graph_from(value, &Names { params: params.to_vec(), clips: clips.to_vec() })
    }
}

#[derive(Clone, Copy, Debug)]
struct Blend {
    to: u16,
    start_tick: u32,
    from_entered: u32,
    duration: f32,
}

/// One character. `bind` allocates the pose buffers. `tick` does not.
#[derive(Clone, Debug)]
pub struct AnimCharacter {
    pub settings: AnimationSettings,
    pub state: u16,
    /// The graph's parameters, in the order it names them: `speed`, `heading`,
    /// `vx`, `vz` for a graph from [`AnimGraph::parse`].
    pub params: Vec<f32>,
    /// Visual pelvis lift. Foot IK writes it after the graph. It does not move the body.
    pub pelvis_offset: f32,
    entered_tick: u32,
    blend: Option<Blend>,
    prev_time: Option<f32>,
    prev_to_time: Option<f32>,
    prev_root: Option<[f32; 10]>,
    pub pose: Vec<[f32; 10]>,
    hold: Vec<[f32; 10]>,
    scratch: Vec<[f32; 10]>,
}

impl AnimCharacter {
    #[must_use]
    pub fn bind(joints: usize, settings: AnimationSettings) -> Self {
        Self {
            settings,
            state: 0,
            params: vec![0.0; PARAMS.len()],
            pelvis_offset: 0.0,
            entered_tick: 0,
            blend: None,
            prev_time: None,
            prev_to_time: None,
            prev_root: None,
            pose: vec![[0.0; 10]; joints],
            hold: vec![[0.0; 10]; joints],
            scratch: vec![[0.0; 10]; joints.saturating_mul(5)],
        }
    }
}

impl AnimCharacter {
    /// Start over at the first state from `tick`: no crossfade, no remembered
    /// times. A layer that enters restarts its clip.
    pub fn restart(&mut self, tick: u32) {
        self.state = 0;
        self.entered_tick = tick;
        self.blend = None;
        self.prev_time = None;
        self.prev_to_time = None;
    }

    /// The name of the state the character is in.
    #[must_use]
    pub fn state_name<'a>(&self, graph: &'a AnimGraph) -> &'a str {
        graph.states.get(usize::from(self.state)).map_or("", |s| s.name.as_str())
    }
}

/// Clips and the rest pose they sample against.
pub struct PoseSource<'a> {
    pub clips: &'a [Clip],
    pub rest_t: &'a [[f32; 3]],
    pub rest_r: &'a [[f32; 4]],
    pub rest_s: &'a [[f32; 3]],
}

/// One rig's immutable clips and rest pose. Duplicate actors share the sampled
/// local transforms, while each actor owns its graph, overlays and pose edits.
pub struct SharedPoses {
    clips: Vec<Clip>,
    rest_t: Vec<[f32; 3]>,
    rest_r: Vec<[f32; 4]>,
    rest_s: Vec<[f32; 3]>,
    samples: Vec<Vec<Sample>>,
}

type Sample = std::sync::OnceLock<Box<[[f32; 10]]>>;

// A cycle need not be a whole number of ticks. For example, a 0.56 s clip
// repeats its sample times every five cycles (168 ticks). Irregular and long
// clips use the original sampler instead of rounding their playback speed.
fn repeat_ticks(duration: f32) -> Option<u32> {
    for cycles in 1..=16_u16 {
        let ticks = f64::from(duration) * f64::from(cycles) * f64::from(SIM_HZ);
        if (1.0..=600.0).contains(&ticks) && (ticks.round() - ticks).abs() < 0.0001 {
            return u32::try_from(genos_math::floor_i32(ticks.round())).ok();
        }
    }
    None
}

impl SharedPoses {
    /// Samples are populated once on first use, with a 4 MiB ceiling per
    /// shared source. Oversized clips continue to sample directly.
    #[must_use]
    pub fn new(clips: Vec<Clip>, rest_t: Vec<[f32; 3]>, rest_r: Vec<[f32; 4]>, rest_s: Vec<[f32; 3]>) -> Self {
        let bytes = rest_t.len().saturating_mul(size_of::<[f32; 10]>()).saturating_add(size_of::<Sample>());
        let mut remaining = 4 * 1024 * 1024 / bytes;
        let samples = clips.iter().map(|clip| {
            let Some(period) = repeat_ticks(clip.duration) else { return Vec::new() };
            let count = usize::try_from(period + 1).unwrap_or(usize::MAX);
            if count > remaining {
                return Vec::new();
            }
            remaining -= count;
            (0..count).map(|_| Sample::new()).collect()
        }).collect();
        Self { clips, rest_t, rest_r, rest_s, samples }
    }

    /// Matching clip tracks and rest channels permit a garment to follow
    /// a body with extra trailing attachment joints.
    #[must_use]
    pub fn can_follow(&self, leader: &Self) -> bool {
        leader.rest_t.starts_with(&self.rest_t)
            && leader.rest_r.starts_with(&self.rest_r)
            && leader.rest_s.starts_with(&self.rest_s)
            && self.clips == leader.clips
    }

    #[must_use]
    pub fn source(&self) -> PoseSource<'_> {
        PoseSource { clips: &self.clips, rest_t: &self.rest_t, rest_r: &self.rest_r, rest_s: &self.rest_s }
    }

    /// Number of distinct clip samples retained across all instances.
    #[must_use]
    pub fn resident_samples(&self) -> usize {
        self.samples.iter().flatten().filter(|slot| slot.get().is_some()).count()
    }

    // Animator graphs never consume root motion or emit gameplay cues. Keep
    // those and partial (distance-throttled) updates on the regular tick path.
    pub(crate) fn sample(&self, graph: &AnimGraph, character: &mut AnimCharacter, frame: AnimFrame) -> bool {
        let joints = character.pose.len();
        if frame.distance_m > character.settings.far_distance_m || character.blend.is_some()
            || joints != self.rest_t.len() || joints != self.rest_r.len() || joints != self.rest_s.len() {
            return false;
        }
        let Some(clip) = graph.states.get(usize::from(character.state)).and_then(AnimState::clip) else { return false };
        let Some(slots) = self.samples.get(usize::from(clip)).filter(|slots| !slots.is_empty()) else { return false };
        consider_transition(graph, character, frame.tick);
        if character.blend.is_some() {
            return false;
        }
        let elapsed = frame.tick.saturating_sub(character.entered_tick);
        let period = u32::try_from(slots.len() - 1).unwrap_or(1);
        // A clip plays its last key at the exact end of a loop. Only the
        // first tick uses its first key, even when those keys differ.
        let phase = if elapsed == 0 { 0 } else { 1 + (elapsed - 1) % period };
        let slot = &slots[usize::try_from(phase).unwrap_or_default()];
        let pose = slot.get_or_init(|| {
            let mut pose = vec![[0.; 10]; joints].into_boxed_slice();
            let duration = self.clips[usize::from(clip)].duration;
            let time = if phase == period { duration } else { state_time(phase, 0, duration) };
            write_clip(&self.source(), clip, time, &mut pose);
            pose
        });
        character.pose.copy_from_slice(pose);
        true
    }
}

/// The sim tick and the distance from the camera, in metres.
#[derive(Clone, Copy, Debug)]
pub struct AnimFrame {
    pub tick: u32,
    pub distance_m: f32,
}

/// A cue whose time the sample crossed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FiredCue {
    pub index: u16,
    pub time: f32,
}

/// What one tick changed. `sample_ms` is the caller's clock around [`tick`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TickReport {
    pub bones: u32,
    pub events: u32,
    pub dropped_events: u32,
    pub sampled_full: bool,
}

struct Played {
    clips: [u16; 8],
    times: [f32; 8],
    lanes: [u8; 8],
    count: usize,
}

impl Played {
    fn empty() -> Self {
        Self {
            clips: [0; 8],
            times: [0.0; 8],
            lanes: [0; 8],
            count: 0,
        }
    }

    fn push(&mut self, clip: u16, time: f32, lane: u8) {
        if let Some(slot) = self.clips.get_mut(self.count) {
            *slot = clip;
            self.times[self.count] = time;
            self.lanes[self.count] = lane;
            self.count += 1;
        }
    }
}

/// Advance one sim tick. Writes `character.pose` and `events`. Does not allocate.
pub fn tick(
    graph: &AnimGraph,
    source: &PoseSource<'_>,
    character: &mut AnimCharacter,
    frame: AnimFrame,
    body: Option<&mut Body>,
    events: &mut [Option<FiredCue>],
) -> TickReport {
    if !character.settings.ik {
        character.pelvis_offset = 0.0;
    }
    let period = far_period(&character.settings);
    let far = frame.distance_m > character.settings.far_distance_m;
    let sampled_full = !far || frame.tick.is_multiple_of(period);
    consider_transition(graph, character, frame.tick);
    let played = sample_pose(graph, source, character, frame.tick, sampled_full);
    apply_root(source, character, body);
    let (events_fired, dropped_events) = fire_cues(graph, character, &played, events);
    remember_times(character, &played);
    TickReport {
        bones: u32::try_from(character.pose.len()).unwrap_or(u32::MAX),
        events: events_fired,
        dropped_events,
        sampled_full,
    }
}

fn far_period(settings: &AnimationSettings) -> u32 {
    let rate = settings.update_rate_far_hz.max(1);
    (SIM_HZ / rate).max(1)
}

fn consider_transition(graph: &AnimGraph, character: &mut AnimCharacter, tick_index: u32) {
    if character.blend.is_some() {
        return;
    }
    let Some(next) = graph.transitions.iter().find(|transition| {
        transition.from == character.state
            && transition.when.holds(&character.params)
            && (transition.after <= 0.0 || pose_time(tick_index.saturating_sub(character.entered_tick)) >= transition.after)
    }) else {
        return;
    };
    character.blend = Some(Blend {
        to: next.to,
        start_tick: tick_index,
        from_entered: character.entered_tick,
        duration: next.duration,
    });
}

fn sample_pose(
    graph: &AnimGraph,
    source: &PoseSource<'_>,
    character: &mut AnimCharacter,
    tick_index: u32,
    sampled_full: bool,
) -> Played {
    let joints = character.pose.len();
    if !sampled_full {
        let time = state_time(
            tick_index,
            character.entered_tick,
            duration_of(graph, source, character.state),
        );
        sample_root(graph, source, character, time);
        return played_root(graph, character.state, time);
    }
    if let Some(blend) = character.blend {
        return sample_blend(graph, source, character, tick_index, blend, joints);
    }
    let time = state_time(
        tick_index,
        character.entered_tick,
        duration_of(graph, source, character.state),
    );
    let mut played = Played::empty();
    eval_state(
        graph,
        source,
        character.state,
        time,
        character,
        &mut Eval {
            dest: 0,
            lane: 0,
            played: &mut played,
        },
    );
    character.pose.copy_from_slice(&character.scratch[..joints]);
    played
}

fn sample_blend(
    graph: &AnimGraph,
    source: &PoseSource<'_>,
    character: &mut AnimCharacter,
    tick_index: u32,
    blend: Blend,
    joints: usize,
) -> Played {
    let from_time = state_time(
        tick_index,
        blend.from_entered,
        duration_of(graph, source, character.state),
    );
    let to_time = state_time(
        tick_index,
        blend.start_tick,
        duration_of(graph, source, blend.to),
    );
    let weight = if blend.duration <= 0.0 {
        1.0
    } else {
        (pose_time(tick_index.saturating_sub(blend.start_tick)) / blend.duration).min(1.0)
    };
    let mut from_played = Played::empty();
    let mut to_played = Played::empty();
    eval_state(
        graph,
        source,
        character.state,
        from_time,
        character,
        &mut Eval {
            dest: 0,
            lane: 0,
            played: &mut from_played,
        },
    );
    character.hold.copy_from_slice(&character.scratch[..joints]);
    eval_state(
        graph,
        source,
        blend.to,
        to_time,
        character,
        &mut Eval {
            dest: 0,
            lane: 1,
            played: &mut to_played,
        },
    );
    blend_poses(
        &character.hold,
        &character.scratch[..joints],
        weight,
        &mut character.pose,
    );
    if weight >= 1.0 {
        character.state = blend.to;
        character.entered_tick = blend.start_tick;
        character.blend = None;
    }
    let mut played = from_played;
    for index in 0..to_played.count {
        played.push(to_played.clips[index], to_played.times[index], 1);
    }
    played
}

fn duration_of(graph: &AnimGraph, source: &PoseSource<'_>, state: u16) -> f32 {
    let Some(state) = graph.states.get(usize::from(state)) else {
        return 0.0;
    };
    let mut duration = 0.0f32;
    match &state.node {
        Node::Clip(clip) => duration = clip_duration(source, *clip),
        Node::Blend1D { keys, .. } => {
            for (_, clip) in keys {
                duration = duration.max(clip_duration(source, *clip));
            }
        }
        Node::Blend2D { clips, .. } => {
            for clip in clips {
                duration = duration.max(clip_duration(source, *clip));
            }
        }
    }
    duration
}

fn clip_duration(source: &PoseSource<'_>, clip: u16) -> f32 {
    source
        .clips
        .get(usize::from(clip))
        .map_or(0.0, |clip| clip.duration)
}

struct Eval<'a> {
    dest: usize,
    lane: u8,
    played: &'a mut Played,
}

fn state_time(tick_index: u32, entered: u32, duration: f32) -> f32 {
    let mut time = pose_time(tick_index.saturating_sub(entered));
    if duration > 0.0 {
        let mut guard = 0u32;
        while time > duration && guard < 10_000 {
            time -= duration;
            guard += 1;
        }
    }
    time
}

fn eval_state(
    graph: &AnimGraph,
    source: &PoseSource<'_>,
    state: u16,
    time: f32,
    character: &mut AnimCharacter,
    out: &mut Eval<'_>,
) {
    let Some(plan) = plan_state(graph, state, &character.params) else {
        return;
    };
    match plan {
        Plan::Clip(clip) => {
            write_at(source, clip, time, character, out.dest);
            out.played.push(clip, time, out.lane);
        }
        Plan::Blend1D {
            left,
            right,
            weight,
        } => {
            blend_pair(source, left, right, weight, time, character, out);
        }
        Plan::Blend2D { tx, ty, clips } => {
            blend_2d(source, character, tx, ty, clips, time, out);
        }
    }
}

#[derive(Clone, Copy)]
enum Plan {
    Clip(u16),
    Blend1D { left: u16, right: u16, weight: f32 },
    Blend2D { tx: f32, ty: f32, clips: [u16; 4] },
}

fn plan_state(graph: &AnimGraph, state: u16, params: &[f32]) -> Option<Plan> {
    let node = &graph.states.get(usize::from(state))?.node;
    Some(match node {
        Node::Clip(clip) => Plan::Clip(*clip),
        Node::Blend1D { param, keys } => {
            let (left, right, weight) = blend_span(
                keys,
                params.get(usize::from(*param)).copied().unwrap_or(0.0),
            )?;
            Plan::Blend1D {
                left,
                right,
                weight,
            }
        }
        Node::Blend2D {
            x,
            y,
            min,
            max,
            clips,
        } => Plan::Blend2D {
            tx: axis_weight(
                params.get(usize::from(*x)).copied().unwrap_or(0.0),
                min[0],
                max[0],
            ),
            ty: axis_weight(
                params.get(usize::from(*y)).copied().unwrap_or(0.0),
                min[1],
                max[1],
            ),
            clips: *clips,
        },
    })
}

fn write_at(
    source: &PoseSource<'_>,
    clip: u16,
    time: f32,
    character: &mut AnimCharacter,
    dest: usize,
) {
    let joints = character.pose.len();
    let start = dest.saturating_mul(joints);
    let end = start.saturating_add(joints).min(character.scratch.len());
    if start >= end {
        return;
    }
    write_clip(source, clip, time, &mut character.scratch[start..end]);
}

fn write_clip(source: &PoseSource<'_>, clip: u16, time: f32, dest: &mut [[f32; 10]]) {
    let Some(clip) = source.clips.get(usize::from(clip)) else {
        return;
    };
    let count = dest
        .len()
        .min(source.rest_t.len())
        .min(source.rest_r.len())
        .min(source.rest_s.len());
    sample_clip(
        clip,
        &source.rest_t[..count],
        &source.rest_r[..count],
        &source.rest_s[..count],
        time,
        &mut dest[..count],
    );
}

fn blend_pair(
    source: &PoseSource<'_>,
    left: u16,
    right: u16,
    weight: f32,
    time: f32,
    character: &mut AnimCharacter,
    out: &mut Eval<'_>,
) {
    let joints = character.pose.len();
    let dest = out.dest;
    write_at(source, left, time, character, dest + 1);
    write_at(source, right, time, character, dest + 2);
    blend_indexed(
        character,
        (dest + 1) * joints,
        (dest + 2) * joints,
        dest * joints,
        joints,
        weight,
    );
    out.played.push(left, time, out.lane);
    if right != left {
        out.played.push(right, time, out.lane);
    }
}

fn blend_span(keys: &[(f32, u16)], value: f32) -> Option<(u16, u16, f32)> {
    let first = keys.first()?;
    if keys.len() == 1 || value <= first.0 {
        return Some((first.1, first.1, 0.0));
    }
    let last = keys.last()?;
    if value >= last.0 {
        return Some((last.1, last.1, 0.0));
    }
    let mut index = 0usize;
    while index + 1 < keys.len() && keys[index + 1].0 < value {
        index += 1;
    }
    let left = keys.get(index)?;
    let right = keys.get(index + 1)?;
    let span = right.0 - left.0;
    let weight = if span <= 0.0 {
        0.0
    } else {
        (value - left.0) / span
    };
    Some((left.1, right.1, weight))
}

fn blend_2d(
    source: &PoseSource<'_>,
    character: &mut AnimCharacter,
    tx: f32,
    ty: f32,
    clips: [u16; 4],
    time: f32,
    out: &mut Eval<'_>,
) {
    let joints = character.pose.len();
    let dest = out.dest;
    write_at(source, clips[0], time, character, dest + 1);
    write_at(source, clips[1], time, character, dest + 2);
    blend_indexed(
        character,
        (dest + 1) * joints,
        (dest + 2) * joints,
        (dest + 3) * joints,
        joints,
        tx,
    );
    write_at(source, clips[2], time, character, dest + 1);
    write_at(source, clips[3], time, character, dest + 2);
    blend_indexed(
        character,
        (dest + 1) * joints,
        (dest + 2) * joints,
        (dest + 4) * joints,
        joints,
        tx,
    );
    blend_indexed(
        character,
        (dest + 3) * joints,
        (dest + 4) * joints,
        dest * joints,
        joints,
        ty,
    );
    for clip in clips {
        out.played.push(clip, time, out.lane);
    }
}

fn blend_indexed(
    character: &mut AnimCharacter,
    left: usize,
    right: usize,
    dest: usize,
    joints: usize,
    weight: f32,
) {
    for joint in 0..joints {
        let Some(a) = character.scratch.get(left + joint).copied() else {
            return;
        };
        let Some(b) = character.scratch.get(right + joint).copied() else {
            return;
        };
        if let Some(slot) = character.scratch.get_mut(dest + joint) {
            *slot = mix_trs(a, b, weight);
        }
    }
}

fn blend_poses(from: &[[f32; 10]], to: &[[f32; 10]], weight: f32, dest: &mut [[f32; 10]]) {
    for (slot, (left, right)) in dest.iter_mut().zip(from.iter().zip(to.iter())) {
        *slot = mix_trs(*left, *right, weight);
    }
}

fn mix_trs(left: [f32; 10], right: [f32; 10], weight: f32) -> [f32; 10] {
    let mut out = [0.0; 10];
    for index in 0..3 {
        out[index] = left[index] + (right[index] - left[index]) * weight;
        out[index + 7] = left[index + 7] + (right[index + 7] - left[index + 7]) * weight;
    }
    let a = Quat::new(left[3], left[4], left[5], left[6]);
    let b = Quat::new(right[3], right[4], right[5], right[6]);
    let blended = a.slerp(b, weight);
    out[3] = blended.x;
    out[4] = blended.y;
    out[5] = blended.z;
    out[6] = blended.w;
    out
}

fn axis_weight(value: f32, min: f32, max: f32) -> f32 {
    let span = max - min;
    if span <= 0.0 {
        0.0
    } else {
        ((value - min) / span).clamp(0.0, 1.0)
    }
}

fn sample_root(
    graph: &AnimGraph,
    source: &PoseSource<'_>,
    character: &mut AnimCharacter,
    time: f32,
) {
    let joints = character.pose.len();
    character.hold.copy_from_slice(&character.pose);
    let mut played = Played::empty();
    eval_state(
        graph,
        source,
        character.state,
        time,
        character,
        &mut Eval {
            dest: 0,
            lane: 0,
            played: &mut played,
        },
    );
    if joints > 0 {
        let root = character.scratch[0];
        character.pose.copy_from_slice(&character.hold);
        character.pose[0] = root;
    }
}

fn played_root(graph: &AnimGraph, state: u16, time: f32) -> Played {
    let mut played = Played::empty();
    let Some(state) = graph.states.get(usize::from(state)) else {
        return played;
    };
    match &state.node {
        Node::Clip(clip) => played.push(*clip, time, 0),
        Node::Blend1D { keys, .. } => {
            for (_, clip) in keys {
                played.push(*clip, time, 0);
            }
        }
        Node::Blend2D { clips, .. } => {
            for clip in clips {
                played.push(*clip, time, 0);
            }
        }
    }
    played
}

fn apply_root(source: &PoseSource<'_>, character: &mut AnimCharacter, body: Option<&mut Body>) {
    let Some(sampled) = character.pose.first().copied() else {
        return;
    };
    if let (Some(prev), Some(body)) = (character.prev_root, body) {
        let delta = Vec3::new(
            sampled[0] - prev[0],
            sampled[1] - prev[1],
            sampled[2] - prev[2],
        );
        body.position += body.orientation.rotate(delta);
        let previous = Quat::new(prev[3], prev[4], prev[5], prev[6]);
        let next = Quat::new(sampled[3], sampled[4], sampled[5], sampled[6]);
        let delta_rot = hamilton(conjugate(previous), next);
        body.orientation = hamilton(body.orientation, delta_rot);
        if let Some(rest) = source.rest_t.first() {
            character.pose[0][0] = rest[0];
            character.pose[0][1] = rest[1];
            character.pose[0][2] = rest[2];
        }
        if let Some(rest) = source.rest_r.first() {
            character.pose[0][3] = rest[0];
            character.pose[0][4] = rest[1];
            character.pose[0][5] = rest[2];
            character.pose[0][6] = rest[3];
        }
    }
    character.prev_root = Some(sampled);
}

fn fire_cues(
    graph: &AnimGraph,
    character: &AnimCharacter,
    played: &Played,
    events: &mut [Option<FiredCue>],
) -> (u32, u32) {
    let mut fired = 0u32;
    let mut dropped = 0u32;
    let mut slot = 0usize;
    for index in 0..played.count {
        let time = played.times[index];
        let previous = if played.lanes[index] == 0 {
            character.prev_time
        } else {
            character.prev_to_time
        };
        for (cue_index, cue) in graph.cues.iter().enumerate() {
            if cue.clip != played.clips[index] || !crossed(previous, time, cue.time) {
                continue;
            }
            let event = FiredCue {
                index: u16::try_from(cue_index).unwrap_or(u16::MAX),
                time: cue.time,
            };
            if let Some(dest) = events.get_mut(slot) {
                *dest = Some(event);
                slot += 1;
                fired += 1;
            } else {
                dropped += 1;
            }
        }
    }
    (fired, dropped)
}

fn crossed(previous: Option<f32>, time: f32, cue: f32) -> bool {
    match previous {
        None => cue <= time,
        Some(previous) if time >= previous => cue > previous && cue <= time,
        Some(previous) => cue > previous || cue <= time,
    }
}

fn remember_times(character: &mut AnimCharacter, played: &Played) {
    let mut from_time = None;
    let mut to_time = None;
    for index in 0..played.count {
        if played.lanes[index] == 0 {
            from_time = Some(played.times[index]);
        } else {
            to_time = Some(played.times[index]);
        }
    }
    if character.blend.is_none() {
        character.prev_time = to_time.or(from_time);
        character.prev_to_time = None;
    } else {
        character.prev_time = from_time;
        character.prev_to_time = to_time;
    }
}

fn conjugate(quat: Quat) -> Quat {
    Quat::new(-quat.x, -quat.y, -quat.z, quat.w)
}

fn hamilton(left: Quat, right: Quat) -> Quat {
    Quat::new(
        left.w * right.x + left.x * right.w + left.y * right.z - left.z * right.y,
        left.w * right.y - left.x * right.z + left.y * right.w + left.z * right.x,
        left.w * right.z + left.x * right.y - left.y * right.x + left.z * right.w,
        left.w * right.w - left.x * right.x - left.y * right.y - left.z * right.z,
    )
}

fn on_off(value: bool) -> &'static str {
    if value {
        "on"
    } else {
        "off"
    }
}

fn parse_count(value: &str, min: u32, max: u32, name: &str) -> Result<u32, String> {
    let parsed: u32 = value
        .trim()
        .parse()
        .map_err(|_| format!("{name} needs a number, got {value}"))?;
    if !(min..=max).contains(&parsed) {
        return Err(format!("{name} is {min} to {max}, got {value}"));
    }
    Ok(parsed)
}

fn parse_distance(value: &str) -> Result<f32, String> {
    let distance: f32 = value
        .trim()
        .parse()
        .map_err(|_| format!("far_distance_m needs a number, got {value}"))?;
    if !distance.is_finite() || distance < 0.0 {
        return Err(format!("far_distance_m is zero or more, got {value}"));
    }
    Ok(distance)
}

fn parse_switch(value: &str, name: &str) -> Result<bool, String> {
    match value.trim() {
        "on" | "true" | "1" => Ok(true),
        "off" | "false" | "0" => Ok(false),
        _ => Err(format!("{name} is on or off, got {value}")),
    }
}

/// The names a graph's text may use: its parameters, and the clips by name.
#[derive(Clone, Debug)]
struct Names {
    params: Vec<String>,
    clips: Vec<String>,
}

impl Default for Names {
    fn default() -> Self {
        Self { params: PARAMS.iter().map(|p| (*p).to_owned()).collect(), clips: Vec::new() }
    }
}

impl Names {
    fn param(&self, name: &str) -> Result<u8, String> {
        self.params
            .iter()
            .position(|param| param == name)
            .and_then(|index| u8::try_from(index).ok())
            .ok_or_else(|| format!("unknown animation param {name}"))
    }

    /// A clip by index, or by name when the graph was given clip names.
    fn clip(&self, value: Option<&Value>) -> Result<u16, String> {
        match value {
            Some(v) if v.as_str().is_some() => {
                let name = v.as_str().unwrap_or_default();
                self.clips.iter().position(|c| c == name).and_then(|i| u16::try_from(i).ok()).ok_or_else(|| format!("unknown clip {name}"))
            }
            other => u16::try_from(other.and_then(Value::as_u64).unwrap_or(0)).map_err(|_| "clip index".to_string()),
        }
    }
}

fn split_cmp(text: &str, names: &Names) -> Result<Instr, String> {
    let (op, cmp) = if text.contains(">=") {
        (">=", Cmp::Ge)
    } else if text.contains("<=") {
        ("<=", Cmp::Le)
    } else if text.contains('>') {
        (">", Cmp::Gt)
    } else if text.contains('<') {
        ("<", Cmp::Lt)
    } else {
        return Err(format!("predicate needs a comparison, got {text}"));
    };
    let Some((name, raw)) = text.split_once(op) else {
        return Err(format!("predicate needs a comparison, got {text}"));
    };
    let param = names.param(name.trim())?;
    let value: f32 = raw
        .trim()
        .parse()
        .map_err(|_| format!("predicate needs a number, got {text}"))?;
    if !value.is_finite() {
        return Err(format!("predicate needs a number, got {text}"));
    }
    Ok(Instr { param, cmp, value })
}

fn f32_of(value: f64) -> f32 {
    if !value.is_finite() {
        return 0.0;
    }
    format!("{value}").parse().unwrap_or(0.0)
}


fn graph_from(value: &Value, names: &Names) -> Result<AnimGraph, String> {
    let states = value
        .get("states")
        .and_then(Value::as_array)
        .ok_or("graph needs states")?;
    let mut parsed = Vec::new();
    for state in states {
        parsed.push(state_from(state, names)?);
    }
    let mut transitions = Vec::new();
    if let Some(items) = value.get("transitions").and_then(Value::as_array) {
        for item in items {
            transitions.push(transition_from(item, &parsed, names)?);
        }
    }
    let mut cues = Vec::new();
    if let Some(items) = value.get("cues").and_then(Value::as_array) {
        for item in items {
            cues.push(cue_from(item, names)?);
        }
    }
    Ok(AnimGraph {
        states: parsed,
        transitions,
        cues,
    })
}

fn state_from(value: &Value, names: &Names) -> Result<AnimState, String> {
    let name = value
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or("state")
        .to_string();
    let node = if let Some(clip) = value.get("clip") {
        Node::Clip(names.clip(Some(clip))?)
    } else if let Some(blend) = value.get("blend1d") {
        blend_1d_from(blend, names)?
    } else if let Some(blend) = value.get("blend2d") {
        blend_2d_from(blend, names)?
    } else {
        return Err("state needs clip, blend1d, or blend2d".into());
    };
    Ok(AnimState { name, node })
}

fn blend_1d_from(value: &Value, names: &Names) -> Result<Node, String> {
    let param = names.param(
        value
            .get("param")
            .and_then(Value::as_str)
            .unwrap_or("speed"),
    )?;
    let mut keys = Vec::new();
    let rows = value
        .get("keys")
        .and_then(Value::as_array)
        .ok_or("blend1d needs keys")?;
    for row in rows {
        let row = row.as_array().ok_or("blend1d key")?;
        let at = f32_of(row.first().and_then(Value::as_f64).unwrap_or(0.0));
        let clip = names.clip(row.get(1))?;
        keys.push((at, clip));
    }
    keys.sort_by(|left, right| left.0.total_cmp(&right.0));
    Ok(Node::Blend1D { param, keys })
}

fn blend_2d_from(value: &Value, names: &Names) -> Result<Node, String> {
    let x = names.param(value.get("x").and_then(Value::as_str).unwrap_or("vx"))?;
    let y = names.param(value.get("y").and_then(Value::as_str).unwrap_or("vz"))?;
    let min = pair(value.get("min"))?;
    let max = pair(value.get("max"))?;
    let clips_value = value
        .get("clips")
        .and_then(Value::as_array)
        .ok_or("blend2d needs clips")?;
    if clips_value.len() != 4 {
        return Err("blend2d needs four clips".into());
    }
    let mut clips = [0u16; 4];
    for (index, clip) in clips_value.iter().enumerate() {
        clips[index] = names.clip(Some(clip))?;
    }
    Ok(Node::Blend2D {
        x,
        y,
        min,
        max,
        clips,
    })
}

fn pair(value: Option<&Value>) -> Result<[f32; 2], String> {
    let row = value
        .and_then(Value::as_array)
        .ok_or("blend2d needs min and max")?;
    let x = f32_of(row.first().and_then(Value::as_f64).unwrap_or(0.0));
    let y = f32_of(row.get(1).and_then(Value::as_f64).unwrap_or(0.0));
    Ok([x, y])
}

fn transition_from(value: &Value, states: &[AnimState], names: &Names) -> Result<Transition, String> {
    let from = state_index(
        states,
        value.get("from").and_then(Value::as_str).unwrap_or(""),
    )?;
    let to = state_index(
        states,
        value.get("to").and_then(Value::as_str).unwrap_or(""),
    )?;
    let duration = f32_of(value.get("duration").and_then(Value::as_f64).unwrap_or(0.0));
    let when = Predicate::compile_with(value.get("when").and_then(Value::as_str).unwrap_or(""), names)?;
    let after = f32_of(value.get("after").and_then(Value::as_f64).unwrap_or(0.0)).max(0.0);
    Ok(Transition {
        from,
        to,
        duration,
        when,
        after,
    })
}

fn state_index(states: &[AnimState], name: &str) -> Result<u16, String> {
    states
        .iter()
        .position(|state| state.name == name)
        .and_then(|index| u16::try_from(index).ok())
        .ok_or_else(|| format!("unknown animation state {name}"))
}

fn cue_from(value: &Value, names: &Names) -> Result<AnimCue, String> {
    let clip = names.clip(value.get("clip"))?;
    let time = f32_of(value.get("time").and_then(Value::as_f64).unwrap_or(0.0));
    let name = value
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or("cue")
        .to_string();
    Ok(AnimCue { clip, time, name })
}
