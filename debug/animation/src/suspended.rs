use genos_scene::{
    suspended::{BoxCollider, Plane, Sphere, Suspended, Suspension},
    JointTransform, Vec3,
};

pub fn probe() {
    let setup = Suspension {
        anchor: Vec3::Y * 0.2,
        mount: Vec3::ZERO,
        length: 0.26,
        travel: Vec3::new(0.1, 0.1, 0.1),
        angle: 0.25,
        stiffness: 100.,
        damping: 16.,
        spheres: &[
            Sphere {
                center: Vec3::X * 0.2,
                radius: 0.025,
            },
            Sphere {
                center: Vec3::X * -0.2,
                radius: 0.025,
            },
        ],
        boxes: &[BoxCollider {
            min: Vec3::new(0.1, -0.2, -0.2),
            max: Vec3::new(0.3, 0.2, 0.),
        }],
        ground: Some(Plane {
            normal: Vec3::Y,
            offset: -0.08,
        }),
    };
    let target = JointTransform::IDENTITY;
    let mut prop = Suspended::new(target, Vec3::X * 3.);
    let mut peak = 0_f32;
    let mut stretch = 0_f32;
    for _ in 0..120 {
        prop.step(1. / 60., target, Vec3::Y * -9.81, &setup);
        peak = peak.max(prop.pose.translation.x);
        stretch = stretch.max((prop.pose.translation - setup.anchor).length() - setup.length);
    }
    let [right, left] =
        [0, 1].map(|i| prop.pose.translation + prop.pose.rotation.rotate(setup.spheres[i].center));
    println!(
        "peak_x_m {peak:.5} stretch_m {stretch:.5} speed_m_s {:.5} box_gap_m {:.5} floor_gap_m {:.5} tip_delta_z_m {:.5}",
        prop.velocity.length(), right.z - 0.025, right.y.min(left.y) + 0.055, right.z - left.z
    );
}
