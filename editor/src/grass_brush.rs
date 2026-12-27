mod panel;
// Paint the triangles under the editor cursor. A drag is one undo step.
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
    panel: panel::Panel,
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
    pub fn new(active: bool, out: &Path, live: &LiveScene) -> Result<Self, String> {
        Ok(Self {
            panel: panel::Panel::new(live)?,
            active,
            out: out.join("foliage"),
            length: 0.55,
            radius: 1.0,
            last: None,
            undo: None,
            ring: Vec::new(),
            note: String::new(),
            erase: false,
        })
    }

    pub fn close(&mut self) {
        self.active = false;
        self.last = None;
        self.undo = None;
        self.note.clear();
        self.ring.clear();
    }

    fn undo_last(&mut self, live: &mut LiveScene) {
        if let Some(history) = self.undo.take() {
            match live.restore_grass(&history) {
                Ok(()) => {
                    self.panel.selected = None;
                    self.export(live);
                }
                Err(err) => {
                    self.undo = Some(history);
                    self.note = err;
                }
            }
        }
    }
    pub fn update(
        &mut self,
        live: &mut LiveScene,
        pointer: &mut EditorInput,
        picture: Picture,
        enabled: bool,
    ) {
        self.ring.clear();
        let was_down = self.panel.pressed;
        if self.menu(live, pointer, enabled) {
            pointer.buttons[0] = false;
            pointer.wheel = 0.;
            if self.last.take().is_some() {
                self.export(live);
            }
            return;
        }
        let down = enabled && self.active && pointer.buttons[0];
        if !down && self.last.take().is_some() {
            self.export(live);
        }
        if !enabled || !self.active {
            return;
        }
        pointer.buttons[0] = false;
        self.erase = !self.panel.inspect && pointer.shift;
        if !self.panel.inspect {
            if pointer.ctrl {
                self.length = (self.length + pointer.wheel * 0.05).clamp(0.03, 5.);
            } else {
                self.radius = (self.radius + pointer.wheel * 0.1).clamp(0.1, 512.);
            }
            pointer.wheel = 0.;
        }
        if pointer.keys.contains(&EditorKey::Undo) {
            pointer.keys.retain(|key| *key != EditorKey::Undo);
            self.undo_last(live);
            return;
        }
        let ray = picture.ray(Pixel::new(pointer.x, pointer.y));
        let height = |p: Vec3| live.terrain_height(Vec3::new(p.x, ray.origin.y, p.z));
        let hit_point = hit(ray, height);
        if self.panel.inspect && down && !was_down {
            if let Some(p) = hit_point {
                self.select(live, p);
            }
        }
        let point = if self.panel.inspect {
            let Some(grass) = live.terrain_grass() else {
                return;
            };
            let Some(s) = self.panel.selected.and_then(|id| grass.strokes().get(id)) else {
                return;
            };
            Vec3::new(s.center[0], ray.origin.y, s.center[1])
        } else if let Some(p) = hit_point {
            p
        } else {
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
        if self.panel.inspect
            || !down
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
        let mut stroke = self.stroke([point.x, point.z]);
        let mix = if self.erase {
            stroke.density = 0;
            Vec::new()
        } else {
            match self.panel.mix() {
                Ok(m) => m,
                Err(e) => {
                    self.note = e;
                    return;
                }
            }
        };
        match live.paint_flora(stroke, mix, self.panel.litter) {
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
        _size: [f32; 2],
    ) {
        self.draw_menu(overlay);
        if self.active {
            lines.extend_from_slice(&self.ring);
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
