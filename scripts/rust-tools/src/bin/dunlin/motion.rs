use super::{
    math::{add, cross, dot, len, mix, mul, number, round, smooth, sub, unit, Point},
    rig::Bone,
};
use serde::Serialize;
use std::{collections::HashMap, f64::consts::TAU};

pub type Rotation = [f64; 4];
fn product([x, y, z, w]: Rotation, [rx, ry, rz, rw]: Rotation) -> Rotation {
    [
        w * rx + x * rw + y * rz - z * ry,
        w * ry + y * rw + z * rx - x * rz,
        w * rz + z * rw + x * ry - y * rx,
        w * rw - x * rx - y * ry - z * rz,
    ]
}
fn inverse([x, y, z, w]: Rotation) -> Rotation {
    [-x, -y, -z, w]
}
fn apply(q: Rotation, [x, y, z]: Point) -> Point {
    let [out_x, out_y, out_z, _] = product(product(q, [x, y, z, 0.]), inverse(q));
    [out_x, out_y, out_z]
}
fn axis_angle(axis: Point, degrees: f64) -> Rotation {
    let (sine, cosine) = (degrees.to_radians() * 0.5).sin_cos();
    let [x, y, z] = mul(axis, sine);
    [x, y, z, cosine]
}
pub fn turn([x, y, z]: Point) -> Rotation {
    let pitch = axis_angle([1., 0., 0.], x);
    let yaw = axis_angle([0., 1., 0.], y);
    product(axis_angle([0., 0., 1.], z), product(yaw, pitch))
}
fn euler([x, y, z, w]: Rotation) -> Point {
    [
        (2. * (w * x + y * z)).atan2(1. - 2. * (x * x + y * y)),
        (2. * (w * y - z * x)).clamp(-1., 1.).asin(),
        (2. * (w * z + x * y)).atan2(1. - 2. * (y * y + z * z)),
    ]
    .map(f64::to_degrees)
}
fn align(rest: Point, posed: Point) -> Rotation {
    let (from, to) = (unit(rest), unit(posed));
    let [x, y, z] = cross(from, to);
    let w = 1. + dot(from, to);
    let norm = (2. * w).sqrt();
    [x / norm, y / norm, z / norm, w / norm]
}

type Pose = HashMap<String, Point>;
const SIDES: [(&str, f64); 2] = [("l", 1.), ("r", -1.)];
const DIGITS: [&str; 4] = ["index", "middle", "ring", "pinky"];
fn stride(joints: &Pose, side: &str, sign: f64, phase: f64) -> (Point, f64, f64) {
    let ankle = joints[&format!("foot_{side}")];
    let ball = joints[&format!("toes_{side}")];
    let heel = [ankle[0], 0., -134.];
    let pitch = -13. * (1. - smooth(phase / 0.12)) + 38. * smooth((phase - 0.365) / 0.26)
        - 51. * smooth((phase - 0.625) / 0.325);
    let pivot = if pitch < 0. { heel } else { ball };
    let mut target = add(pivot, apply(turn([pitch, 0., 0.]), sub(ankle, pivot)));
    target[0] = sign * 78.;
    target[2] += 1280. * (0.25 - phase + smooth((phase - 0.60) / 0.40));
    target[1] += 83. * smooth((phase - 0.58) / 0.15) * (1. - smooth((phase - 0.73) / 0.27));
    (
        target,
        pitch,
        pitch.max(0.) * (1. - smooth((phase - 0.60) / 0.16)),
    )
}
fn legs(joints: &Pose, pose: &mut Pose, offset: Point, walk: Option<f64>) {
    let pelvis = turn(pose["pelvis"]);
    for (side, sign) in SIDES {
        let [thigh, shin, foot, toes] =
            ["thigh", "shin", "foot", "toes"].map(|n| format!("{n}_{side}"));
        let upper_rest = sub(joints[&shin], joints[&thigh]);
        let lower_rest = sub(joints[&foot], joints[&shin]);
        let hip = add(
            add(joints["pelvis"], offset),
            apply(pelvis, sub(joints[&thigh], joints["pelvis"])),
        );
        let (ankle, pitch, bend) = walk.map_or((joints[&foot], 0., 0.), |p| {
            stride(joints, side, sign, phase(p, sign))
        });
        let delta = sub(ankle, hip);
        let dist = len(delta);
        let along =
            (dot(upper_rest, upper_rest) - dot(lower_rest, lower_rest) + dist * dist) / (2. * dist);
        let axis = unit(delta);
        let guide = [sign * 0.13, 0., 1.];
        let direction = unit(sub(guide, mul(axis, dot(guide, axis))));
        let knee = add(
            mul(axis, along),
            mul(
                direction,
                (dot(upper_rest, upper_rest) - along * along).max(0.).sqrt(),
            ),
        );
        let upper = align(upper_rest, knee);
        let lower = align(lower_rest, sub(delta, knee));
        pose.insert(thigh, euler(product(inverse(pelvis), upper)));
        pose.insert(shin, euler(product(inverse(upper), lower)));
        pose.insert(foot, euler(product(inverse(lower), turn([pitch, 0., 0.]))));
        pose.insert(toes, [-bend, 0., 0.]);
    }
}
fn forearm(joints: &Pose, pose: &mut Pose, side: &str, roll: f64, wrist: Point) {
    let hand = format!("hand_{side}");
    let axis = unit(sub(joints[&hand], joints[&format!("forearm_{side}")]));
    pose.insert(
        format!("forearm_twist_{side}"),
        euler(axis_angle(axis, roll * 0.55)),
    );
    pose.insert(hand, euler(product(axis_angle(axis, roll), turn(wrist))));
}
fn fingers(pose: &mut Pose, side: &str, digit: &str, spread: f64, curl: Point) {
    for (i, angle) in curl.into_iter().enumerate() {
        pose.insert(
            format!("{digit}_{}_{side}", i + 1),
            [
                if i == 0 { spread } else { 0. },
                0.,
                if side == "l" { angle } else { -angle },
            ],
        );
    }
}
fn relaxed(pose: &mut Pose, side: &str, sign: f64, t: f64, amount: f64) {
    for (k, digit) in DIGITS.iter().enumerate() {
        let i = number(k);
        let curl = amount * (t - 0.33 * i).sin();
        fingers(
            pose,
            side,
            digit,
            0.55 * (i - 1.),
            [2.8 - i + curl, 2. - i + 1.6 * curl, 0.6 * curl],
        );
    }
    for k in 1..=3 {
        let i = f64::from(k);
        pose.insert(
            format!("thumb_{k}_{side}"),
            [
                amount * (t - 0.3 * i).cos(),
                0.,
                -sign * amount * (t - 0.28 * i).sin(),
            ],
        );
    }
}
fn phase(p: f64, sign: f64) -> f64 {
    (p + if sign > 0. { 0. } else { 0.5 }) % 1.
}
fn walk(joints: &Pose, p: f64) -> (Pose, Point) {
    let t = TAU * p;
    let offset = [
        26. * (t + 0.13).sin(),
        -36. - 17. * (2. * t - 0.62).cos(),
        0.,
    ];
    let yaw = 6.2 * (t - 0.11).cos();
    let roll = 2.65 * (t + 0.04).sin();
    let mut pose = Pose::from([
        ("pelvis".into(), [0., -yaw, roll]),
        ("spine_1".into(), [1.3, 0.55 * yaw, -0.6 * roll]),
        ("spine_2".into(), [1., 0.7 * yaw, -0.4 * roll]),
        ("chest".into(), [0.7, 0.6 * yaw, -0.32 * roll]),
        ("neck_1".into(), [-0.55, -0.23 * yaw, 0.14 * roll]),
        ("neck_2".into(), [-0.55, -0.26 * yaw, 0.1 * roll]),
        (
            "head".into(),
            [-1.6 + 0.55 * (2. * t - 0.6).sin(), -0.32 * yaw, 0.08 * roll],
        ),
    ]);
    for (side, s) in SIDES {
        let a = TAU * phase(p, s);
        let swing = (a - 0.18).cos();
        pose.insert(format!("clavicle_{side}"), [0., s * 2.4 * swing, -s * 1.8]);
        pose.insert(
            format!("upper_arm_{side}"),
            [
                6. + 17. * swing,
                -s * 4.3,
                s * (5.6 + 2.8 * a.sin().powi(2)),
            ],
        );
        pose.insert(
            format!("forearm_{side}"),
            [-5. + 4.8 * (a - 0.58).cos(), s * 1.4, 0.],
        );
        forearm(
            joints,
            &mut pose,
            side,
            s * (7. + 4. * (a - 0.47).sin()),
            [-1. + 4. * (a - 0.76).cos(), 0., -s * 4.],
        );
        relaxed(&mut pose, side, s, a - 1.1, 2.4);
    }
    legs(joints, &mut pose, offset, Some(p));
    (pose, offset)
}
fn rest(joints: &Pose, p: f64) -> (Pose, Point) {
    let t = TAU * p;
    let breath = (t - 0.25).sin() + 0.14 * (2. * t + 0.1).sin();
    let shift = (t + 0.75).sin();
    let offset = [22. * shift, -6.5 + 1.7 * breath, 1.9 * (t - 0.5).sin()];
    let look = 10. * (smooth((p - 0.19) / 0.19) - smooth((p - 0.57) / 0.23));
    let mut pose = Pose::from([
        ("pelvis".into(), [0., 0.7 * shift, -1.35 * shift]),
        ("spine_1".into(), [-0.25 * breath, 0.4 * look, 0.8 * shift]),
        ("spine_2".into(), [-0.35 * breath, 0.08 * look, 0.6 * shift]),
        ("chest".into(), [-0.45 * breath, -0.12 * look, 0.5 * shift]),
        ("neck_1".into(), [0.4 * breath, 0.21 * look, -0.3 * shift]),
        ("neck_2".into(), [0.35 * breath, 0.22 * look, -0.3 * shift]),
        (
            "head".into(),
            [
                0.34 * breath + 1.5 * (t - 0.45).cos(),
                0.57 * look,
                0.9 * t.cos(),
            ],
        ),
    ]);
    for (side, s) in SIDES {
        pose.insert(
            format!("clavicle_{side}"),
            [0., 0., s * (-1. + 0.85 * breath)],
        );
        pose.insert(
            format!("upper_arm_{side}"),
            [2. + 1.4 * (t + s).sin(), -3. * s, s * (4.6 - 0.6 * breath)],
        );
        pose.insert(format!("forearm_{side}"), [-2.4 + (t - s).cos(), s, 0.]);
        forearm(
            joints,
            &mut pose,
            side,
            s * (7. + 1.7 * shift),
            [1.4 * (t + 0.5).cos(), 0., -s * 5.],
        );
        relaxed(&mut pose, side, s, t + s, 1.25);
    }
    legs(joints, &mut pose, offset, None);
    (pose, offset)
}
fn precision(joints: &Pose, p: f64) -> (Pose, Point) {
    let (mut pose, offset) = rest(joints, p);
    let lift = smooth((p - 0.04) / 0.22) - smooth((p - 0.75) / 0.22);
    let glance = smooth((p - 0.055) / 0.24) - smooth((p - 0.695) / 0.2);
    for (name, goal) in [
        ("spine_1", [0.6, -1., 0.]),
        ("spine_2", [0.6, -2., 0.]),
        ("chest", [0.4, -3., 0.]),
        ("neck_1", [3., -2., 0.]),
        ("neck_2", [4., -3., 0.]),
        ("head", [7., -5., -3.]),
    ] {
        pose.insert(name.into(), mix(pose[name], goal, glance));
    }
    pose.insert("clavicle_r".into(), [0., 5. * lift, 1. - 5. * lift]);
    pose.insert(
        "upper_arm_r".into(),
        [2. - 25. * lift, 3. + 21. * lift, -4. - 5. * lift],
    );
    pose.insert("forearm_r".into(), [-2. - 105. * lift, -1., 0.]);
    forearm(
        joints,
        &mut pose,
        "r",
        -7. + 44. * lift,
        [-22. * lift, 0., 5. + 4. * lift],
    );
    let pinch = smooth((p - 0.31) / 0.13) - smooth((p - 0.57) / 0.115);
    for (k, digit) in DIGITS.iter().enumerate() {
        let i = number(k);
        let open = smooth((p - 0.13 - 0.019 * i) / 0.14) - smooth((p - 0.72 - 0.017 * i) / 0.13);
        let (curl, spread) = if k == 0 {
            (
                sub(mul([6., 25., 17.], open), mul([16.61, 42., 27.], pinch)),
                -4. * open,
            )
        } else {
            let settle =
                smooth((p - 0.33 - 0.04 * i) / 0.15) - smooth((p - 0.58 - 0.02 * i) / 0.12);
            (
                sub(
                    mul([6., 27., 16.], open),
                    mul([1.5 * i, 3. * i, 1.4 * i], settle),
                ),
                open * (i - 1.2) * 2.4,
            )
        };
        fingers(&mut pose, "r", digit, spread, curl);
    }
    pose.insert(
        "thumb_1_r".into(),
        [-6. * lift + 16. * pinch, 0., 9. * lift - 5. * pinch],
    );
    pose.insert("thumb_2_r".into(), [0., 0., -3. * lift + 4. * pinch]);
    pose.insert("thumb_3_r".into(), [0., 0., -20. * pinch]);
    (pose, offset)
}
fn count(joints: &Pose, p: f64) -> (Pose, Point) {
    let (mut pose, offset) = rest(joints, p);
    let lift = smooth((p - 0.03) / 0.193) - smooth((p - 0.782) / 0.195);
    let tilt = (TAU * (p - 0.21)).sin() * lift;
    pose.insert("clavicle_l".into(), [0., -4. * lift, -1. + 3. * lift]);
    pose.insert(
        "upper_arm_l".into(),
        [
            2. - 17. * lift,
            -3. - 10. * lift,
            4. + 14. * lift + 1.8 * tilt,
        ],
    );
    pose.insert("forearm_l".into(), [-2. - 113. * lift, 1., -3. * lift]);
    forearm(
        joints,
        &mut pose,
        "l",
        7. + 73. * lift + 5. * tilt,
        [-4. * lift, 0., -5. + 42. * lift + 3. * tilt],
    );
    for (k, digit) in DIGITS.iter().enumerate() {
        let i = number(k);
        let open =
            smooth((p - 0.109 * i - 0.158) / 0.071) - smooth((p - 0.777 - 0.016 * i) / 0.092);
        fingers(
            &mut pose,
            "l",
            digit,
            (i - 1.4) * 3.35 * open,
            add(mul([-39., -14., -13.], lift), mul([44., 41., 29.], open)),
        );
    }
    let thumb = smooth((p - 0.599) / 0.091) - smooth((p - 0.791) / 0.104);
    pose.insert(
        "thumb_1_l".into(),
        [12. * lift - 24. * thumb, 0., 6. * lift - 14. * thumb],
    );
    pose.insert("thumb_2_l".into(), [0., 0., 3. * lift - 7. * thumb]);
    pose.insert("thumb_3_l".into(), [0., 0., 6. * lift - 7. * thumb]);
    (pose, offset)
}

#[derive(Serialize)]
pub struct Key {
    pub time: f64,
    pub rotation: Point,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub offset: Option<Point>,
}
#[derive(Serialize)]
pub struct Track {
    pub bone: String,
    pub keys: Vec<Key>,
}
#[derive(Serialize)]
pub struct Clip {
    pub name: String,
    pub duration: f64,
    pub tracks: Vec<Track>,
}
type Action = fn(&Pose, f64) -> (Pose, Point);
pub fn animate(bones: &[Bone]) -> Vec<Clip> {
    let joints: Pose = bones
        .iter()
        .map(|b| (b.name.clone(), mul(b.position, 1000.)))
        .collect();
    let mut clips = Vec::new();
    let actions: [(&str, f64, i32, Action); 4] = [
        ("idle", 4.8, 72, rest),
        ("walk_f", 1.08, 64, walk),
        ("precision", 4., 96, precision),
        ("count", 5., 120, count),
    ];
    for (name, duration, frames, action) in actions {
        let mut tracks: Vec<_> = bones
            .iter()
            .filter(|b| b.name != "root")
            .map(|b| Track {
                bone: b.name.clone(),
                keys: Vec::new(),
            })
            .collect();
        for i in 0..=frames {
            let phase = f64::from(i) / f64::from(frames);
            let (pose, offset) = action(&joints, phase);
            for track in &mut tracks {
                if let Some(angles) = pose.get(&track.bone) {
                    track.keys.push(Key {
                        time: round(duration * phase, 1e7),
                        rotation: angles.map(|v| round(v, 1e5)),
                        offset: (track.bone == "pelvis")
                            .then(|| offset.map(|v| round(v / 1000., 1e8))),
                    });
                }
            }
        }
        tracks.retain(|t| !t.keys.is_empty());
        clips.push(Clip {
            name: name.into(),
            duration,
            tracks,
        });
    }
    clips
}
