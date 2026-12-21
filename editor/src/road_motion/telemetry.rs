//! Physics readouts are constructed on request, never in the render loop.
use super::{Mat4, RoadCar, Vec3};
use genos_json::{array, bool as flag, float, int, object, string, Value};

fn num(v: f32) -> Value {
    float(f64::from(v))
}
fn vector(v: Vec3) -> Value {
    array([v.x, v.y, v.z].map(num).to_vec())
}
fn count(n: usize) -> Value {
    int(i64::try_from(n).unwrap_or(i64::MAX))
}

impl RoadCar {
    fn surface(&self, triangle: usize) -> Value {
        let Some(index) = &self.obstacles else {
            return Value::Null;
        };
        let piece = index.piece(triangle);
        object([
            ("triangle", count(triangle)),
            (
                "role",
                piece.map_or_else(|| string("fixed"), |p| string(&p.role)),
            ),
            (
                "structure",
                piece.map_or(Value::Null, |p| string(&p.structure)),
            ),
            ("fatigue", num(index.fatigue(triangle))),
            ("piece", piece.map_or(Value::Null, |p| string(&p.piece))),
            (
                "lost_supports",
                piece.map_or(Value::Null, |p| count(index.lost_supports(&p.structure))),
            ),
            (
                "collapsed",
                flag(piece.is_some_and(|p| index.is_collapsed(&p.structure))),
            ),
        ])
    }

    fn wheel_readout(&self) -> Value {
        let Some(r) = self.ride else {
            return Value::Null;
        };
        let wheels = self.wheels();
        array(
            ["fl", "fr", "rl", "rr"]
                .iter()
                .enumerate()
                .map(|(i, id)| {
                    let hub = Mat4::from_cols(wheels[i]).transform_point(Vec3::ZERO);
                    let mut supported = self.pose.hubs[i];
                    if let Some(wheel) = r.tune.wheel {
                        supported.y += self.tyre_radius_change(i, &r, wheel);
                    }
                    object([
                        ("corner", string(*id)),
                        ("hub_m", vector(hub)),
                        ("supported_hub_m", vector(supported)),
                        ("gap_m", num(hub.y - supported.y)),
                        ("loaded", flag(r.loads[i] + r.solid[i].2 > 0.)),
                        ("solid_point_m", vector(r.solid[i].0)),
                        ("solid_normal", vector(r.solid[i].1)),
                        ("solid_load_n", num(r.solid[i].2)),
                        ("load_n", num(r.loads[i])),
                        ("tyre_deflection_m", num(r.deflection[i])),
                        ("wheel_vertical_mps", num(r.wheel_speed[i])),
                        (
                            "surface",
                            string(r.patches[i].surface.as_str()),
                        ),
                        ("surface_source", string(r.patches[i].source)),
                        ("surface_labelled", flag(r.patches[i].labelled)),
                        ("grip_limit_n", num(r.patches[i].limit)),
                        ("lateral_n", num(r.patches[i].side)),
                        ("longitudinal_n", num(r.patches[i].drive)),
                        ("axle_torque_nm", self.drive.axles.map_or(Value::Null, |_| num(r.patches[i].torque_nm))),
                        ("wheel_rad_s", num(r.patches[i].spin.omega)),
                        ("slip_ratio", num(r.patches[i].spin.slip_ratio)),
                        ("grip_used", num(r.patches[i].drive.hypot(r.patches[i].side) / r.patches[i].limit.max(0.001))),
                        ("slip_rad", num(r.patches[i].slip)),
                        ("water_lift_fraction", num(r.patches[i].lift)),
                        ("travel_m", num(r.travel[i])),
                        ("compression_mps", num(r.compression_rate[i])),
                        ("spring_n", num(r.spring[i])),
                        ("damper_n", num(r.damper[i])),
                        ("suspension_friction_n", num(r.friction[i])),
                        ("bump_stop", flag(r.travel[i] >= r.tune.bump_m - 0.0001)),
                        ("full_droop", flag(r.travel[i] <= -r.tune.droop_m + 0.0001)),
                    ])
                })
                .collect(),
        )
    }
    pub(crate) fn readout(&self, key: &str) -> Value {
        match key {
            "motion" => object([
                ("payload_kg", self.ride.map_or(Value::Null, |r| num(r.tune.mass_kg - r.curb_mass))),
                ("mass_kg", self.ride.map_or(Value::Null, |r| num(r.tune.mass_kg))),
                ("local_cg_m", self.ride.map_or(Value::Null, |r| vector(r.cg))),
                (
                    "position_m",
                    vector(self.pose.body.transform_point(Vec3::ZERO)),
                ),
                ("yaw_rad", num(self.yaw)),
                ("speed_mps", num(self.speed)),
                ("slide_mps", vector(self.slide)),
                ("tumbling", flag(self.tumbling())),
                ("up", vector(self.pose.body.transform_vector(Vec3::Y))),
                ("angular_rad_s", vector(self.handling.angular)),
                ("airtime_s", num(self.handling.airtime)),
                ("last_flight_s", num(self.handling.last_flight)),
                ("peak_gap_m", num(self.handling.peak_gap)),
                ("rubble_delta_mps", vector(self.handling.rubble_delta)),
                ("vertical_mps", num(self.velocity().y)),
                (
                    "available_grip_mps2",
                    self.ride.map_or(Value::Null, |r| num(r.grip())),
                ),
                ("throttle", num(self.input.0)),
                ("steer", num(self.input.1)),
                ("brake", flag(self.input.2 > 0.)),
                ("brake_pressure", num(self.input.2)),
            ]),
            "wheels" => self.wheel_readout(),
            "collision" => object([
                ("blocked", flag(self.blocked)),
                ("missing_ground", flag(self.missing_ground)),
                ("normal", self.hit.map_or(Value::Null, |h| vector(h.normal))),
                ("last_tree_impact", self.tree_hit.map_or(Value::Null, |hit| object([
                    ("point_m", vector(hit.point)),
                    ("normal", vector(hit.normal)),
                    ("segment", count(hit.segment)),
                    ("normal_speed_mps", num(hit.closing)),
                    ("impulse_ns", num(hit.impulse)),
                    ("broken", flag(hit.broken)),
                ]))),
                (
                    "surface",
                    self.hit
                        .and_then(|h| h.triangle)
                        .map_or(Value::Null, |i| self.surface(i)),
                ),
                (
                    "half_extents_m",
                    self.bounds.map_or(Value::Null, |(_, half)| vector(half)),
                ),
            ]),
            "damage" => self.impact.as_ref().map_or(Value::Null, |damage| {
                let [guard, engine] = damage.condition();
                let [bumper, drive] = damage.rear_condition();
                let (furniture, awake_furniture, broken_furniture) = self
                    .obstacles
                    .as_ref()
                    .map_or((0, 0, 0), |i| i.loose_stats());
                let (total, awake, mass) = self
                    .obstacles
                    .as_ref()
                    .map_or((0, 0, 0.), |o| o.rubble_stats());
                object([
                    ("guard_fraction", num(guard)),
                    ("engine_fraction", num(engine)),
                    ("rear_bumper_fraction", num(bumper)),
                    ("rear_drive_fraction", num(drive)),
                    ("press_force_n", num(damage.force_n)),
                    ("furniture", count(furniture)),
                    ("moving_furniture", count(awake_furniture)),
                    ("broken_furniture", count(broken_furniture)),
                    ("impacts", count(damage.count)),
                    ("debris_bodies", count(total)),
                    ("awake_debris", count(awake)),
                    ("debris_kg", num(mass)),
                    (
                        "last_impact",
                        damage.last.map_or(Value::Null, |hit| {
                            object([
                                ("surface", self.surface(hit.triangle)),
                                ("normal", vector(hit.normal)),
                                ("point_m", vector(hit.point)),
                                ("released", count(hit.released)),
                                ("front", flag(hit.front)),
                                ("rear", flag(hit.rear)),
                                ("normal_speed_mps", num(hit.closing)),
                                ("impulse_ns", num(hit.impulse)),
                                ("vehicle_work_kj", num(hit.absorbed)),
                                ("structure_work_kj", num(hit.structural)),
                                ("broken", flag(hit.broken)),
                            ])
                        }),
                    ),
                ])
            }),
            _ => Value::Null,
        }
    }
}
