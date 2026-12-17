//! Paint the triangles under the editor cursor. A drag is one undo step.
use genos_editor_dock::{EditorInput, EditorKey};
use genos_foliage::grass::Stroke;
use genos_gizmo::{Picture, Pixel, Ray};
use genos_json::Value;
use genos_render::{ScreenLine, ScreenRect};
use genos_scene::Vec3;
use genos_scene_program::LiveScene;
use std::path::{Path, PathBuf};

pub(super) struct Brush {
    pub active: bool,
    out: PathBuf,
    length: f32,
    radius: f32,
    last: Option<Vec3>,
    undo: Option<Value>,
    ring: Vec<ScreenLine>,
    note: String,
    erase: bool,
}

impl Brush {
    pub fn new(active: bool, out: &Path) -> Self {
        Self {
            active,
            out: out.join("foliage"),
            length: 0.55,
            radius: 1.0,
            last: None,
            undo: None,
            ring: Vec::new(),
            note: String::new(),
            erase: false,
        }
    }

    pub fn close(&mut self) {
        self.active = false;
        self.last = None;
        self.undo = None;
        self.note.clear();
        self.ring.clear();
    }

    pub fn update(
        &mut self,
        live: &mut LiveScene,
        pointer: &mut EditorInput,
        picture: Picture,
        enabled: bool,
    ) {
        self.ring.clear();
        let down = enabled && self.active && pointer.buttons[0];
        if !down && self.last.take().is_some() {
            self.export(live);
        }
        if !enabled || !self.active {
            return;
        }
        pointer.buttons[0] = false;
        self.erase = pointer.shift;
        if pointer.ctrl {
            self.length = (self.length + pointer.wheel * 0.05).clamp(0.05, 2.0);
        } else {
            self.radius = (self.radius + pointer.wheel * 0.1).clamp(0.1, 8.0);
        }
        pointer.wheel = 0.;
        if pointer.keys.contains(&EditorKey::Undo) {
            pointer.keys.retain(|key| *key != EditorKey::Undo);
            if let Some(history) = self.undo.take() {
                match live.restore_grass(&history) {
                    Ok(()) => self.export(live),
                    Err(err) => self.note = err,
                }
            }
            return;
        }
        let ray = picture.ray(Pixel::new(pointer.x, pointer.y));
        let height = |p: Vec3| live.terrain_height(Vec3::new(p.x, ray.origin.y, p.z));
        let Some(point) = hit(ray, height) else {
            return;
        };
        let color = if self.erase {
            [1., 0.4, 0.2]
        } else {
            [0.36, 1., 0.8]
        };
        let edge = |i: u16| {
            let (s, c) = (f32::from(i) * std::f32::consts::TAU / 40.).sin_cos();
            let p = point + Vec3::new(s, 0., c) * self.radius;
            let pixel = picture.project(Vec3::new(p.x, height(p)?, p.z))?;
            Some([pixel.x, pixel.y])
        };
        for i in 0..40 {
            if let (Some(a), Some(b)) = (edge(i), edge(i + 1)) {
                self.ring.push(ScreenLine {
                    a,
                    b,
                    color,
                    width: 2.,
                });
            }
        }
        if !down
            || self
                .last
                .is_some_and(|p| (point - p).length() < self.radius * 0.32)
        {
            return;
        }
        let history = self
            .last
            .is_none()
            .then(|| {
                live.terrain_grass()
                    .map(genos_foliage::grass::Grass::to_json)
            })
            .flatten();
        let stroke = Stroke {
            center: [point.x, point.z],
            radius: self.radius,
            density: if self.erase { 0 } else { 225 },
            length: [self.length * 0.6, self.length],
            width: 0.025,
            seed: 13,
        };
        match live.paint_grass(stroke) {
            Ok(()) => {
                if self.last.is_none() {
                    self.undo = history;
                }
                self.last = Some(point);
                self.note.clear();
            }
            Err(err) => self.note = err,
        }
    }

    fn export(&mut self, live: &LiveScene) {
        let Some(grass) = live.terrain_grass() else {
            return;
        };
        let path = self.out.join("grass.json");
        let save = std::fs::create_dir_all(&self.out).and_then(|()| {
            let tmp = self.out.join("grass.json.tmp");
            std::fs::write(&tmp, genos_json::encode(&grass.to_json()))?;
            std::fs::rename(tmp, &path)
        });
        match save {
            Ok(()) => self.note = "Saved foliage/grass.json".into(),
            Err(e) => {
                eprintln!("genos-editor: {}: {e}", path.display());
                self.note = "Could not save grass.json".into();
            }
        }
    }

    pub fn overlay(
        &self,
        overlay: &mut Vec<ScreenRect>,
        lines: &mut Vec<ScreenLine>,
        size: [f32; 2],
    ) {
        if !self.active {
            return;
        }
        lines.extend_from_slice(&self.ring);
        let mode = if self.erase { "Erase" } else { "Grass" };
        let labels = [
            format!(
                "{mode}   Radius {:.1} m   Length {:.2} m   {}",
                self.radius, self.length, self.note
            ),
            "Wheel radius   Ctrl+wheel length   Shift erase   Ctrl+Z undo   B exit".into(),
        ];
        let scale = if size[0] >= 900. { 2. } else { 1. };
        let rows = labels
            .iter()
            .zip([[0.52, 1., 0.78], [0.92, 0.96, 1.]])
            .map(|(text, color)| genos_ui::small_text(text, 0., 0., color))
            .collect::<Vec<_>>();
        let width = rows.iter().map(|row| row.1).fold(0., f32::max) * scale;
        let x = ((size[0] - width) * 0.5).max(12.);
        let y = 76.;
        overlay.push(ScreenRect {
            x: x - 9.,
            y: y - 8.,
            w: width + 18.,
            h: 22. * scale + 14.,
            color: [0.055, 0.095, 0.12],
        });
        for ((paints, w), top) in rows.into_iter().zip([y, y + 12. * scale]) {
            let left = x + ((width - w * scale) * 0.5).round();
            overlay.extend(paints.into_iter().map(|p| ScreenRect {
                x: left + scale * p.x,
                y: top + scale * p.y,
                w: scale * p.w,
                h: scale * p.h,
                color: p.color,
            }));
        }
    }
}

fn hit(ray: Ray, height: impl Fn(Vec3) -> Option<f32>) -> Option<Vec3> {
    let direction = ray.direction.normalize();
    let mut previous = None;
    for i in 0..=1024_u16 {
        let mut p = ray.origin + direction * (f32::from(i) * 0.25);
        let Some(y) = height(p) else {
            previous = None;
            continue;
        };
        if p.y > y {
            previous = Some(p);
        } else if let Some(mut above) = previous {
            for _ in 0..10 {
                let mid = above.lerp(p, 0.5);
                if mid.y > height(mid)? {
                    above = mid;
                } else {
                    p = mid;
                }
            }
            return Some(p);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_ray_meets_a_slope_and_does_not_bridge_missing_ground() -> Result<(), &'static str> {
        let ray = Ray {
            origin: Vec3::Y * 3.,
            direction: Vec3::X - Vec3::Y,
        };
        let p = hit(ray, |p| Some(p.x * 0.5)).ok_or("missed slope")?;
        assert!((p - Vec3::new(2., 1., 0.)).length() < 0.001);
        assert!(hit(ray, |p| ((p.x - 2.).abs() > 0.3).then_some(p.x * 0.5)).is_none());
        Ok(())
    }
}
