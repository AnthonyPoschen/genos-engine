use super::{vehicle::Preview, Rig};
use genos_audio::{
    environment::{Canopy, Environment, LiveAudio, Shore},
    Listener, SpatialFrame, Surface,
};
use genos_foliage::tree::Tree;
use genos_physics::water::Water;
use genos_scene::{listener_state, Camera, Vec3};
use genos_scene_program::LiveScene;
use std::sync::Arc;

pub(super) struct Sound {
    pub(super) output: LiveAudio,
    water: Arc<Water>,
    surfaces: Arc<[Surface]>,
}

impl Sound {
    pub(super) fn for_session(opts: &super::Options) -> Option<Self> {
        if cfg!(test) || opts.headless || opts.frames.is_some() {
            return None;
        }
        Self::project(opts.audio_bank.as_deref())
    }

    pub(super) fn project(bank: Option<&std::path::Path>) -> Option<Self> {
        Some(Self {
            output: LiveAudio::project(bank)?,
            water: Arc::default(),
            surfaces: Arc::default(),
        })
    }

    pub(super) fn update(&mut self, rig: &Rig, dt: f32) {
        let visible = !rig.live.loading() && rig.editor.viewer_document().is_none();
        if let Some(project) = rig.preview.as_deref().filter(|_| visible) {
            self.update_project(&rig.camera, &rig.live, project, dt);
            return;
        }
        let (frame, environment) = self.sample(
            &rig.camera,
            visible.then_some(&rig.live),
            rig.vehicle.as_ref(),
        );
        self.output.set_muffle(0.0);
        self.output.update(rig.live.epoch(), dt, frame, environment);
    }

    pub(super) fn update_project(
        &mut self,
        camera: &Camera,
        live: &LiveScene,
        project: &dyn super::preview::Preview,
        dt: f32,
    ) {
        let (frame, mut environment) = self.sample(camera, Some(live), None);
        self.output.set_muffle(project.muffle());
        environment.boat = project.motorboat();
        environment.drive = project.drive_sound(live);
        self.output.update_with_gain(live.epoch(), dt, frame, environment, project.environment_gain());
    }

    fn sample(
        &mut self,
        camera: &Camera,
        scene: Option<&LiveScene>,
        vehicle: Option<&Preview>,
    ) -> (SpatialFrame, Environment) {
        let (position, facing, velocity) = listener_state(camera);
        let listener = Listener {
            position,
            facing,
            velocity,
        };
        let mut frame = SpatialFrame::new(listener, Arc::clone(&self.surfaces), Vec::new());
        let mut environment = Environment::default();
        if let Some(live) = scene {
            environment.drive = vehicle.and_then(|car| car.drive_sound(live));
            environment.tree = canopy(live.terrain_trees(), position, |p| live.terrain_wind_at(p));
            let scene = live.scene();
            if !self.water.same_columns(&scene.water)
                || self.water.wake_count() != 0
                || scene.water.wake_count() != 0
            {
                self.water = Arc::new(scene.water.clone());
            }
            if !self.water.is_empty() {
                let origin = camera.physics.origin;
                let seconds = scene.water_seconds;
                environment.shore = Shore::near(&self.water, origin, seconds, position);
                frame = frame.with_water(Arc::clone(&self.water), origin, seconds);
            }
        }
        (frame, environment)
    }
}

fn canopy<'a>(
    trees: impl Iterator<Item = &'a Tree>,
    listener: Vec3,
    wind: impl FnOnce(Vec3) -> Vec3,
) -> Option<Canopy> {
    let mut nearest = None;
    let mut range_sq = 30. * 30.;
    for tree in trees {
        let [root, _, crown, tip, ..] = tree.segments() else {
            continue;
        };
        if tip.detached {
            continue;
        }
        let position = crown.start.lerp(crown.end, 0.5);
        let distance_sq = (position - listener).length_squared();
        if distance_sq <= range_sq {
            range_sq = distance_sq;
            nearest = Some((position, tip.end - root.start));
        }
    }
    let (position, trunk) = nearest?;
    Some(Canopy {
        position,
        wind_mps: wind(position).length(),
        bend: trunk.normalize().cross(Vec3::Y).length().min(1.),
    })
}

#[cfg(test)]
mod tests {
    use super::{canopy, Camera, LiveScene, Sound, Tree, Vec3};
    use genos_foliage::Wind;

    #[test]
    fn camera_and_shore_use_the_same_live_wave() -> Result<(), Box<dyn std::error::Error>> {
        let dir = std::env::temp_dir().join(format!("editor-sound-{}", std::process::id()));
        let mut live = LiveScene::open(&dir, "water-ocean")?;
        let mut camera = Camera::new(1., 2., std::f32::consts::FRAC_PI_2);
        camera.physics.origin = genos_physics::WidePos::new(7., 1., -2.);
        let mut sound = Sound::project(Some(&dir)).ok_or("missing output")?;
        let (_, start) = sound.sample(&camera, Some(&live), None);
        let first = start.shore.ok_or("missing sea")?;
        live.advance(0.7);
        let (frame, now) = sound.sample(&camera, Some(&live), None);
        assert_eq!(frame.listener.position, camera.position);
        assert!((frame.listener.facing - Vec3::X).length() < 1e-5);
        let shore = now.shore.ok_or("lost sea")?;
        assert!((shore.position.y - first.position.y).abs() > 0.001);
        let point = genos_physics::WidePos::new(8., 2.7, 0.);
        let wave = live
            .scene()
            .water
            .sample(point, 0.7)
            .ok_or("missing wave")?;
        assert!((shore.rise_mps - wave.velocity.y).abs() < 1e-5);
        let mut dry = live.scene().clone();
        dry.water = genos_physics::water::Water::new();
        live.replace_scene(dry);
        assert!(sound.sample(&camera, Some(&live), None).1.shore.is_none());
        std::fs::remove_dir_all(dir)?;
        Ok(())
    }

    #[test]
    fn only_nearby_standing_crowns_follow_the_wind() -> Result<(), &'static str> {
        let listener = Vec3::Y * 1.7;
        let wind = Wind::new(Vec3::X * 8., 0., 4);
        let sample = |p| wind.sample(p, 0.25);
        let mut close = Tree::new(Vec3::ZERO, 5., 7);
        let far = Tree::new(Vec3::X * 25., 5., 8);
        let rest = canopy([&close, &far].into_iter(), listener, sample).ok_or("missing crown")?;
        assert!((3.0..4.0).contains(&rest.position.y) && rest.position.x.abs() < 1e-5);
        assert!(rest.bend.abs() < 1e-5);
        close.step(0.25, 0., &wind, &[]);
        let bent = canopy([&far, &close].into_iter(), listener, sample).ok_or("missing crown")?;
        assert!(bent.position.x > 0. && (bent.wind_mps - 8.).abs() < 1e-5);
        assert!(bent.bend > 0. && bent.bend <= 1.);
        close.hit(Vec3::Y, Vec3::X * 500.).ok_or("missed trunk")?;
        let next =
            canopy([&close, &far].into_iter(), listener, sample).ok_or("lost second tree")?;
        assert!((next.position.x - 25.).abs() < 1e-5);
        let away = listener - Vec3::X * 6.;
        assert!(canopy([&close, &far].into_iter(), away, sample).is_none());
        Ok(())
    }
}
