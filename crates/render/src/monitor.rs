//! A remote perspective camera projected onto one or two unobstructed displays.
//! Like a native optic these are portals, so the caller hides covered displays.
//! Both panels share the same camera, visibility list and lighting pass.

use genos_scene::{view_proj_with_near, Camera, Vec3};

/// World-space panel. The axes point from its centre to the respective edges.
#[derive(Clone, Copy, Debug)]
pub struct Screen {
    pub center: Vec3,
    pub right: Vec3,
    pub up: Vec3,
}

/// An active feed. Both screens should have the same aspect ratio.
#[derive(Clone, Debug)]
pub struct MonitorView {
    pub camera: Camera,
    pub screens: [Option<Screen>; 2],
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Panel {
    pub projection: [f32; 16],
    pub scissor: [f32; 4],
    inverse: [Vec3; 3],
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Frame {
    pub zoom: [f32; 16],
    pub panels: [Option<Panel>; 2],
    pub power: f32,
    pub words: [[f32; 4]; 10],
}

const NEAR: f32 = 0.18;

impl MonitorView {
    pub(crate) fn frame(&self, eye: &Camera, aspect: f32, size: [u32; 2]) -> Option<Frame> {
        let sensor = &self.camera;
        if eye.parallel_half > 0.
            || sensor.parallel_half > 0.
            || sensor.far <= NEAR
            || sensor.view_tan < 1e-4
        {
            return None;
        }
        let first = self.screens.iter().flatten().next()?;
        let ratio = first.right.length() / first.up.length();
        if !(0.01..100.).contains(&ratio) {
            return None;
        }
        let zoom = view_proj_with_near(sensor, ratio, NEAR);
        let panels = self
            .screens
            .map(|slot| slot?.project(eye, aspect, size, &zoom, sensor.far));
        if panels.iter().all(Option::is_none) {
            return None;
        }
        let (right, up, forward) = sensor.basis();
        let mut words = [[0.; 4]; 10];
        let word = |v: Vec3| [v.x, v.y, v.z, 0.];
        words[0] = word(sensor.position);
        words[0][3] = 1.;
        words[1] = word(forward);
        words[2] = word(right * (sensor.view_tan * ratio));
        words[3] = word(up * -sensor.view_tan);
        for (panel, dest) in panels
            .iter()
            .zip(words[4..].as_chunks_mut::<3>().0.iter_mut())
        {
            if let Some(panel) = panel {
                dest.copy_from_slice(&panel.inverse.map(word));
            }
        }
        Some(Frame {
            zoom,
            panels,
            words,
            power: eye.view_tan / sensor.view_tan,
        })
    }
}

impl Screen {
    fn project(
        self,
        eye: &Camera,
        aspect: f32,
        size: [u32; 2],
        zoom: &[f32; 16],
        far: f32,
    ) -> Option<Panel> {
        let (right, up, forward) = eye.basis();
        let clip = |v: Vec3| {
            Vec3::new(
                v.dot(right) / (eye.view_tan * aspect),
                -v.dot(up) / eye.view_tan,
                v.dot(forward),
            )
        };
        // Columns of the homography from sensor clip (x,y,w) to viewer clip.
        let horizontal = clip(self.right);
        let vertical = clip(self.up * -1.);
        let center = clip(self.center - eye.position);
        let det = horizontal.dot(vertical.cross(center));
        let min_w = center.z - horizontal.z.abs() - vertical.z.abs();
        if det <= 1e-8 || min_w <= 0.01 {
            return None;
        }
        let inverse = [
            vertical.cross(center),
            center.cross(horizontal),
            horizontal.cross(vertical),
        ]
        .map(|row| row / det);
        let [w, h] = size.map(|v| genos_math::f32_from_f64(f64::from(v)));
        let (mut left, mut top, mut right, mut bottom) = (w, h, 0_f32, 0_f32);
        for corner in [
            center + horizontal + vertical,
            center + horizontal - vertical,
            center - horizontal + vertical,
            center - horizontal - vertical,
        ] {
            let x = (1. + corner.x / corner.z) * w * 0.5;
            let y = (1. + corner.y / corner.z) * h * 0.5;
            left = left.min(x.floor().max(0.));
            top = top.min(y.floor().max(0.));
            right = right.max(x.ceil().min(w));
            bottom = bottom.max(y.ceil().min(h));
        }
        if right - left < 2. || bottom - top < 2. {
            return None;
        }
        let scissor = [left, top, right - left, bottom - top];
        // Scale depth by the closest corner's w so even oblique panels keep
        // z <= w. The last column signals sensor-relative scene_project.
        let mut projection = *zoom;
        for col in projection[..12].as_chunks_mut::<4>().0 {
            let projected = horizontal * col[0] + vertical * col[1] + center * col[3];
            *col = [projected.x, projected.y, min_w * col[2], projected.z];
        }
        projection[12..].copy_from_slice(&[
            0.,
            0.,
            min_w * far * NEAR / (NEAR - far),
            f32::NEG_INFINITY,
        ]);
        Some(Panel {
            projection,
            scissor,
            inverse,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn back_facing_and_offscreen_displays_skip_raster_work() {
        let eye = Camera::opening();
        let (right, up, forward) = eye.basis();
        let screen = Screen {
            center: eye.position + forward,
            right: right * 0.15,
            up: up * 0.1,
        };
        let mut view = MonitorView {
            camera: eye.clone(),
            screens: [Some(screen), None],
        };
        assert!(view.frame(&eye, 1.5, [960, 640]).is_some());
        view.screens = [
            Some(Screen {
                right: screen.right * -1.,
                ..screen
            }),
            Some(Screen {
                center: screen.center + right * 3.,
                ..screen
            }),
        ];
        assert!(view.frame(&eye, 1.5, [960, 640]).is_none());
    }
}
