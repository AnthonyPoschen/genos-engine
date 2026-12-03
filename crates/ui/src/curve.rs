#![expect(
    unreachable_pub,
    reason = "sibling modules call these; lib.rs re-exports the agent-facing types"
)]

//! Curve editor. Each channel is a cubic through keyframes.
//!
//! Hermite and Bezier read the same tangent offsets. Hermite treats a drag as
//! a mirrored slope. Bezier leaves the other tangent where it was. The sample
//! count is fixed, so the same keys always produce the same segments.

use crate::handles::{bezier, mirror, snap, GrabKind, Ink, Interpolation, KeyState, Target};
use crate::layout::Rect;
use crate::Segment;

const STEP: f32 = 1.0 / 16.0;
const KEY_RADIUS: f32 = 7.0;
const TAN_RADIUS: f32 = 6.0;
const COLUMN: f32 = 132.0;
const RULER: f32 = 18.0;
const MAX_KEYS: usize = 32;

const GRID: [f32; 3] = [0.28, 0.28, 0.30];
const RULER_BG: [f32; 3] = [0.12, 0.12, 0.13];
const LOOP_TINT: [f32; 3] = [0.20, 0.24, 0.18];
const PLAYHEAD: [f32; 3] = [0.93, 0.93, 0.90];
const TEXT: [f32; 3] = [0.86, 0.86, 0.84];
const COLUMN_BG: [f32; 3] = [0.14, 0.14, 0.15];

/// One keyframe.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Key {
    pub id: u32,
    pub state: KeyState,
}

/// X, Y, or Z. The colour is the curve's colour.
#[derive(Clone, Debug, PartialEq)]
pub struct Channel {
    pub id: u32,
    pub name: &'static str,
    pub color: [f32; 3],
    pub row: u32,
    pub interpolation: Interpolation,
    pub keys: Vec<Key>,
}

/// Pan, zoom, the playhead, snapping, and the loop range.
#[derive(Clone, Debug, PartialEq)]
pub struct CurveView {
    pub origin_time: f32,
    pub origin_value: f32,
    pub seconds_per_pixel: f32,
    pub values_per_pixel: f32,
    pub playhead: f32,
    pub snap: f32,
    pub loop_on: bool,
    pub loop_start: f32,
    pub loop_end: f32,
}

/// The channels and the view over them.
#[derive(Clone, Debug, PartialEq)]
pub struct Curve {
    pub channels: Vec<Channel>,
    pub view: CurveView,
    next_id: u32,
}

impl Curve {
    /// Three channels of an ease from 0 to 1, the shape of a scale curve.
    #[must_use]
    pub fn demo() -> Self {
        let flat = KeyState {
            time: 0.0,
            value: 0.0,
            tan_in: [-0.12, 0.0],
            tan_out: [0.2, 0.0],
        };
        let end = KeyState {
            time: 0.6,
            value: 1.0,
            tan_in: [-0.2, 0.0],
            tan_out: [0.12, 0.0],
        };
        Self {
            channels: vec![
                channel(1, "X", [0.90, 0.28, 0.24], 7, flat, end),
                channel(
                    2,
                    "Y",
                    [0.30, 0.78, 0.36],
                    8,
                    KeyState {
                        tan_out: [0.16, 0.04],
                        ..flat
                    },
                    KeyState {
                        tan_in: [-0.16, -0.04],
                        ..end
                    },
                ),
                channel(
                    3,
                    "Z",
                    [0.32, 0.52, 0.92],
                    9,
                    KeyState {
                        value: 0.15,
                        ..flat
                    },
                    KeyState {
                        value: 0.55,
                        tan_in: [-0.18, 0.0],
                        ..end
                    },
                ),
            ],
            view: CurveView {
                origin_time: -0.08,
                origin_value: -0.25,
                seconds_per_pixel: 0.0012,
                values_per_pixel: 0.008,
                playhead: 0.3,
                snap: 0.0,
                loop_on: true,
                loop_start: 0.0,
                loop_end: 0.6,
            },
            next_id: 40,
        }
    }

    #[must_use]
    pub fn channel(&self, id: u32) -> Option<&Channel> {
        self.channels.iter().find(|channel| channel.id == id)
    }

    pub fn channel_mut(&mut self, id: u32) -> Option<&mut Channel> {
        self.channels.iter_mut().find(|channel| channel.id == id)
    }

    /// `(channel index, key index)` for a key id.
    #[must_use]
    pub fn locate(&self, id: u32) -> Option<(usize, usize)> {
        for (channel_index, channel) in self.channels.iter().enumerate() {
            if let Some(key_index) = channel.keys.iter().position(|key| key.id == id) {
                return Some((channel_index, key_index));
            }
        }
        None
    }

    #[must_use]
    pub fn key_state(&self, id: u32) -> Option<KeyState> {
        let (channel, index) = self.locate(id)?;
        Some(self.channels[channel].keys[index].state)
    }

    pub fn set_key_state(&mut self, id: u32, state: KeyState) -> bool {
        let Some((channel, _)) = self.locate(id) else {
            return false;
        };
        let Some(key) = self.channels[channel]
            .keys
            .iter_mut()
            .find(|key| key.id == id)
        else {
            return false;
        };
        key.state = state;
        sort_keys(&mut self.channels[channel].keys);
        true
    }

    /// Insert a key and return its id. `None` when the channel is missing or full.
    pub fn insert(&mut self, channel_id: u32, mut state: KeyState) -> Option<u32> {
        if self
            .channel(channel_id)
            .is_none_or(|channel| channel.keys.len() >= MAX_KEYS)
        {
            return None;
        }
        state.time = snap(state.time, self.view.snap);
        let id = self.next_id;
        self.next_id += 1;
        let channel = self.channel_mut(channel_id)?;
        channel.keys.push(Key { id, state });
        sort_keys(&mut channel.keys);
        Some(id)
    }

    /// Put a key back. Undo of a remove, and redo of an insert, call this with the original id.
    pub fn restore(&mut self, channel_id: u32, id: u32, state: KeyState) {
        if self.set_key_state(id, state) {
            return;
        }
        if id >= self.next_id {
            self.next_id = id + 1;
        }
        let Some(channel) = self.channel_mut(channel_id) else {
            return;
        };
        channel.keys.push(Key { id, state });
        sort_keys(&mut channel.keys);
    }

    pub fn remove(&mut self, id: u32) -> Option<(u32, KeyState)> {
        let (channel_index, _) = self.locate(id)?;
        let channel = &mut self.channels[channel_index];
        let index = channel.keys.iter().position(|key| key.id == id)?;
        let key = channel.keys.remove(index);
        Some((channel.id, key.state))
    }

    /// Value of `channel` at `time`, looping when the view says so.
    #[must_use]
    pub fn value_at(&self, channel_id: u32, time: f32) -> Option<f32> {
        let channel = self.channel(channel_id)?;
        if channel.keys.is_empty() {
            return Some(0.0);
        }
        let time = self.wrap(time);
        let keys = &channel.keys;
        let first = keys[0].state;
        if time <= first.time {
            return Some(first.value);
        }
        let last = keys[keys.len() - 1].state;
        if time >= last.time {
            return Some(last.value);
        }
        let span = keys
            .windows(2)
            .find(|pair| pair[0].state.time <= time && time <= pair[1].state.time)?;
        Some(sample_span(
            &span[0].state,
            &span[1].state,
            channel.interpolation,
            time,
        ))
    }

    fn wrap(&self, time: f32) -> f32 {
        if !self.view.loop_on {
            return time;
        }
        let span = self.view.loop_end - self.view.loop_start;
        if span <= 1.0e-4 {
            return time;
        }
        let n = ((time - self.view.loop_start) / span).floor();
        time - n * span
    }

    #[must_use]
    pub fn to_screen(&self, plot: Rect, time: f32, value: f32) -> [f32; 2] {
        let x = plot.x + (time - self.view.origin_time) / self.view.seconds_per_pixel;
        let y = plot.y + plot.h - (value - self.view.origin_value) / self.view.values_per_pixel;
        [x, y]
    }

    #[must_use]
    pub fn to_curve(&self, plot: Rect, x: f32, y: f32) -> [f32; 2] {
        let time = self.view.origin_time + (x - plot.x) * self.view.seconds_per_pixel;
        let value = self.view.origin_value + (plot.y + plot.h - y) * self.view.values_per_pixel;
        [time, value]
    }

    /// Zoom about a plot pixel. `wheel` positive zooms in.
    pub fn zoom_at(&mut self, plot: Rect, x: f32, y: f32, wheel: f32) {
        if wheel.abs() <= f32::EPSILON || plot.w <= 0.0 {
            return;
        }
        let [time, value] = self.to_curve(plot, x, y);
        let factor = if wheel > 0.0 { 0.9 } else { 1.1 };
        self.view.seconds_per_pixel = (self.view.seconds_per_pixel * factor).clamp(1.0e-4, 0.05);
        self.view.values_per_pixel = (self.view.values_per_pixel * factor).clamp(1.0e-4, 0.05);
        self.view.origin_time = time - (x - plot.x) * self.view.seconds_per_pixel;
        self.view.origin_value = value - (plot.y + plot.h - y) * self.view.values_per_pixel;
    }
}

fn channel(
    id: u32,
    name: &'static str,
    color: [f32; 3],
    row: u32,
    start: KeyState,
    end: KeyState,
) -> Channel {
    Channel {
        id,
        name,
        color,
        row,
        interpolation: Interpolation::Hermite,
        keys: vec![
            Key {
                id: id * 10 + 1,
                state: start,
            },
            Key {
                id: id * 10 + 2,
                state: end,
            },
        ],
    }
}

fn sort_keys(keys: &mut [Key]) {
    keys.sort_by(|a, b| a.state.time.total_cmp(&b.state.time).then(a.id.cmp(&b.id)));
}

fn sample_span(start: &KeyState, end: &KeyState, interpolation: Interpolation, time: f32) -> f32 {
    let span = end.time - start.time;
    if span <= 1.0e-6 {
        return start.value;
    }
    let mut step = 0.0;
    let mut previous_time = start.time;
    let mut previous_value = start.value;
    while step < 1.0 {
        let next = (step + STEP).min(1.0);
        let [sample_time, sample_value] = point_at(start, end, interpolation, next);
        if sample_time >= time || next >= 1.0 {
            let gap = sample_time - previous_time;
            let weight = if gap.abs() <= 1.0e-6 {
                0.0
            } else {
                ((time - previous_time) / gap).clamp(0.0, 1.0)
            };
            return previous_value + (sample_value - previous_value) * weight;
        }
        previous_time = sample_time;
        previous_value = sample_value;
        step = next;
    }
    end.value
}

fn point_at(a: &KeyState, b: &KeyState, interpolation: Interpolation, u: f32) -> [f32; 2] {
    match interpolation {
        Interpolation::Bezier => {
            let p0 = [a.time, a.value];
            let p1 = [a.time + a.tan_out[0], a.value + a.tan_out[1]];
            let p2 = [b.time + b.tan_in[0], b.value + b.tan_in[1]];
            let p3 = [b.time, b.value];
            [
                bezier(u, p0[0], p1[0], p2[0], p3[0]),
                bezier(u, p0[1], p1[1], p2[1], p3[1]),
            ]
        }
        Interpolation::Hermite => {
            let span = b.time - a.time;
            let m0 = slope(a.tan_out) * span;
            let m1 = slope(b.tan_in) * span;
            let time = a.time + (b.time - a.time) * u;
            let value = hermite(u, a.value, b.value, m0, m1);
            [time, value]
        }
    }
}

fn slope(offset: [f32; 2]) -> f32 {
    if offset[0].abs() <= 1.0e-4 {
        0.0
    } else {
        offset[1] / offset[0]
    }
}

fn hermite(u: f32, p0: f32, p1: f32, m0: f32, m1: f32) -> f32 {
    let u2 = u * u;
    let u3 = u2 * u;
    (2.0 * u3 - 3.0 * u2 + 1.0) * p0
        + (u3 - 2.0 * u2 + u) * m0
        + (-2.0 * u3 + 3.0 * u2) * p1
        + (u3 - u2) * m1
}

/// Rewrite every span's tangents for an ease.
///
/// Each item is `(key id, before, after)`. `None` when `kind` is unknown.
#[must_use]
pub fn ease(channel: &Channel, kind: &str) -> Option<Vec<(u32, KeyState, KeyState)>> {
    if channel.keys.len() < 2 {
        return None;
    }
    let mut after: Vec<KeyState> = channel.keys.iter().map(|key| key.state).collect();
    for index in 0..channel.keys.len() - 1 {
        let a = after[index];
        let b = after[index + 1];
        let span = b.time - a.time;
        if span <= 1.0e-4 {
            continue;
        }
        let (out, inn) = ease_handles(span, b.value - a.value, kind)?;
        after[index].tan_out = out;
        after[index + 1].tan_in = inn;
    }
    Some(
        channel
            .keys
            .iter()
            .zip(after)
            .map(|(key, state)| (key.id, key.state, state))
            .collect(),
    )
}

fn ease_handles(span: f32, dv: f32, kind: &str) -> Option<([f32; 2], [f32; 2])> {
    let third = span * 0.33;
    match kind {
        "in_out" => Some(([third, 0.0], [-third, 0.0])),
        "in" => Some(([third, 0.0], [-third * 0.25, -dv * 0.85])),
        "out" => Some(([third * 0.25, dv * 0.85], [-third, 0.0])),
        _ => None,
    }
}

/// Apply a Hermite mirror when `side` is dragged. Bezier keeps the other side.
#[must_use]
pub fn dragged_tangent(
    state: KeyState,
    side_out: bool,
    offset: [f32; 2],
    interpolation: Interpolation,
) -> KeyState {
    let mut next = state;
    if side_out {
        next.tan_out = offset;
        if interpolation == Interpolation::Hermite {
            next.tan_in = mirror(offset);
        }
    } else {
        next.tan_in = offset;
        if interpolation == Interpolation::Hermite {
            next.tan_out = mirror(offset);
        }
    }
    next
}

/// Draw the channel column and the plot into `content`.
///
/// `show_tangents` is true for a key whose handles should be drawn.
pub fn draw<F>(curve: &Curve, content: Rect, show_tangents: F) -> Ink
where
    F: Fn(u32) -> bool,
{
    let mut ink = Ink::default();
    let column = Rect {
        x: content.x,
        y: content.y,
        w: COLUMN.min(content.w),
        h: content.h,
    };
    let plot = Rect {
        x: column.x + column.w,
        y: content.y,
        w: (content.w - column.w).max(0.0),
        h: content.h,
    };
    ink.rect(column, COLUMN_BG);
    draw_rows(&mut ink, curve, column);
    draw_plot(&mut ink, curve, plot, &show_tangents);
    ink
}

fn row_stride(index: usize) -> f32 {
    match index {
        0 => 0.0,
        1 => 1.0,
        2 => 2.0,
        _ => 3.0,
    }
}

fn draw_rows(ink: &mut Ink, curve: &Curve, column: Rect) {
    let row_h = 22.0;
    for (index, channel) in curve.channels.iter().enumerate() {
        let y = column.y + 8.0 + row_stride(index) * row_h;
        let rect = Rect {
            x: column.x + 4.0,
            y,
            w: (column.w - 8.0).max(0.0),
            h: row_h - 2.0,
        };
        ink.rect(
            Rect {
                x: rect.x,
                y: rect.y + 4.0,
                w: 10.0,
                h: 10.0,
            },
            channel.color,
        );
        ink.label(channel.name, rect.x + 16.0, rect.y + 2.0, TEXT);
        ink.targets
            .push(Target::rect(GrabKind::Row, channel.row, rect));
    }
}

fn draw_plot<F>(ink: &mut Ink, curve: &Curve, plot: Rect, show_tangents: &F)
where
    F: Fn(u32) -> bool,
{
    if plot.w <= 1.0 || plot.h <= RULER {
        return;
    }
    let ruler = Rect {
        x: plot.x,
        y: plot.y,
        w: plot.w,
        h: RULER,
    };
    let graph = Rect {
        x: plot.x,
        y: plot.y + RULER,
        w: plot.w,
        h: plot.h - RULER,
    };
    ink.rect(graph, [0.11, 0.11, 0.12]);
    ink.rect(ruler, RULER_BG);
    ink.targets.push(Target::rect(GrabKind::Plot, 0, graph));
    draw_loop(ink, curve, graph);
    draw_grid(ink, curve, graph, ruler);
    for channel in &curve.channels {
        draw_channel(ink, curve, channel, graph, show_tangents);
    }
    draw_playhead(ink, curve, graph, ruler);
}

fn draw_loop(ink: &mut Ink, curve: &Curve, graph: Rect) {
    if !curve.view.loop_on {
        return;
    }
    let [x0, _] = curve.to_screen(graph, curve.view.loop_start, 0.0);
    let [x1, _] = curve.to_screen(graph, curve.view.loop_end, 0.0);
    let left = x0.clamp(graph.x, graph.x + graph.w);
    let right = x1.clamp(graph.x, graph.x + graph.w);
    ink.rect(
        Rect {
            x: left,
            y: graph.y,
            w: (right - left).max(0.0),
            h: graph.h,
        },
        LOOP_TINT,
    );
}

fn draw_grid(ink: &mut Ink, curve: &Curve, graph: Rect, ruler: Rect) {
    let time_step = nice_step(curve.view.seconds_per_pixel, 48.0);
    let value_step = nice_step(curve.view.values_per_pixel, 28.0);
    let t0 = curve.view.origin_time;
    let t1 = curve.view.origin_time + graph.w * curve.view.seconds_per_pixel;
    let mut time = (t0 / time_step).floor() * time_step;
    let mut guard = 0;
    while time < t1 && guard < 64 {
        let [x, _] = curve.to_screen(graph, time, 0.0);
        if x >= graph.x && x <= graph.x + graph.w {
            ink.segments.push(Segment {
                a: [x, graph.y],
                b: [x, graph.y + graph.h],
                width: 1.0,
                color: GRID,
            });
            ink.segments.push(Segment {
                a: [x, ruler.y + ruler.h - 5.0],
                b: [x, ruler.y + ruler.h],
                width: 1.0,
                color: TEXT,
            });
        }
        time += time_step;
        guard += 1;
    }
    let v0 = curve.view.origin_value;
    let v1 = curve.view.origin_value + graph.h * curve.view.values_per_pixel;
    let mut value = (v0 / value_step).floor() * value_step;
    guard = 0;
    while value < v1 && guard < 64 {
        let [_, y] = curve.to_screen(graph, 0.0, value);
        if y >= graph.y && y <= graph.y + graph.h {
            ink.segments.push(Segment {
                a: [graph.x, y],
                b: [graph.x + graph.w, y],
                width: 1.0,
                color: GRID,
            });
        }
        value += value_step;
        guard += 1;
    }
}

fn nice_step(per_pixel: f32, min_px: f32) -> f32 {
    let raw = (per_pixel * min_px).max(1.0e-4);
    let mut magnitude = 0.001;
    while magnitude * 10.0 <= raw && magnitude < 1.0e5 {
        magnitude *= 10.0;
    }
    for factor in [1.0, 2.0, 5.0, 10.0] {
        let step = magnitude * factor;
        if step >= raw {
            return step;
        }
    }
    magnitude
}

fn draw_channel<F>(ink: &mut Ink, curve: &Curve, channel: &Channel, graph: Rect, show_tangents: &F)
where
    F: Fn(u32) -> bool,
{
    for pair in channel.keys.windows(2) {
        let mut u = 0.0;
        let mut previous = point_at(&pair[0].state, &pair[1].state, channel.interpolation, 0.0);
        while u < 1.0 {
            u = (u + STEP).min(1.0);
            let point = point_at(&pair[0].state, &pair[1].state, channel.interpolation, u);
            push_clipped(
                ink,
                graph,
                curve.to_screen(graph, previous[0], previous[1]),
                curve.to_screen(graph, point[0], point[1]),
                channel.color,
            );
            previous = point;
        }
    }
    for key in &channel.keys {
        let [x, y] = curve.to_screen(graph, key.state.time, key.state.value);
        if show_tangents(key.id) {
            draw_tangent(ink, curve, graph, key, channel.color, true);
            draw_tangent(ink, curve, graph, key, channel.color, false);
        }
        if graph.contains(x, y) {
            ink.rect(
                Rect {
                    x: x - 4.0,
                    y: y - 4.0,
                    w: 8.0,
                    h: 8.0,
                },
                channel.color,
            );
            ink.targets
                .push(Target::point(GrabKind::Key, key.id, x, y, KEY_RADIUS));
        }
    }
}

fn draw_tangent(
    ink: &mut Ink,
    curve: &Curve,
    graph: Rect,
    key: &Key,
    color: [f32; 3],
    outgoing: bool,
) {
    let offset = if outgoing {
        key.state.tan_out
    } else {
        key.state.tan_in
    };
    let [x0, y0] = curve.to_screen(graph, key.state.time, key.state.value);
    let [x1, y1] = curve.to_screen(
        graph,
        key.state.time + offset[0],
        key.state.value + offset[1],
    );
    push_clipped(ink, graph, [x0, y0], [x1, y1], color);
    if !graph.contains(x1, y1) {
        return;
    }
    ink.rect(
        Rect {
            x: x1 - 3.0,
            y: y1 - 3.0,
            w: 6.0,
            h: 6.0,
        },
        color,
    );
    let kind = if outgoing {
        GrabKind::TangentOut
    } else {
        GrabKind::TangentIn
    };
    ink.targets
        .push(Target::point(kind, key.id, x1, y1, TAN_RADIUS));
}

fn draw_playhead(ink: &mut Ink, curve: &Curve, graph: Rect, ruler: Rect) {
    let [x, _] = curve.to_screen(graph, curve.view.playhead, 0.0);
    if x < graph.x || x > graph.x + graph.w {
        return;
    }
    ink.segments.push(Segment {
        a: [x, graph.y],
        b: [x, graph.y + graph.h],
        width: 1.5,
        color: PLAYHEAD,
    });
    ink.rect(
        Rect {
            x: x - 4.0,
            y: ruler.y + 2.0,
            w: 8.0,
            h: ruler.h - 2.0,
        },
        PLAYHEAD,
    );
    ink.targets.push(Target::rect(
        GrabKind::Playhead,
        0,
        Rect {
            x: x - 5.0,
            y: graph.y,
            w: 10.0,
            h: graph.h,
        },
    ));
}

fn push_clipped(ink: &mut Ink, rect: Rect, a: [f32; 2], b: [f32; 2], color: [f32; 3]) {
    let Some((a, b)) = clip_segment(rect, a, b) else {
        return;
    };
    ink.segments.push(Segment {
        a,
        b,
        width: 2.0,
        color,
    });
}

fn clip_segment(rect: Rect, mut a: [f32; 2], mut b: [f32; 2]) -> Option<([f32; 2], [f32; 2])> {
    let mut guard = 0;
    loop {
        let code_a = out_code(rect, a);
        let code_b = out_code(rect, b);
        if code_a == 0 && code_b == 0 {
            return Some((a, b));
        }
        if code_a & code_b != 0 || guard > 8 {
            return None;
        }
        let code = if code_a != 0 { code_a } else { code_b };
        let point = clip_edge(rect, a, b, code)?;
        if code == code_a {
            a = point;
        } else {
            b = point;
        }
        guard += 1;
    }
}

fn out_code(rect: Rect, point: [f32; 2]) -> u8 {
    let mut code = 0;
    if point[0] < rect.x {
        code |= 1;
    }
    if point[0] > rect.x + rect.w {
        code |= 2;
    }
    if point[1] < rect.y {
        code |= 4;
    }
    if point[1] > rect.y + rect.h {
        code |= 8;
    }
    code
}

fn clip_edge(rect: Rect, a: [f32; 2], b: [f32; 2], code: u8) -> Option<[f32; 2]> {
    let dx = b[0] - a[0];
    let dy = b[1] - a[1];
    if code & 1 != 0 {
        if dx.abs() <= f32::EPSILON {
            return None;
        }
        let t = (rect.x - a[0]) / dx;
        return Some([rect.x, a[1] + t * dy]);
    }
    if code & 2 != 0 {
        if dx.abs() <= f32::EPSILON {
            return None;
        }
        let edge = rect.x + rect.w;
        let t = (edge - a[0]) / dx;
        return Some([edge, a[1] + t * dy]);
    }
    if code & 4 != 0 {
        if dy.abs() <= f32::EPSILON {
            return None;
        }
        let t = (rect.y - a[1]) / dy;
        return Some([a[0] + t * dx, rect.y]);
    }
    if code & 8 != 0 {
        if dy.abs() <= f32::EPSILON {
            return None;
        }
        let edge = rect.y + rect.h;
        let t = (edge - a[1]) / dy;
        return Some([a[0] + t * dx, edge]);
    }
    None
}

/// The plot rectangle `draw` uses, so a drag can map pixels back to curve units.
#[must_use]
pub fn plot_rect(content: Rect) -> Rect {
    let column_w = COLUMN.min(content.w);
    Rect {
        x: content.x + column_w,
        y: content.y + RULER,
        w: (content.w - column_w).max(0.0),
        h: (content.h - RULER).max(0.0),
    }
}
