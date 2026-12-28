//! The desktop user's last viewport in this checkout, separate from authored scenes.
use super::{Options, Rig};
use genos_editor_dock::OrbitCamera;
use genos_json as json;
use genos_scene::Vec3;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

#[derive(Debug, PartialEq)]
pub(super) struct View {
    pub scene: String,
    pub camera: OrbitCamera,
    pub fps: bool,
    pub antialias: String,
    pub lights: bool,
    pub wireframes: bool,
}

impl View {
    fn read(text: &str) -> Option<Self> {
        let data = json::parse(text).ok()?;
        let scene = data.get("scene")?.as_str()?.to_owned();
        let number = |key| {
            let n = genos_math::f32_from_f64(data.get(key)?.as_f64()?);
            n.is_finite().then_some(n)
        };
        let camera = OrbitCamera {
            target: Vec3::new(number("x")?, number("y")?, number("z")?),
            pitch: number("pitch")?,
            yaw: number("yaw")?,
            distance: number("distance")?,
        };
        if scene.is_empty() || !camera.eye().length().is_finite() || camera.distance <= 0. {
            return None;
        }
        Some(Self {
            scene,
            camera,
            fps: data.get("fps")?.as_bool()?,
            antialias: data
                .get("antialias")
                .and_then(json::Value::as_str)
                .unwrap_or("taa8x")
                .to_owned(),
            lights: data.get("light_gizmos")?.as_bool()?,
            wireframes: data.get("light_wireframes")?.as_bool()?,
        })
    }

    fn write(&self, path: &Path) -> std::io::Result<()> {
        let c = self.camera;
        let num = |n| json::float(f64::from(n));
        let data = json::object([
            ("scene", json::string(&self.scene)),
            ("x", num(c.target.x)),
            ("y", num(c.target.y)),
            ("z", num(c.target.z)),
            ("yaw", num(c.yaw)),
            ("pitch", num(c.pitch)),
            ("distance", num(c.distance)),
            ("fps", json::bool(self.fps)),
            ("antialias", json::string(&self.antialias)),
            ("light_gizmos", json::bool(self.lights)),
            ("light_wireframes", json::bool(self.wireframes)),
        ]);
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let temp = path.with_extension(format!("{}.tmp", std::process::id()));
        std::fs::write(&temp, json::encode(&data))?;
        std::fs::rename(temp, path)
    }
}

pub(super) struct History {
    path: PathBuf,
    pub last: Option<View>,
    checked: Instant,
    read_only: bool,
}

impl History {
    pub fn open(opts: &Options) -> Option<Self> {
        // An explicit starting view is a one-off, even if the user moves or
        // changes settings afterwards. A launcher fallback is not a request.
        if opts.explicit_scene
            || !opts.drive.is_empty()
            || opts.flora_studio.enabled
            || opts.viewer_gpu
            || opts.grass_brush
        {
            return None;
        }
        let automated = opts.headless || opts.frames.is_some() || !opts.presses.is_empty();
        if !opts.resume.unwrap_or(!automated) {
            return None;
        }
        let mut key = DefaultHasher::new();
        std::env::current_dir().ok()?.hash(&mut key);
        let path = genos_ui::user_config_dir()?
            .join("genos/editor-sessions")
            .join(format!("{:016x}.json", key.finish()));
        let last = std::fs::read_to_string(&path)
            .ok()
            .and_then(|text| View::read(&text));
        Some(Self {
            path,
            last,
            checked: Instant::now(),
            read_only: opts.aa.is_some()
                || opts.anisotropy.is_some()
                || !opts.scope.is_empty()
                || genos_scene::FpsCounterSettings::cli().is_ok_and(|cli| cli.enabled.is_some()),
        })
    }

    pub fn checkpoint(&mut self, rig: &Rig, closing: bool) {
        if self.read_only || (!closing && self.checked.elapsed() < Duration::from_secs(2)) {
            return;
        }
        self.checked = Instant::now();
        if rig.live.loading()
            || rig.editor.playing()
            || rig.preview.is_some()
            || rig
                .vehicle
                .as_ref()
                .is_some_and(super::vehicle::Preview::active)
            || rig.brush.in_studio()
        {
            return;
        }
        let view = View {
            scene: rig.live.scene_name().to_owned(),
            camera: rig.editor.camera(),
            fps: rig.live.scene().fps_counter.enabled,
            antialias: rig.editor.antialias().to_owned(),
            lights: rig.editor.light_gizmos(),
            wireframes: rig.live.scene().debug.light_gizmos,
        };
        if self.last.as_ref() != Some(&view) {
            match view.write(&self.path) {
                Ok(()) => self.last = Some(view),
                Err(err) => eprintln!("genos-editor: cannot remember viewport: {err}"),
            }
        }
    }
}
