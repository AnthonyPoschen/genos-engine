//! Lamp and sun indicators in the viewport.
//!
//! A lamp has no surface to click, so each point lamp is drawn as a bulb icon
//! of fixed pixel size at its position. A sun has no position, so its icon
//! stands on the line toward the sun from the orbit target, with a line back
//! to the target showing the way its rays travel. Both pick by screen
//! distance, and a selected one is drawn larger and in the selection colour.
//! The Sun button on the viewport title bar selects the sun with no click in
//! the picture.

use genos_gizmo::Stroke;
use genos_json::Value;
use genos_scene::{is_sun, sun_angles, SceneHandle, Vec3};

use super::{inside, Editor, Rect};

/// A click this close to an icon's centre, in pixels, picks it.
pub(crate) const PICK_RADIUS: f32 = 16.0;
/// Radius of a lamp icon's bulb, in pixels.
const BULB: f32 = 8.0;
/// Radius of a sun icon's disc, in pixels.
const DISC: f32 = 11.0;
const SELECTED: [f32; 3] = [0.35, 0.75, 1.0];
const SUN: [f32; 3] = [1.0, 0.78, 0.25];

/// One icon in the viewport.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Indicator {
    pub handle: SceneHandle,
    index: usize,
    pub at: [f32; 2],
    pub sun: bool,
    /// A sun that is out of the picture stands in the corner instead.
    pub pinned: bool,
}

/// The sun's tuned fields. `follow_clock` comes last so a discard, which writes
/// the originals in this order, ends with the clock as it was.
const SUN_FIELDS: [&str; 9] = ["azimuth", "elevation", "time_of_day", "latitude", "day_of_year", "follow_clock", "atmosphere_per_km", "cloud_base_m", "cloud_cover"];

/// How far a pinned sun icon stands from the viewport's corner, in pixels.
const CORNER: f32 = 40.0;

fn ring(out: &mut Vec<Stroke>, center: [f32; 2], radius: f32, width: f32, color: [f32; 3]) {
    const SIDES: u8 = 16;
    let point = |step: u8| {
        let angle = f32::from(step) / f32::from(SIDES) * std::f32::consts::TAU;
        [center[0] + radius * angle.cos(), center[1] + radius * angle.sin()]
    };
    for step in 0..SIDES {
        out.push(Stroke { a: point(step), b: point(step + 1), width, color });
    }
}

fn rays(out: &mut Vec<Stroke>, center: [f32; 2], from: f32, to: f32, count: u8, width: f32, color: [f32; 3]) {
    for step in 0..count {
        let angle = f32::from(step) / f32::from(count) * std::f32::consts::TAU;
        let (sin, cos) = angle.sin_cos();
        out.push(Stroke {
            a: [center[0] + from * cos, center[1] + from * sin],
            b: [center[0] + to * cos, center[1] + to * sin],
            width,
            color,
        });
    }
}

/// A lamp's own colour, lifted so a dark lamp still shows.
fn lamp_tint(color: [f32; 3]) -> [f32; 3] {
    let peak = color.iter().copied().fold(0.0_f32, f32::max).max(1.0e-3);
    color.map(|channel| (0.45 + 0.55 * channel / peak).clamp(0.0, 1.0))
}

impl Editor {
    /// Whether the viewport shows and picks lamp and sun handles.
    #[must_use]
    pub fn light_gizmos(&self) -> bool {
        self.light_gizmos
    }

    /// Change the viewport overlay without modifying scene lighting.
    pub fn set_light_gizmos(&mut self, enabled: bool) {
        self.light_gizmos = enabled;
    }

    /// Where a sun stands in the picture: on the line from the orbit target
    /// toward the sun, a fixed share of the camera distance away.
    pub(super) fn sun_world(&self, handle: SceneHandle) -> Option<Vec3> {
        let index = (0..self.scene.light_len()).find(|index| self.scene.light_handle(*index) == Some(handle))?;
        let light = self.scene.light_at(index)?;
        if !is_sun(light) {
            return None;
        }
        let camera = self.live.camera;
        Some(camera.target - light.direction.normalize() * (camera.distance * 0.75))
    }

    /// Every lamp and sun icon. A lamp out of the picture has none. A sun
    /// whose place is out of the picture stands in the viewport's top right
    /// corner, so it can always be seen and picked.
    pub(crate) fn indicators(&self, viewport: Rect) -> Vec<Indicator> {
        if !self.light_gizmos {
            return Vec::new();
        }
        let mut out = Vec::new();
        let mut pinned = 0_u8;
        for index in 0..self.scene.light_len() {
            let (Some(handle), Some(light)) = (self.scene.light_handle(index), self.scene.light_at(index)) else {
                continue;
            };
            let sun = is_sun(light);
            let world = if sun {
                self.sun_world(handle)
            } else {
                Some(self.scene.light_translation(index))
            };
            let at = world.and_then(|point| self.project(point)).filter(|at| inside(viewport, at[0], at[1]));
            match at {
                Some(at) => out.push(Indicator { handle, index, at, sun, pinned: false }),
                None if sun => {
                    let at = [viewport.x + viewport.w - CORNER, viewport.y + CORNER + f32::from(pinned) * CORNER * 1.4];
                    pinned = pinned.saturating_add(1);
                    out.push(Indicator { handle, index, at, sun, pinned: true });
                }
                None => {}
            }
        }
        out
    }

    /// The icon under a pixel, nearest first.
    pub(super) fn indicator_at(&self, viewport: Rect, x: f32, y: f32) -> Option<SceneHandle> {
        self.indicators(viewport)
            .into_iter()
            .map(|icon| ((icon.at[0] - x).hypot(icon.at[1] - y) - if icon.sun { 4.0 } else { 0.0 }, icon.handle))
            .filter(|(distance, _)| *distance <= PICK_RADIUS)
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, handle)| handle)
    }

    /// The first sun in the scene.
    pub(super) fn first_sun(&self) -> Option<SceneHandle> {
        (0..self.scene.light_len()).find_map(|index| {
            let light = self.scene.light_at(index)?;
            is_sun(light).then(|| self.scene.light_handle(index)).flatten()
        })
    }

    /// Select the sun, with no click in the picture.
    ///
    /// # Errors
    ///
    /// The scene has no sun.
    pub fn select_sun(&mut self) -> Result<(), String> {
        let handle = self.first_sun().ok_or("the scene has no sun")?;
        self.select(handle)
    }

    /// The lamp and sun icons as strokes. A selected one is larger, in the
    /// selection colour, with a ring round it.
    pub(super) fn indicator_strokes(&self, viewport: Rect, covers: &[Rect]) -> Vec<Stroke> {
        let selected = self.selected();
        let mut out = Vec::new();
        for icon in self.indicators(viewport) {
            if covers.iter().any(|r| r.contains(icon.at[0], icon.at[1])) {
                continue;
            }
            let chosen = selected.contains(&icon.handle);
            let color = self.scene.light_at(icon.index).map_or([1.0; 3], |light| light.color);
            if icon.sun {
                let tone = if chosen { SELECTED } else { SUN };
                ring(&mut out, icon.at, DISC, if chosen { 3.0 } else { 2.0 }, tone);
                rays(&mut out, icon.at, DISC + 3.0, DISC + 9.0, 12, 2.0, tone);
                if let Some((unit, length)) = self.sun_arrow(&icon) {
                    // The way the rays travel, on the screen.
                    let tip = [icon.at[0] + unit[0] * length, icon.at[1] + unit[1] * length];
                    out.push(Stroke { a: icon.at, b: tip, width: 1.5, color: tone });
                    for side in [-1.0_f32, 1.0] {
                        let wing = [tip[0] - unit[0] * 8.0 - unit[1] * 5.0 * side, tip[1] - unit[1] * 8.0 + unit[0] * 5.0 * side];
                        out.push(Stroke { a: tip, b: wing, width: 2.0, color: tone });
                    }
                }
            } else {
                let tone = if chosen { SELECTED } else { lamp_tint(color) };
                ring(&mut out, icon.at, BULB, if chosen { 3.0 } else { 2.0 }, tone);
                rays(&mut out, icon.at, BULB + 3.0, BULB + 7.0, 8, 2.0, tone);
                // The base of the bulb.
                for drop in [BULB + 2.0, BULB + 4.0] {
                    out.push(Stroke {
                        a: [icon.at[0] - 3.0, icon.at[1] + drop],
                        b: [icon.at[0] + 3.0, icon.at[1] + drop],
                        width: 2.0,
                        color: tone,
                    });
                }
            }
            if chosen {
                ring(&mut out, icon.at, if icon.sun { DISC + 14.0 } else { BULB + 12.0 }, 2.0, SELECTED);
            }
        }
        out.retain(|s| inside(viewport, s.a[0], s.a[1]) && inside(viewport, s.b[0], s.b[1]));
        out
    }
}

impl Editor {
    /// A selected sun opens a tuning session on its azimuth, elevation, and
    /// the scene's time of day, so a person drags the values and an agent
    /// sets them, both through the live tuning and lock-in path.
    pub(super) fn open_sun_tuning(&mut self, handle: SceneHandle) {
        if self.sun_world(handle).is_none() {
            return;
        }
        let Some(name) = self.rows.iter().find(|row| row.handle == handle).map(|row| row.name.clone()) else {
            return;
        };
        let session = format!("sun {name}");
        if self.tuning.iter().any(|open| open.name() == session) {
            return;
        }
        let pairs: Vec<(String, String)> = SUN_FIELDS
            .into_iter()
            .map(|field| (name.clone(), field.to_string()))
            .collect();
        let _ = self.tune_open(&session, &pairs);
    }
}

impl Editor {
    /// The first sun for `inspect`: its name, angles, the scene's time of day,
    /// and whether it is selected. Null when the scene has none.
    pub(super) fn sun_json(&self) -> Value {
        let Some(handle) = self.first_sun() else {
            return Value::Null;
        };
        let Some(light) = (0..self.scene.light_len())
            .find(|n| self.scene.light_handle(*n) == Some(handle))
            .and_then(|n| self.scene.light_at(n))
        else {
            return Value::Null;
        };
        let (azimuth, elevation) = sun_angles(light.direction);
        let name = self.rows.iter().find(|row| row.handle == handle).map_or("", |row| row.name.as_str());
        genos_json::object([
            ("name", genos_json::string(name.to_string())),
            ("azimuth", genos_json::float(f64::from(azimuth))),
            ("elevation", genos_json::float(f64::from(elevation))),
            ("atmosphere_per_km", genos_json::float(f64::from(self.scene.lighting.atmosphere_per_km))),
            ("cloud_base_m", genos_json::float(f64::from(self.scene.lighting.clouds[2]))),
            ("cloud_cover", genos_json::float(f64::from(self.scene.lighting.clouds[3]))),
            ("time_of_day", genos_json::float(f64::from(self.scene.lighting.time_of_day))),
            ("selected", genos_json::bool(self.selected().contains(&handle))),
        ])
    }
}

impl Editor {
    /// The unit screen direction a sun's rays travel from its icon, and how
    /// long to draw the arrow. None when the rays point along the view.
    fn sun_arrow(&self, icon: &Indicator) -> Option<([f32; 2], f32)> {
        let rays = self.scene.light_at(icon.index)?.direction.normalize();
        let picture = self.picture();
        let flat = [rays.dot(picture.right), -rays.dot(picture.up)];
        let size = flat[0].hypot(flat[1]);
        if size < 0.05 {
            return None;
        }
        let unit = [flat[0] / size, flat[1] / size];
        // Toward the orbit target when the icon stands in the picture.
        if !icon.pinned {
            if let Some(to) = self.project(self.live.camera.target) {
                let along = [to[0] - icon.at[0], to[1] - icon.at[1]];
                let length = along[0].hypot(along[1]);
                if length > 24.0 {
                    return Some(([along[0] / length, along[1] / length], 40.0));
                }
            }
        }
        Some((unit, 36.0))
    }
}

impl Editor {
    /// The window pixel of the icon for `handle`: where a click picks it.
    #[must_use]
    pub fn icon_pixel(&self, handle: SceneHandle) -> Option<[f32; 2]> {
        let content = super::view_rect(self.viewport);
        self.indicators(content).into_iter().find(|icon| icon.handle == handle).map(|icon| icon.at)
    }
}

impl Editor {
    /// The sun follows its clock. A write that sets the time of day, or the
    /// latitude or the day while the sun follows, also writes the sun's angles
    /// from the model and sets `follow_clock`, in the same recorded change, so
    /// undo and discard put everything back. A write of an angle detaches the
    /// sun. Every write comes through here, so an agent's `set_field` and a
    /// person's drag act the same way.
    pub(super) fn expand_sun_clock(&self, list: Vec<(SceneHandle, String, String)>) -> Vec<(SceneHandle, String, String)> {
        let mut extra = Vec::new();
        let mut done: Vec<SceneHandle> = Vec::new();
        for (handle, ..) in &list {
            if done.contains(handle) || self.sun_world(*handle).is_none() {
                continue;
            }
            done.push(*handle);
            let batch: Vec<(&str, &str)> = list
                .iter()
                .filter(|item| item.0 == *handle)
                .map(|item| (item.1.as_str(), item.2.as_str()))
                .collect();
            let has = |field: &str| batch.iter().any(|(name, _)| *name == field);
            let number = |field: &str, now: f32| {
                batch
                    .iter()
                    .rev()
                    .find(|(name, _)| *name == field)
                    .and_then(|(_, text)| text.parse::<f32>().ok())
                    .unwrap_or(now)
            };
            let clock = self.scene.sun_clock;
            let direct = has("azimuth") || has("elevation");
            let follow = if has("follow_clock") {
                number("follow_clock", 0.0) >= 0.5
            } else if has("time_of_day") {
                true
            } else if direct {
                false
            } else {
                clock.follow
            };
            let moved = has("time_of_day") || has("latitude") || has("day_of_year") || has("follow_clock");
            if follow && moved && !direct {
                let (azimuth, elevation) = genos_scene::solar_angles(
                    number("latitude", clock.latitude),
                    number("day_of_year", clock.day_of_year),
                    number("time_of_day", self.scene.lighting.time_of_day),
                );
                extra.push((*handle, "azimuth".into(), format!("{azimuth}")));
                extra.push((*handle, "elevation".into(), format!("{elevation}")));
            }
            if !has("follow_clock") && follow != clock.follow {
                extra.push((*handle, "follow_clock".into(), if follow { "1" } else { "0" }.into()));
            }
        }
        let mut out = list;
        out.extend(extra);
        out
    }
}
