use super::road_motion::{RoadCar, Steering, Tuning};
use genos_json::Value;
use genos_math::f32_from_f64;
use genos_scene::Vec3;
/// # Errors
/// Returns an error if `field` is missing or does not contain a finite,
/// positive `f32` value.
pub fn positive(command: &Value, field: &str) -> Result<f32, String> {
    command
        .get(field)
        .and_then(number)
        .filter(|n| *n > 0.0)
        .ok_or_else(|| format!("vehicle requires positive {field}"))
}

/// # Errors
/// Returns an error if `key` is missing or its value is not a finite
/// number in `low..=high`.
pub fn setting(config: &Value, key: &str, low: f32, high: f32) -> Result<f32, String> {
    config
        .get(key)
        .and_then(number)
        .filter(|n| (low..=high).contains(n))
        .ok_or_else(|| format!("vehicle {key} must be in {low}..={high}"))
}

fn tyre_spring(
    w: &Value,
    mass: f32,
    unsprung: f32,
) -> Result<super::road_motion::TyreSpring, String> {
    use super::road_motion::TyreSpring;
    let limit = unsprung * 14400.;
    let Some(curve) = w.get("tyre_curve") else {
        return setting(w, "tyre_n_m", mass * 10., limit).map(TyreSpring::linear);
    };
    if w.get("tyre_n_m").is_some() {
        return Err("choose either tyre_curve or tyre_n_m".into());
    }
    let step = positive(curve, "step_m")?;
    let loads = curve
        .get("loads_n")
        .and_then(Value::as_array)
        .ok_or("tyre_curve requires loads_n")?
        .iter()
        .map(|v| number(v).ok_or("invalid tyre load"))
        .collect::<Result<Vec<_>, _>>()?;
    TyreSpring::sampled(step, &loads, limit)
}

/// # Errors
/// Returns an error for invalid dimensions or vehicle settings, or if
/// terrain is unavailable at the spawn point or a wheel.
pub fn configured_car(
    command: &Value,
    eye: Vec3,
    yaw: f32,
    ground: &dyn Fn(Vec3) -> Option<f32>,
) -> Result<(RoadCar, f32, f32, f32), String> {
    let track = positive(command, "track")?;
    let wheelbase = positive(command, "wheelbase")?;
    let radius = positive(command, "radius")?;
    let mut car = RoadCar::new(eye, yaw, wheelbase, track, radius, ground)
        .ok_or("vehicle needs resident terrain at spawn and all four wheels")?;
    if let Some(settings) = command.get("steering") {
        car.set_rear_steering(match settings.get("axle") {
            None => false,
            Some(value) => match value.as_str() {
                Some("front") => false,
                Some("rear") => true,
                _ => return Err("steering axle must be front or rear".into()),
            },
        });
        car.set_steering(Steering {
            inner_degrees: setting(settings, "inner_degrees", 1., 70.)?,
            lock_seconds: setting(settings, "lock_seconds", 0.1, 5.)?,
            return_seconds: settings
                .get("return_seconds")
                .map(|_| setting(settings, "return_seconds", 0.05, 5.))
                .transpose()?,
        });
    }
    if let Some(settings) = command.get("suspension") {
        car.suspend(suspension(settings, track, wheelbase, radius)?);
    }
    if let Some(config) = command.get("tyres") {
        if let Some(surfaces) = command.get("surfaces") {
            car.set_rolling(config, surfaces)?;
        } else {
            car.set_tyres(config)?;
        }
    }
    if let Some(config) = command.get("drivetrain") {
        car.set_drive(config)?;
    }
    Ok((car, track, wheelbase, radius))
}

fn suspension(config: &Value, track: f32, wheelbase: f32, radius: f32) -> Result<Tuning, String> {
    let field = |key, low, high| setting(config, key, low, high);
    let mass = field("mass_kg", 20., 100_000.)?;
    let spring = field("spring_n_m", 2. * mass, 100. * mass)?;
    let critical = (mass * spring).sqrt();
    let wheel = if let Some(w) = config.get("wheel") {
        let unsprung = setting(w, "unsprung_kg", mass * 0.005, mass * 0.125)?;
        let friction = |key| {
            w.get(key)
                .map_or(Ok(0.), |_| setting(w, key, 0., mass * 9.81))
        };
        let center = |key| {
            w.get(key)
                .map(|_| setting(w, key, -0.5 * track, 0.5 * track))
                .transpose()
                .map(|height| height.unwrap_or(0.))
        };
        Some(super::road_motion::WheelTuning {
            roll_centers_m: [
                center("front_roll_center_m")?,
                center("rear_roll_center_m")?,
            ],
            friction_n: [friction("front_friction_n")?, friction("rear_friction_n")?],
            unsprung_kg: unsprung,
            rim_radius_m: w
                .get("rim_radius_m")
                .map(|_| setting(w, "rim_radius_m", 0., radius))
                .transpose()?,
            tyre: tyre_spring(w, mass, unsprung)?,
            tyre_damping_ns_m: w.get("tyre_damping_ns_m").map_or(Ok(0.), |_| {
                setting(w, "tyre_damping_ns_m", 0., unsprung * 120.)
            })?,
            relief_mps: setting(w, "relief_mps", 0.01, 20.)?,
            compression_limit_n: setting(w, "compression_limit_n", 1., mass * 100.)?,
            rebound_limit_n: setting(w, "rebound_limit_n", 1., mass * 100.)?,
        })
    } else {
        None
    };
    let optional = |key, low, high, default| {
        config
            .get(key)
            .map_or(Ok(default), |_| field(key, low, high))
    };
    let bar_limit = 0.5 * spring * track.powi(2);
    let front = field("anti_roll_nm_rad", 0., bar_limit)?;
    let right = optional("cg_right_m", -track / 2., track / 2., 0.)?;
    let forward = optional("cg_forward_m", -wheelbase / 2., wheelbase / 2., 0.)?;
    let lightest = mass * (0.5 - right.abs() / track) * (0.5 - forward.abs() / wheelbase);
    if lightest <= wheel.map_or(0., |w| w.unsprung_kg) {
        return Err("vehicle centre of gravity leaves a spring unloaded".into());
    }
    Ok(Tuning {
        wheel,
        mass_kg: mass,
        spring_n_m: [
            optional("front_spring_n_m", 2. * mass, 100. * mass, spring)?,
            spring,
        ],
        compression_ns_m: field("compression_ns_m", 0.05 * critical, 1.5 * critical)?,
        bump_damping_ns_m: field("bump_damping_ns_m", 0., 4. * critical)?,
        rebound_ns_m: field("rebound_ns_m", 0.05 * critical, 1.5 * critical)?,
        anti_roll_nm_rad: [
            front,
            optional("rear_anti_roll_nm_rad", 0., bar_limit, front)?,
        ],
        cg_right_m: right,
        cg_forward_m: forward,
        cg_height_m: field("cg_height_m", 0.01, track)?,
        roll_arm_m: field("roll_arm_m", 0., track)?,
        bump_m: field("bump_m", 0.01, track * 0.5)?,
        droop_m: field("droop_m", 0.01, track * 0.5)?,
        grip: field("grip", 0.05, 2.)?,
    })
}

pub fn number(value: &Value) -> Option<f32> {
    value.as_f64().map(f32_from_f64).filter(|n| n.is_finite())
}
