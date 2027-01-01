use crate::{
    joint_limits::{euler_of_matrix, qeuler},
    skin::FINGERS,
    Mat3, Quat, Result, Vec3,
};
use serde_json::{json, Value};
use std::collections::HashMap;
type Rotations = Vec<(String, Quat)>;
fn turn(axis: Vec3, degrees: f64) -> Quat {
    Quat::from_axis_angle(axis.normalize(), degrees.to_radians())
}
fn tracks(rot: Rotations) -> Vec<Value> {
    let mut out = vec![];
    for (name, q) in rot {
        let e = euler_of_matrix(Mat3::from_quat(q)).map(|n| (n * 1e5).round_ties_even() / 1e5);
        out.push(json!({"bone":name,"keys":[{"time":0,"rotation":e}]}));
        if let Some(base) = name.strip_suffix("_l") {
            out.push(
                json!({"bone":format!("{base}_r"),"keys":[{"time":0,"rotation":[e.x,-e.y,-e.z]}]}),
            );
        }
    }
    out
}
fn fist(j: &HashMap<String, Vec3>, tail: &HashMap<String, Vec3>) -> Rotations {
    let hand = j["hand_l"];
    let along = (j["middle_1_l"] - hand).normalize();
    let across = (j["index_1_l"] - j["pinky_1_l"])
        .reject_from_normalized(along)
        .normalize();
    let mut palm = along.cross(across);
    if palm.x > 0. {
        palm = -palm;
    }
    let mut out = vec![];
    for finger in &FINGERS[1..] {
        let root = j[&format!("{finger}_1_l")];
        let digit = tail[&format!("{finger}_3_l")] - root;
        let sign = if (turn(across, 30.) * digit).dot(palm) > digit.dot(palm) {
            1.
        } else {
            -1.
        };
        let mut prev = root - hand;
        for (i, target) in [85., 100., 65.].into_iter().enumerate() {
            let name = format!("{finger}_{}_l", i + 1);
            let seg = tail[&name] - j[&name];
            out.push((
                name,
                turn(
                    across,
                    sign * (target - prev.angle_between(seg).to_degrees()).max(0.),
                ),
            ));
            prev = seg;
        }
    }
    let base = j["thumb_2_l"];
    let axis = (base - j["thumb_1_l"]).normalize().cross(palm).normalize();
    let tip = tail["thumb_3_l"];
    let target = j["ring_1_l"];
    let sign = if (base + turn(axis, 30.) * (tip - base)).distance(target) < tip.distance(target) {
        1.
    } else {
        -1.
    };
    for (i, angle) in [25., 40., 45.].into_iter().enumerate() {
        out.push((format!("thumb_{}_l", i + 1), turn(axis, sign * angle)));
    }
    out
}
/// # Errors
/// Rejects skeletons missing required joint locations.
pub fn commands(bones: &[Value]) -> Result<Vec<Value>> {
    let (mut j, mut tails) = (
        HashMap::<String, Vec3>::new(),
        HashMap::<String, Vec3>::new(),
    );
    for b in bones {
        let name = b["name"].as_str().ok_or("missing name")?;
        j.insert(name.into(), serde_json::from_value(b["position"].clone())?);
        tails.insert(name.into(), serde_json::from_value(b["tail"].clone())?);
    }
    let upper = (j["forearm_l"] - j["upper_arm_l"]).normalize();
    let fore = (j["hand_l"] - j["forearm_l"]).normalize();
    let drop = (-upper.y / upper.x.hypot(upper.y)).asin().to_degrees();
    let poses = [
        (
            "pose_shoulder_raise",
            vec![
                ("clavicle_l".into(), turn(Vec3::Z, drop / 3.)),
                ("upper_arm_l".into(), turn(Vec3::Z, drop * 2. / 3.)),
            ],
        ),
        (
            "pose_elbow_120",
            vec![("forearm_l".into(), turn(upper.cross(fore), 120.))],
        ),
        (
            "pose_forearm_twist_90",
            vec![
                ("hand_l".into(), turn(fore, 90.)),
                ("forearm_twist_l".into(), turn(fore, 45.)),
            ],
        ),
        (
            "pose_deep_squat",
            vec![
                ("spine".into(), turn(Vec3::X, 15.)),
                ("chest".into(), turn(Vec3::X, 10.)),
                ("thigh_l".into(), qeuler(Vec3::new(-120., 0., 12.))),
                ("shin_l".into(), turn(Vec3::X, 140.)),
                ("foot_l".into(), turn(Vec3::X, -20.)),
            ],
        ),
        ("pose_fist", fist(&j, &tails)),
    ];
    Ok(poses.into_iter().map(|(name,rot)|json!({"command":"set_clip","name":name,"duration":0,"tracks":tracks(rot)})).collect())
}
