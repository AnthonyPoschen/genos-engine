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

    /// Engine and tyre audio while driving. Parked vehicles are silent.
    #[must_use]
    pub fn drive_sound(&self, live: &LiveScene) -> Option<super::Drive> {
        self.vehicle.drive_sound(live)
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

    /// Present an externally simulated vehicle without stepping local physics.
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
        [speed, steer]: [f32; 2],
        controls: Option<&Controls<'_>>,
        parked: &[Hull],
    ) -> Result<Option<View>, String> {
        self.vehicle.car.present(center, yaw, speed, steer, &|p| live.terrain_height(p))?;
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
        vehicle.cab ^= controls.pressed(Key::key_c) || controls.pressed(Key::gamepad_right_stick_press);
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
        let speed = self.vehicle.car.speed() * 3.6;
        View {
            eye,
            yaw,
            pitch,
            hint: if controls.using_gamepad() {
                format!("{speed:.0} km/h    RT drive    LT brake    LB + RT reverse    RS view")
            } else {
                format!("{speed:.0} km/h    WASD drive    Space brake    C view")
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
