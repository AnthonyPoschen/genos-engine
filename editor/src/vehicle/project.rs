use super::{Hull, Key, LiveScene, Mat4, Path, Preview, Value, Vec3, World};
use crate::preview::{Controls, View};
use genos_render::SurfaceMark;
use std::ops::Range;

/// A terrain vehicle controlled by a project during Play.
/// Remove vehicles in reverse spawn order before releasing earlier models.
pub struct PreviewVehicle {
    vehicle: Preview,
    hull: Hull,
    draws: Range<usize>,
    surfaces: SurfaceMark,
    shadow_depth: usize,
}

impl PreviewVehicle {
    /// Spawn a parked vehicle using the editor's vehicle settings and local asset paths.
    ///
    /// # Errors
    /// Invalid settings, missing assets or missing terrain leave the scene unchanged.
    pub fn spawn(
        live: &mut LiveScene,
        command: &Value,
        dir: &Path,
        eye: Vec3,
        yaw: f32,
    ) -> Result<Self, String> {
        let world = terrain(live)?;
        let start = world.objects.len();
        let surfaces = world.mark_surfaces();
        let loaded = Preview::load(command, dir, eye, yaw, live).and_then(|vehicle| {
            let hull = vehicle.car.hull().ok_or("vehicle has no chassis")?;
            Ok((vehicle, hull))
        });
        let world = terrain(live)?;
        let (vehicle, hull) = match loaded {
            Ok(pair) => pair,
            Err(error) => {
                world.objects.truncate(start);
                world.restore_surfaces(surfaces);
                return Err(error);
            }
        };
        world.moving_occluders.splice(..0, vehicle.shadows);
        let instance = Self {
            vehicle,
            hull,
            draws: start..world.objects.len(),
            surfaces,
            shadow_depth: world.moving_occluders.len(),
        };
        if !instance.vehicle.place(live, Some(instance.shadow_depth)) {
            instance.remove(live);
            return Err("cannot place vehicle in terrain scene".into());
        }
        Ok(instance)
    }

    /// The current collision box in world coordinates.
    #[must_use]
    pub fn hull(&self) -> Hull {
        self.hull
    }

    /// Transform from vehicle coordinates to world coordinates.
    #[must_use]
    pub fn body(&self) -> Mat4 {
        Mat4::from_cols(self.vehicle.car.body())
    }

    /// Apply the project's current road grip and extra water film before driving.
    /// Pass one and zero to return to the vehicle's configured tyres.
    pub fn set_contact_conditions(&mut self, grip_fraction: f32, water_mm: f32) {
        self.vehicle.car.set_contact_conditions(grip_fraction, water_mm);
    }

    /// Set the fraction of the authored hatch angle for the next placement.
    ///
    /// # Errors
    /// The vehicle has no hatch or the fraction is outside 0 to 1.
    pub fn set_hatch_opening(&mut self, fraction: f32) -> Result<(), String> {
        if !(0.0..=1.0).contains(&fraction) {
            return Err("hatch opening must be between 0 and 1".into());
        }
        let hatch = self
            .vehicle
            .controls
            .iter_mut()
            .find(|control| control.motion.opening().is_some())
            .ok_or("vehicle has no hatch")?;
        hatch.motion = super::Motion::hatch(fraction);
        Ok(())
    }

    /// Fraction of the authored hatch angle, if the vehicle has a hatch.
    #[must_use]
    pub fn hatch_opening(&self) -> Option<f32> {
        self.vehicle.hatch_opening()
    }

    /// Target step of a fitted pose group, or zero (closed) and one (open) for the hatch.
    #[must_use]
    pub fn equipment_step(&self, key: Key) -> Option<usize> {
        if key == Key::key_h {
            for control in &self.vehicle.controls {
                if let super::Motion::Hatch { open, .. } = control.motion {
                    return Some(usize::from(open));
                }
            }
        }
        self.vehicle
            .poses
            .iter()
            .find_map(|group| group.step_for(key))
    }

    /// Select the next pose using the same logical key as the driver.
    pub fn cycle_equipment(&mut self, key: Key) {
        if key == Key::key_h {
            for control in &mut self.vehicle.controls {
                control.motion.advance(true, 0.);
            }
        }
        for group in &mut self.vehicle.poses {
            if group.step_for(key).is_some() {
                group.cycle(false);
            }
        }
    }

    /// Animate hinges on a parked vehicle without advancing its chassis or driver camera.
    ///
    /// # Errors
    /// Invalid frame duration or vehicle draws no longer in the scene.
    pub fn advance_parked_equipment(
        &mut self,
        live: &mut LiveScene,
        seconds: f32,
    ) -> Result<(), String> {
        if !seconds.is_finite() || seconds < 0. {
            return Err("invalid equipment frame duration".into());
        }
        let body = self.body();
        let vehicle = &mut self.vehicle;
        for control in &mut vehicle.controls {
            if let super::Motion::Hatch { open, travel } = control.motion {
                if (open && travel >= 1.) || (!open && travel <= 0.) {
                    continue;
                }
                control.motion.advance(false, seconds);
                if !control.place(&vehicle.car, terrain(live)?) {
                    return Err("vehicle hatch is no longer resident".into());
                }
            }
        }
        for group in &mut vehicle.poses {
            if group.moving() {
                group.advance(|_| false, false, seconds);
                if !group.place(body, terrain(live)?) {
                    return Err("vehicle pose is no longer resident".into());
                }
            }
        }
        Ok(())
    }

    /// Replace the supported payload before driving, settling or presenting this frame.
    /// Supply frame seconds for externally presented motion. Use an empty slice to unload.
    /// The payload is independent of the additional parked force passed to `settle`.
    ///
    /// # Errors
    /// Non-finite values, negative mass or time, or loads on a vehicle without springs.
    pub fn set_loads(
        &mut self,
        seconds: f32,
        loads: &[crate::VehicleLoadPoint],
    ) -> Result<(), String> {
        self.vehicle.car.set_loads(seconds, loads).map_err(String::from)
    }

    /// Step a parked vehicle with weight at a point in vehicle coordinates.
    /// Supply zero kg to let the suspension rebound.
    ///
    /// # Errors
    /// Invalid time or load, missing suspension for a load, or missing scene data.
    pub fn settle(
        &mut self,
        live: &mut LiveScene,
        seconds: f32,
        support_kg: f32,
        local_point: Vec3,
    ) -> Result<(), String> {
        let mut result = Err("vehicle requires terrain");
        live.with_terrain_physics(|ground, trees| {
            result = self
                .vehicle
                .car
                .settle(seconds, support_kg, local_point, ground, trees);
        });
        result?;
        self.vehicle.active = false;
        self.place(live)
    }

    /// Engine and tyre audio while driving. Parked vehicles are silent.
    #[must_use]
    pub fn drive_sound(&self, live: &LiveScene) -> Option<super::Drive> {
        self.vehicle.drive_sound(live)
    }

    /// Sample engine audio even when the driver has left the vehicle.
    #[must_use]
    pub fn engine_sound(&self, live: &LiveScene) -> super::Drive {
        self.vehicle.engine_sound(live)
    }

    /// Drive one frame. Supply only the other vehicles' parked hulls.
    ///
    /// # Errors
    /// The terrain world or vehicle draws are no longer resident.
    pub fn drive(
        &mut self,
        live: &mut LiveScene,
        controls: &Controls<'_>,
        parked: &[Hull],
    ) -> Result<View, String> {
        self.look(controls);
        self.vehicle.car.set_parked(parked);
        self.vehicle.drive(live, controls);
        live.sync_terrain_damage(controls.seconds);
        self.place(live)?;
        Ok(self.view(live, controls, parked))
    }

    /// Present an externally simulated route. When a payload is present, the
    /// suspension still responds to weight and changes in speed or heading.
    /// Supply the ground point between the axles, yaw in radians and
    /// signed speed in m/s paired with steering from -1 left to +1 right.
    /// Only the driver supplies controls and receives a camera.
    ///
    /// # Errors
    /// The pose is invalid or the vehicle is no longer resident.
    pub fn present(
        &mut self,
        live: &mut LiveScene,
        center: Vec3,
        yaw: f32,
        motion: [f32; 2],
        controls: Option<&Controls<'_>>,
        parked: &[Hull],
    ) -> Result<Option<View>, String> {
        self.present_pitch(live, center, [yaw, 0.], motion, controls, parked)
    }

    /// Present a replicated climb with `[yaw, pitch]` in radians. Zero pitch follows the local terrain.
    ///
    /// # Errors
    /// The pose is invalid or the vehicle is no longer resident.
    pub fn present_pitch(
        &mut self,
        live: &mut LiveScene,
        center: Vec3,
        angles: [f32; 2],
        [speed, steer]: [f32; 2],
        controls: Option<&Controls<'_>>,
        parked: &[Hull],
    ) -> Result<Option<View>, String> {
        self.vehicle.car.present(center, angles, speed, steer, &|p| live.terrain_height(p))?;
        self.present_view(live, controls, parked)
    }

    /// Present an authoritative chassis with yaw, pitch and roll in radians.
    /// Preserve the supplied attitude even in flight or on a bank.
    ///
    /// # Errors
    /// The pose is invalid or the vehicle is no longer resident.
    pub fn present_rigid(
        &mut self,
        live: &mut LiveScene,
        center: Vec3,
        angles: [f32; 3],
        [speed, steer]: [f32; 2],
        controls: Option<&Controls<'_>>,
        parked: &[Hull],
    ) -> Result<Option<View>, String> {
        self.vehicle.car.present_rigid(center, angles, speed, steer)?;
        self.present_view(live, controls, parked)
    }

    fn present_view(
        &mut self,
        live: &mut LiveScene,
        controls: Option<&Controls<'_>>,
        parked: &[Hull],
    ) -> Result<Option<View>, String> {
        if let Some(driver) = controls {
            self.look(driver);
            let (_, throttle, _) = driver.driving(&mut self.vehicle.steer);
            self.vehicle.throttle = throttle.abs();
        } else {
            self.vehicle.active = false;
            self.vehicle.look = [0.; 2];
        }
        self.place(live)?;
        Ok(controls.map(|driver| self.view(live, driver, parked)))
    }

    fn look(&mut self, controls: &Controls<'_>) {
        let vehicle = &mut self.vehicle;
        vehicle.active = true;
        for control in &mut vehicle.controls {
            control.motion.advance(controls.pressed(Key::key_h), controls.seconds);
        }
        let reverse = controls.down(Key::key_shift_left) || controls.down(Key::key_shift_right);
        for group in &mut vehicle.poses {
            let enabled = group.while_driving;
            group.advance(|key| enabled && controls.pressed(key), reverse, controls.seconds);
        }
        vehicle.cab ^= controls.view_toggle();
        vehicle.look[0] += controls.look[0];
        vehicle.look[1] = (vehicle.look[1] + controls.look[1]).clamp(-1., 0.6);
    }

    fn place(&mut self, live: &mut LiveScene) -> Result<(), String> {
        self.hull = self.vehicle.car.hull().ok_or("vehicle has no chassis")?;
        if !self.vehicle.place(live, Some(self.shadow_depth)) {
            return Err("vehicle is no longer resident".into());
        }
        Ok(())
    }

    fn view(&self, live: &LiveScene, controls: &Controls<'_>, parked: &[Hull]) -> View {
        let (eye, yaw, pitch) = self.vehicle.camera(live, parked);
        let speed = (self.vehicle.car.speed() * 3.6).round() + 0.0;
        View {
            eye,
            yaw,
            pitch,
            hint: if controls.using_gamepad() {
                format!(
                    "{speed} km/h    {0} drive    {1} brake    {2} + {0} reverse    {3} view",
                    controls.driving_prompt(Key::key_w, "RT"),
                    controls.driving_prompt(Key::key_space, "LT"),
                    controls.driving_prompt(Key::key_s, "LB"),
                    controls.driving_prompt(Key::key_c, "RS")
                )
            } else {
                let key = |k| crate::preview::key_label(controls.bound_key(k));
                let movement = [Key::key_w, Key::key_a, Key::key_s, Key::key_d].map(key).concat();
                format!("{speed} km/h    {movement} drive    {} brake    {} view", key(Key::key_space), key(Key::key_c))
            },
        }
    }

    /// Stop without moving the vehicle or resetting its condition.
    pub fn park(&mut self) {
        self.vehicle.car.park();
        self.vehicle.active = false;
        self.vehicle.look = [0.; 2];
    }

    /// Release this vehicle's transient draws and materials on leaving Play.
    pub fn remove(self, live: &mut LiveScene) {
        let Some(world) = live.terrain_world_mut() else {
            return;
        };
        if self.vehicle.world_id != world.identity() {
            return;
        }
        if let Some(start) = world.moving_occluders.len().checked_sub(self.shadow_depth) {
            world
                .moving_occluders
                .drain(start..start + self.vehicle.shadows.len());
        }
        if world.objects.len() == self.draws.end {
            world.objects.truncate(self.draws.start);
            world.restore_surfaces(self.surfaces);
        } else if let Some(draws) = world.objects.get_mut(self.draws) {
            for draw in draws {
                draw.hidden = true;
            }
        }
    }
}

fn terrain(live: &mut LiveScene) -> Result<&mut World, String> {
    live.terrain_world_mut()
        .ok_or_else(|| "vehicle requires terrain".into())
}
