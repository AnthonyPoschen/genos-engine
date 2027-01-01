use super::{Cyclic, CyclicSpec, Drive, Rotor, RotorSpec, AIR_DENSITY, HOVER_TRIM};
use genos_math::{Quat, Vec3};

#[derive(Clone, Copy, Debug)]
pub struct Airframe {
    pub cg: Vec3,
    pub main_hub: Vec3,
    pub tail_hub: Vec3,
    pub drag_area: Vec3,
    pub fin_lift_area: f32,
    pub fin_side_area: f32,
    pub hub_drag_area: f32,
    pub yaw_radius: f32,
    pub pedal_moment: f32,
    pub yaw_damping: f32,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Controls {
    pub pitch: f32,
    pub roll: f32,
    pub yaw: f32,
}

#[derive(Clone, Debug)]
pub struct Flight {
    pub position: Vec3,
    pub velocity: Vec3,
    pub orientation: Quat,
    pub collective: f32,
    pub main_rotor_lost: bool,
    pub tail_rotor_lost: bool,
    pub residual: Vec3,
    pub drive: Drive,
    pub rotor: Rotor,
    pub yaw_rate: f32,
    pub cyclic: Cyclic,
    airframe: Airframe,
    wind_m_s: Vec3,
}

impl Flight {
    pub fn running(
        position: Vec3,
        drive: Drive,
        airframe: Airframe,
        rotor: RotorSpec,
        cyclic: CyclicSpec,
    ) -> Self {
        Self {
            position,
            velocity: Vec3::ZERO,
            orientation: Quat::IDENTITY,
            collective: HOVER_TRIM,
            main_rotor_lost: false,
            tail_rotor_lost: false,
            residual: Vec3::ZERO,
            drive,
            rotor: Rotor::running(rotor, drive),
            yaw_rate: 0.,
            cyclic: Cyclic::new(cyclic),
            airframe,
            wind_m_s: Vec3::ZERO,
        }
    }

    /// Wind is map-relative. The reference collective stays calibrated at sea level.
    pub fn set_air(&mut self, wind_m_s: Vec3, density_kg_m3: f32) {
        if wind_m_s.length_squared().is_finite() && density_kg_m3.is_finite() && density_kg_m3 > 0.
        {
            self.wind_m_s = wind_m_s;
            self.rotor.density_kg_m3 = density_kg_m3;
        } else {
            self.wind_m_s = Vec3::ZERO;
            self.rotor.density_kg_m3 = AIR_DENSITY;
        }
    }

    pub fn center_of_mass(&self) -> Vec3 {
        self.position + self.orientation.rotate(self.airframe.cg)
    }

    pub fn step_supported(&mut self, dt: f32) {
        if !self.main_rotor_lost {
            self.rotor.step(self.drive, self.collective, 0., 0., dt);
        }
    }

    /// Advance one free-flight tick. Return gravity plus main rotor acceleration
    /// so the caller can resolve landing loads at the new pose.
    pub fn step_free(&mut self, input: Controls, dt: f32) -> Vec3 {
        let relative = self.velocity - self.wind_m_s;
        let (tail_force, tail_moment) = self.tail_load(relative);
        let old_arm = self.orientation.rotate(self.airframe.cg);
        let spinning = Drive {
            rotor_hz: self.drive.rotor_hz * self.rotor.speed_ratio,
            ..self.drive
        };
        if !self.main_rotor_lost {
            self.cyclic.deflect(spinning, [input.pitch, input.roll], dt);
        }

        let rotor = self.rotor_axis();
        let axial = relative.dot(rotor);
        let thrust = if self.main_rotor_lost {
            0.
        } else {
            let in_plane = (relative - rotor * axial).length();
            self.rotor
                .step(self.drive, self.collective, axial, in_plane, dt)
        };
        if !self.main_rotor_lost {
            let arm = self.airframe.main_hub.y - self.airframe.cg.y;
            let [pitch, roll] = self.cyclic.integrate_in_air(
                spinning,
                relative.length(),
                arm * thrust,
                dt,
                self.rotor.density_kg_m3,
            );
            self.rotate_local(Vec3::new(-pitch, 0., -roll));
        }
        self.yaw_step(input.yaw, tail_moment, dt);
        let up = self.orientation.rotate(Vec3::Y);
        let vertical = relative.dot(up);
        let nose = self.orientation.rotate(-Vec3::Z);
        let side = self.orientation.rotate(Vec3::X);
        let along = relative.dot(nose);
        let across = relative.dot(side);

        // Estimated equivalent drag areas in square metres, in body axes.
        let drag = (nose * (self.airframe.drag_area.z * along * along.abs())
            + side * (self.airframe.drag_area.x * across * across.abs())
            + up * (self.airframe.drag_area.y * vertical * vertical.abs()))
            * (0.5 * self.rotor.density_kg_m3);
        let free_fall = genos_math::curvature::acceleration(
            self.position + old_arm,
            self.velocity,
            crate::GRAVITY.y,
        );
        self.velocity +=
            ((rotor * thrust + tail_force - drag) / self.drive.mass_kg + free_fall) * dt;

        // Position is the skid datum. Transport the centre of mass, then
        // recover the new skid datum so rotation never propels the aircraft.
        let pivot = old_arm - self.orientation.rotate(self.airframe.cg);
        let displacement = self.velocity * dt + pivot + self.residual;
        let next = self.position + displacement;
        self.residual = displacement - (next - self.position);
        self.position = next;
        free_fall + rotor * (thrust / self.drive.mass_kg)
    }

    // Compose travel in airframe axes. In a bank the local pitch axis
    // tilts with the skids, so pulling back turns the nose into the bank.
    pub fn rotate_local(&mut self, travel: Vec3) {
        if travel == Vec3::ZERO {
            return;
        }
        let current = self.orientation;
        let delta = Quat::from_axis_angle(travel, travel.length());
        let a = Vec3::new(current.x, current.y, current.z);
        let b = Vec3::new(delta.x, delta.y, delta.z);
        let vector = b * current.w + a * delta.w + a.cross(b);
        self.orientation =
            Quat::new(vector.x, vector.y, vector.z, current.w * delta.w - a.dot(b)).normalize();
    }

    /// Resolve the airspeed at the tail, including the motion of the boom
    /// during yaw. Positive yaw turns right about the negative local Y axis.
    fn tail_load(&self, relative: Vec3) -> (Vec3, f32) {
        let arm = self
            .orientation
            .rotate(self.airframe.tail_hub - self.airframe.cg);
        let tangent = self.orientation.rotate(-Vec3::Y).cross(arm);
        let velocity = relative + tangent * self.yaw_rate;
        let side = self.orientation.rotate(Vec3::X);
        let nose = self.orientation.rotate(-Vec3::Z);
        let crossflow = velocity.dot(side);
        let along = velocity.dot(nose);
        // Estimated fin area times lift slope, with less side force at
        // broadside incidence. The offset tail hub also has profile drag.
        let fin = -0.5
            * self.rotor.density_kg_m3
            * crossflow
            * (self.airframe.fin_lift_area * along).hypot(self.airframe.fin_side_area * crossflow);
        let hub =
            -0.5 * self.rotor.density_kg_m3 * self.airframe.hub_drag_area * along * along.abs();
        let force = side * fin + nose * hub;
        (force, tangent.dot(force))
    }

    pub fn disc_tilt(&self) -> Quat {
        let [pitch, roll] = self.cyclic.tilt();
        Quat::from_axis_angle(Vec3::new(-pitch, 0., -roll), pitch.hypot(roll))
    }

    pub fn rotor_axis(&self) -> Vec3 {
        self.orientation.rotate(self.disc_tilt().rotate(Vec3::Y))
    }

    fn yaw_step(&mut self, pedal: f32, tail_moment: f32, dt: f32) {
        // Pedal moment and yaw damping in N m, inertia in kg m².
        let inertia = self.drive.mass_kg * self.airframe.yaw_radius.powi(2);
        let control = if !self.tail_rotor_lost {
            pedal * self.airframe.pedal_moment - self.yaw_rate * self.airframe.yaw_damping
        } else if !self.main_rotor_lost {
            self.rotor.shaft_torque_nm
        } else {
            0.
        };
        let torque = control + tail_moment;
        self.yaw_rate += torque / inertia * dt;
        self.rotate_local(-Vec3::Y * (self.yaw_rate * dt));
    }
}
