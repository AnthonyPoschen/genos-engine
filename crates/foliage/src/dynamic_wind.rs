//! Runtime UE 5.7 Dynamic Wind skeletal solver for Nanite Foliage Assemblies.
//!
//! Consumes cook-time [`WindBoneData`], advected world [`Wind`], and interactive
//! [`Contact`] push capsules to produce hierarchical rigid-body bone skinning
//! matrices (`[f32; 16]`, column-major) with zero vertex shader WPO.

use crate::assembly::{PlantAssembly, WindBoneData};
use crate::{Contact, Wind};
use genos_math::{Mat4, Vec3};

const AIR_DENSITY: f32 = 1.225;
const DRAG_COEFFICIENT: f32 = 0.6;
const BASE_NATURAL_OMEGA: f32 = 9.0;
const DAMPING_RATIO: f32 = 0.55;
const MAX_DEFLECTION_RAD: f32 = 0.85;
const MAX_SUBSTEP_DT: f32 = 1.0 / 60.0;
const MAX_SUBSTEPS: usize = 8;
const REST_EPSILON_SQ: f32 = 1.0e-10;

/// Per-plant runtime skeletal wind state and hierarchical bone skinning matrices.
#[derive(Clone, Debug, PartialEq)]
pub struct DynamicWindState {
    /// Per-bone angular deflection `[pitch_x, roll_z]` in radians.
    deflections: Vec<[f32; 2]>,
    /// Per-bone angular velocity `[pitch_vel, roll_vel]` in radians/sec.
    angular_velocities: Vec<[f32; 2]>,
    /// Per-bone hierarchical world-space skinning matrices (column-major 4x4).
    bone_matrices: Vec<[f32; 16]>,
}

impl DynamicWindState {
    /// Allocate a rest-pose solver state for `bone_count` bones.
    #[must_use]
    pub fn new(bone_count: usize) -> Self {
        Self {
            deflections: vec![[0.0; 2]; bone_count],
            angular_velocities: vec![[0.0; 2]; bone_count],
            bone_matrices: vec![Mat4::IDENTITY.cols; bone_count],
        }
    }

    /// Allocate a rest-pose solver state sized to match a [`PlantAssembly`].
    #[must_use]
    pub fn from_assembly(assembly: &PlantAssembly) -> Self {
        Self::new(assembly.bones.len())
    }

    /// Per-bone `[pitch, roll]` angular deflections in radians.
    #[must_use]
    pub fn deflections(&self) -> &[[f32; 2]] {
        &self.deflections
    }

    /// Per-bone `[pitch_vel, roll_vel]` angular velocities in radians/sec.
    #[must_use]
    pub fn angular_velocities(&self) -> &[[f32; 2]] {
        &self.angular_velocities
    }

    /// Per-bone hierarchical world-space skinning matrices (column-major `[f32; 16]`).
    #[must_use]
    pub fn bone_matrices(&self) -> &[[f32; 16]] {
        &self.bone_matrices
    }

    /// Peak angular deflection magnitude across all bones in radians.
    #[must_use]
    pub fn max_deflection_rad(&self) -> f32 {
        self.deflections
            .iter()
            .map(|&[p, r]| p.hypot(r))
            .fold(0.0_f32, f32::max)
    }

    /// Whether every entry of every bone matrix is finite.
    #[must_use]
    pub fn all_matrices_finite(&self) -> bool {
        self.bone_matrices
            .iter()
            .all(|m| m.iter().all(|v| v.is_finite()))
    }

    /// Advance the damped spring wind and contact solver by `dt` seconds and
    /// recompute hierarchical world-space bone skinning matrices.
    pub fn step(
        &mut self,
        bones: &[WindBoneData],
        wind: &Wind,
        root_pos: [f32; 3],
        time_s: f32,
        dt: f32,
        contacts: &[Contact],
    ) {
        self.resize_to(bones.len());
        let root = Vec3::new(root_pos[0], root_pos[1], root_pos[2]);

        if dt.is_finite() && dt > 0.0 {
            let clamped_dt = dt.min(MAX_SUBSTEP_DT * 8.0);
            let mut remaining = clamped_dt;
            let mut sub_time = time_s;
            for _ in 0..MAX_SUBSTEPS {
                if remaining <= 1.0e-6 {
                    break;
                }
                let step_dt = remaining.min(MAX_SUBSTEP_DT);
                self.integrate_substep(bones, wind, root, sub_time, step_dt, contacts);
                remaining -= step_dt;
                sub_time += step_dt;
            }
        }

        self.rebuild_matrices(bones, root);
    }

    fn resize_to(&mut self, count: usize) {
        if self.deflections.len() != count {
            self.deflections.resize(count, [0.0; 2]);
            self.angular_velocities.resize(count, [0.0; 2]);
            self.bone_matrices.resize(count, Mat4::IDENTITY.cols);
        }
    }

    fn integrate_substep(
        &mut self,
        bones: &[WindBoneData],
        wind: &Wind,
        root: Vec3,
        time_s: f32,
        dt: f32,
        contacts: &[Contact],
    ) {
        for (idx, bone) in bones.iter().enumerate() {
            let rest = vec3_from_array(bone.rest_position);
            let cop = vec3_from_array(bone.center_of_pressure);
            let raw_lever = cop - rest;
            let lever = if raw_lever.length_squared() > 1.0e-4 {
                raw_lever
            } else {
                Vec3::new(0.0, 0.15, 0.0)
            };
            let lever_len = lever.length().max(0.12);

            let cop_world = root + cop;
            let wind_vel = wind.sample(cop_world, time_s);
            let wind_speed = wind_vel.length();
            let area = bone.cumulative_wind_area.max(0.0);
            let wind_force = if wind_speed > 1.0e-5 && area > 0.0 {
                wind_vel * (0.5 * AIR_DENSITY * DRAG_COEFFICIENT * area * wind_speed)
            } else {
                Vec3::ZERO
            };

            let contact_force = contact_push_force(cop_world, lever_len, contacts);
            let torque = lever.cross(wind_force + contact_force);

            let mass = bone.cumulative_mass.max(0.02);
            let inertia = (mass * lever_len * lever_len).max(0.005);
            let omega = BASE_NATURAL_OMEGA / (1.0 + 0.45 * mass.powf(0.35));
            let stiffness_k = omega * omega;
            let damping_c = 2.0 * DAMPING_RATIO * omega;

            let (Some(def), Some(vel)) = (
                self.deflections.get_mut(idx),
                self.angular_velocities.get_mut(idx),
            ) else {
                continue;
            };

            let torque_axes = [torque.x / inertia, torque.z / inertia];
            for axis in 0..2 {
                let acc = torque_axes[axis] - stiffness_k * def[axis] - damping_c * vel[axis];
                vel[axis] = (vel[axis] + acc * dt).clamp(-12.0, 12.0);
                def[axis] += vel[axis] * dt;
            }

            let mag = def[0].hypot(def[1]);
            if mag > MAX_DEFLECTION_RAD {
                let scale = MAX_DEFLECTION_RAD / mag;
                def[0] *= scale;
                def[1] *= scale;
                vel[0] *= 0.5;
                vel[1] *= 0.5;
            }

            let torque_sq = torque_axes[0] * torque_axes[0] + torque_axes[1] * torque_axes[1];
            let state_sq =
                def[0] * def[0] + def[1] * def[1] + vel[0] * vel[0] + vel[1] * vel[1];
            if torque_sq < REST_EPSILON_SQ && state_sq < REST_EPSILON_SQ {
                *def = [0.0, 0.0];
                *vel = [0.0, 0.0];
            }
        }
    }

    fn rebuild_matrices(&mut self, bones: &[WindBoneData], root: Vec3) {
        let root_translation = Mat4::from_translation(root);
        let mut local_skin: Vec<Mat4> = Vec::with_capacity(bones.len());

        for (idx, bone) in bones.iter().enumerate() {
            let [pitch, roll] = self.deflections.get(idx).copied().unwrap_or([0.0; 2]);
            let rest = vec3_from_array(bone.rest_position);
            let mag = pitch.hypot(roll);
            let delta = if mag > 1.0e-7 {
                let axis = Vec3::new(pitch / mag, 0.0, roll / mag);
                Mat4::from_translation(rest)
                    * Mat4::from_axis_angle(axis, mag)
                    * Mat4::from_translation(-rest)
            } else {
                Mat4::IDENTITY
            };

            let parent_skin = bone
                .parent
                .and_then(|p| local_skin.get(usize::from(p)).copied())
                .unwrap_or(Mat4::IDENTITY);
            let combined = parent_skin * delta;
            local_skin.push(combined);

            if let Some(slot) = self.bone_matrices.get_mut(idx) {
                let world = if root == Vec3::ZERO {
                    combined
                } else {
                    root_translation * combined
                };
                *slot = world.cols;
            }
        }
    }
}

fn contact_push_force(cop_world: Vec3, lever_len: f32, contacts: &[Contact]) -> Vec3 {
    let mut total = Vec3::ZERO;
    for contact in contacts {
        if !contact.radius.is_finite() || !contact.mass.is_finite() {
            continue;
        }
        let reach = contact.radius.max(0.05) + lever_len.max(0.15);
        let delta = cop_world - contact.center;
        let dist = delta.length();
        if dist >= reach {
            continue;
        }
        let penetration = (1.0 - dist / reach).clamp(0.0, 1.0);
        let dir = if dist > 1.0e-4 {
            delta * (1.0 / dist)
        } else if contact.velocity.length_squared() > 1.0e-4 {
            contact.velocity.normalize()
        } else {
            Vec3::X
        };
        let impulse_scale = (4.0 + contact.velocity.length()) * penetration;
        let mass_scale = contact.mass.clamp(1.0, 200.0) * 0.25;
        total += dir * (impulse_scale * mass_scale);
    }
    total
}

fn vec3_from_array(v: [f32; 3]) -> Vec3 {
    Vec3::new(v[0], v[1], v[2])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::procedural::{PlantKind, PlantRecipe};

    #[test]
    fn zero_wind_keeps_bones_at_rest_identity_transforms() {
        let assembly = PlantRecipe::new(PlantKind::Fir, 42).generate_assembly();
        let mut state = DynamicWindState::from_assembly(&assembly);
        let calm = Wind::default();

        for step in 0..30 {
            let t = f32::from(u16::try_from(step).unwrap_or(0)) * (1.0 / 60.0);
            state.step(&assembly.bones, &calm, [0.0; 3], t, 1.0 / 60.0, &[]);
        }

        assert_eq!(state.bone_matrices().len(), assembly.bones.len());
        for (idx, mat) in state.bone_matrices().iter().enumerate() {
            assert_eq!(
                *mat,
                Mat4::IDENTITY.cols,
                "bone {idx} drifted from rest identity under zero wind"
            );
        }
        assert!(state.max_deflection_rad() <= 1.0e-7);
    }

    #[test]
    fn steady_wind_deflects_trunk_in_wind_direction_and_tips_more_than_trunk() {
        let assembly = PlantRecipe::new(PlantKind::Broadleaf, 7).generate_assembly();
        let mut state = DynamicWindState::from_assembly(&assembly);
        let wind = Wind::new(Vec3::new(10.0, 0.0, 0.0), 0.0, 1);

        for step in 0..120 {
            let t = f32::from(u16::try_from(step).unwrap_or(0)) * (1.0 / 60.0);
            state.step(&assembly.bones, &wind, [0.0; 3], t, 1.0 / 60.0, &[]);
        }

        assert!(state.all_matrices_finite());
        assert!(state.max_deflection_rad() <= MAX_DEFLECTION_RAD + 1.0e-5);

        let trunk_mat = Mat4::from_cols(state.bone_matrices()[0]);
        let trunk_top = trunk_mat.transform_point(Vec3::new(0.0, 1.0, 0.0));
        assert!(
            trunk_top.x > 0.005,
            "trunk should lean into +X wind, got trunk_top = {trunk_top:?}"
        );

        let trunk_def = state.deflections()[0][0].hypot(state.deflections()[0][1]);
        let max_child_world_shift = assembly
            .bones
            .iter()
            .enumerate()
            .skip(1)
            .map(|(i, b)| {
                let m = Mat4::from_cols(state.bone_matrices()[i]);
                let cop = vec3_from_array(b.center_of_pressure);
                (m.transform_point(cop) - cop).length()
            })
            .fold(0.0_f32, f32::max);
        let trunk_pressure_center = vec3_from_array(assembly.bones[0].center_of_pressure);
        let trunk_world_shift =
            (trunk_mat.transform_point(trunk_pressure_center) - trunk_pressure_center).length();

        assert!(
            trunk_def > 0.0 && max_child_world_shift > trunk_world_shift,
            "branch tips should deflect more than trunk: trunk_shift={trunk_world_shift}, max_child_shift={max_child_world_shift}"
        );
    }

    #[test]
    fn interactive_contact_pushes_bone_away_and_settles_back() {
        let assembly = PlantRecipe::new(PlantKind::Shrub, 11).generate_assembly();
        let mut state = DynamicWindState::from_assembly(&assembly);
        let calm = Wind::default();

        let cop0 = vec3_from_array(assembly.bones[0].center_of_pressure);
        let pusher = Contact {
            center: Vec3::new(cop0.x - 0.15, cop0.y, cop0.z),
            radius: 0.45,
            velocity: Vec3::new(3.0, 0.0, 0.0),
            mass: 75.0,
        };

        for step in 0..30 {
            let t = f32::from(u16::try_from(step).unwrap_or(0)) * (1.0 / 60.0);
            state.step(&assembly.bones, &calm, [0.0; 3], t, 1.0 / 60.0, &[pusher]);
        }

        let peak_def = state.max_deflection_rad();
        let pushed_mat = Mat4::from_cols(state.bone_matrices()[0]);
        let pushed_cop = pushed_mat.transform_point(cop0);
        assert!(
            peak_def > 0.02 && pushed_cop.x > cop0.x,
            "contact on -X side should push bone toward +X: peak_def={peak_def}, cop0={cop0:?}, pushed={pushed_cop:?}"
        );

        for step in 30..300 {
            let t = f32::from(u16::try_from(step).unwrap_or(0)) * (1.0 / 60.0);
            state.step(&assembly.bones, &calm, [0.0; 3], t, 1.0 / 60.0, &[]);
        }

        let settled_def = state.max_deflection_rad();
        assert!(
            settled_def < peak_def * 0.1,
            "bone should settle back after contact leaves: peak={peak_def}, settled={settled_def}"
        );
        assert!(state.all_matrices_finite());
    }
}
