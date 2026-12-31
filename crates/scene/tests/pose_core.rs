#![cfg_attr(
    test,
    expect(clippy::unwrap_used, reason = "a test aborts when a fixture fails")
)]

//! Oracles for the CPU pose core: analytic skin matrices, blend endpoints,
//! determinism, and a glTF-shaped skin. No device.

use genos_load::{load_gltf, Channel, ChannelPath, Clip, Interpolation, LoadError, MemorySource};
use genos_math::{Mat4, Quat, Vec3};
use genos_scene::{
    blend_additive, blend_override, pose_probe_text, JointIndex, LayerMode, LayerSample,
    JointTransform, PoseBuffers, Skeleton, SkeletonError, SkeletonJoint, JOINT_BYTES,
};

fn no_files(_: &str) -> Result<Vec<u8>, LoadError> {
    Err(LoadError::Unrecognized)
}

fn joint(
    name: &str,
    parent: Option<JointIndex>,
    rest: Vec3,
    inverse: Vec3,
    ancestor_y: f32,
) -> SkeletonJoint {
    SkeletonJoint {
        name: name.into(),
        parent,
        inverse_bind: Mat4::from_translation(inverse),
        rest: JointTransform {
            translation: rest,
            ..JointTransform::IDENTITY
        },
        ancestor: Mat4::from_translation(Vec3::new(0.0, ancestor_y, 0.0)),
    }
}

fn skeleton(joints: Vec<SkeletonJoint>) -> Skeleton {
    Skeleton::try_from_joints(joints).unwrap()
}

/// Root, then a child whose ancestor and rest put the joint at `bind_y`.
fn arm(bind_y: f32, ancestor_y: f32) -> Skeleton {
    let rest_y = bind_y - ancestor_y;
    skeleton(vec![
        joint("root", None, Vec3::ZERO, Vec3::ZERO, 0.0),
        joint(
            "child",
            Some(JointIndex::new(0)),
            Vec3::new(0.0, rest_y, 0.0),
            Vec3::new(0.0, -bind_y, 0.0),
            ancestor_y,
        ),
    ])
}

fn turn_clip(radians: f32) -> Clip {
    let turn = Quat::from_axis_angle(Vec3::Z, radians);
    Clip {
        name: "turn".into(),
        duration: 1.0,
        skin: 0,
        animation: 0,
        channels: vec![Channel {
            joint: 0,
            path: ChannelPath::Rotation,
            interpolation: Interpolation::Linear,
            times: vec![0.0, 1.0],
            values: vec![0.0, 0.0, 0.0, 1.0, turn.x, turn.y, turn.z, turn.w],
        }],
    }
}

fn close(got: f32, expect: f64) {
    let delta = f64::from(got) - expect;
    assert!(delta.abs() < 1.0e-5, "{got} vs {expect}");
}

#[test]
fn a_parent_after_its_child_is_rejected() {
    let err = Skeleton::try_from_joints(vec![
        joint(
            "child",
            Some(JointIndex::new(1)),
            Vec3::ZERO,
            Vec3::ZERO,
            0.0,
        ),
        joint("root", None, Vec3::ZERO, Vec3::ZERO, 0.0),
    ])
    .unwrap_err();
    assert!(matches!(
        err,
        SkeletonError::ParentNotBeforeChild {
            joint: 0,
            parent: 1
        }
    ));
    assert!(err.to_string().contains("not before the child"));
}

#[test]
fn the_rest_palette_is_identity_including_the_ancestor() {
    let skeleton = arm(6.0, 5.0);
    let mut buffers = PoseBuffers::bind(skeleton.len());
    assert!(buffers.write_rest(&skeleton));
    assert!(buffers.write_palette(&skeleton));
    let point = Vec3::new(0.0, 6.0, 0.0);
    for matrix in buffers.palette() {
        let moved = matrix.transform_point(point);
        close(moved.x, 0.0);
        close(moved.y, 6.0);
        close(moved.z, 0.0);
    }
    assert_eq!(
        u64::try_from(std::mem::size_of::<genos_scene::SkinMatrix>()).unwrap_or(0),
        JOINT_BYTES
    );
}

#[test]
fn a_quarter_turn_matches_the_analytic_child() {
    let skeleton = arm(6.0, 5.0);
    let mut buffers = PoseBuffers::bind(skeleton.len());
    let reserved = buffers.reserved();
    assert!(buffers.sample(&skeleton, &turn_clip(std::f32::consts::FRAC_PI_2), 0.5));
    let rotation = buffers.pose()[0].rotation;
    let half = std::f64::consts::FRAC_PI_8;
    close(rotation.x, 0.0);
    close(rotation.y, 0.0);
    close(rotation.z, half.sin());
    close(rotation.w, half.cos());
    assert!(buffers.write_palette(&skeleton));
    let moved = buffers.palette()[1].transform_point(Vec3::new(0.0, 6.0, 0.0));
    let theta = std::f64::consts::FRAC_PI_4;
    close(moved.x, -6.0 * theta.sin());
    close(moved.y, 6.0 * theta.cos());
    close(moved.z, 0.0);
    assert_eq!(buffers.reserved(), reserved);
    assert_eq!(buffers.slots(), 2);
}

#[test]
fn a_negative_key_takes_the_short_arc() {
    let skeleton = arm(1.0, 0.0);
    let turn = Quat::from_axis_angle(Vec3::Z, std::f32::consts::FRAC_PI_2);
    let clip = Clip {
        name: "flip".into(),
        duration: 1.0,
        skin: 0,
        animation: 0,
        channels: vec![Channel {
            joint: 0,
            path: ChannelPath::Rotation,
            interpolation: Interpolation::Linear,
            times: vec![0.0, 1.0],
            values: vec![0.0, 0.0, 0.0, 1.0, -turn.x, -turn.y, -turn.z, -turn.w],
        }],
    };
    let mut buffers = PoseBuffers::bind(skeleton.len());
    assert!(buffers.sample(&skeleton, &clip, 0.5));
    let rotation = buffers.pose()[0].rotation;
    let half = std::f64::consts::FRAC_PI_8;
    close(rotation.z, half.sin());
    close(rotation.w, half.cos());
    assert!(rotation.w > 0.9);
}

#[test]
fn blend_endpoints_are_exact_and_the_mask_holds_a_joint() {
    let base = [
        JointTransform {
            translation: Vec3::new(0.0, 0.0, 0.0),
            ..JointTransform::IDENTITY
        },
        JointTransform {
            translation: Vec3::new(1.0, 0.0, 0.0),
            ..JointTransform::IDENTITY
        },
    ];
    let over = [
        JointTransform {
            translation: Vec3::new(4.0, 0.0, 0.0),
            rotation: Quat::new(0.0, 0.0, 0.0, -1.0),
            ..JointTransform::IDENTITY
        },
        JointTransform {
            translation: Vec3::new(8.0, 0.0, 0.0),
            ..JointTransform::IDENTITY
        },
    ];
    let mut dest = [JointTransform::IDENTITY; 2];
    assert!(blend_override(&base, &over, 0.0, &[], &mut dest));
    assert_eq!(dest[0].translation.x, 0.0);
    assert_eq!(dest[1].translation.x, 1.0);
    assert!(blend_override(&base, &over, 1.0, &[], &mut dest));
    assert_eq!(dest[0].translation.x, 4.0);
    assert_eq!(dest[0].rotation, Quat::new(0.0, 0.0, 0.0, -1.0));
    assert!(blend_override(&base, &over, 0.5, &[], &mut dest));
    assert_eq!(dest[0].translation.x, 2.0);
    assert_eq!(dest[1].translation.x, 4.5);

    let mut pose = base;
    assert!(blend_additive(&pose, &over, 0.0, &[], &mut dest));
    assert_eq!(dest[0], base[0]);
    assert!(blend_additive(&base, &over, 1.0, &[], &mut dest));
    assert_eq!(dest[1].translation.x, 9.0);
    assert_eq!(dest[0].rotation, over[0].rotation);

    let mask = [0.0, 1.0];
    assert!(!apply_bad_mask(&mut pose));
    assert_eq!(pose[0].translation.x, 0.0);
    let layers = [LayerSample {
        mode: LayerMode::Override,
        weight: 1.0,
        mask: &mask,
        pose: &over,
    }];
    assert!(genos_scene::apply_layers(&mut pose, &layers));
    assert_eq!(pose[0].translation.x, 0.0);
    assert_eq!(pose[1].translation.x, 8.0);

    let delta = [JointTransform {
        translation: Vec3::new(0.0, 2.0, 0.0),
        ..JointTransform::IDENTITY
    }];
    let mut one = [pose[0]];
    let additive = [LayerSample {
        mode: LayerMode::Additive,
        weight: 1.0,
        mask: &[],
        pose: &delta,
    }];
    assert!(genos_scene::apply_layers(&mut one, &additive));
    assert_eq!(one[0].translation.y, 2.0);
    assert_eq!(one[0].translation.x, 0.0);
}

fn apply_bad_mask(pose: &mut [JointTransform]) -> bool {
    let other = [JointTransform::IDENTITY; 2];
    let mask = [1.0];
    genos_scene::apply_layers(
        pose,
        &[LayerSample {
            mode: LayerMode::Override,
            weight: 1.0,
            mask: &mask,
            pose: &other,
        }],
    )
}

#[test]
fn a_non_finite_weight_keeps_the_base_and_two_runs_match() {
    let skeleton = arm(1.0, 0.0);
    let clip = turn_clip(std::f32::consts::FRAC_PI_2);
    let mut first = PoseBuffers::bind(2);
    let mut second = PoseBuffers::bind(2);
    assert!(first.sample(&skeleton, &clip, 0.5));
    assert!(second.sample(&skeleton, &clip, 0.5));
    assert!(first.write_palette(&skeleton));
    assert!(second.write_palette(&skeleton));
    assert_eq!(first.pose(), second.pose());
    assert_eq!(first.palette(), second.palette());

    let base = [JointTransform::IDENTITY; 1];
    let over = [JointTransform {
        translation: Vec3::X,
        ..JointTransform::IDENTITY
    }];
    let mut dest = [JointTransform::IDENTITY; 1];
    assert!(blend_override(&base, &over, f32::NAN, &[], &mut dest));
    assert_eq!(dest[0].translation.x, 0.0);
    assert!(!first.sample(&skeleton, &clip, f32::NAN));
    assert_eq!(first.pose(), second.pose());
}

#[test]
fn a_step_channel_holds_the_left_key() {
    let skeleton = arm(1.0, 0.0);
    let clip = Clip {
        name: "hold".into(),
        duration: 1.0,
        skin: 0,
        animation: 0,
        channels: vec![Channel {
            joint: 1,
            path: ChannelPath::Translation,
            interpolation: Interpolation::Step,
            times: vec![0.0, 1.0],
            values: vec![0.0, 1.0, 0.0, 0.0, 4.0, 0.0],
        }],
    };
    let mut buffers = PoseBuffers::bind(2);
    assert!(buffers.sample(&skeleton, &clip, 0.999));
    assert_eq!(buffers.pose()[1].translation.y, 1.0);
    assert!(buffers.sample(&skeleton, &clip, 1.0));
    assert_eq!(buffers.pose()[1].translation.y, 4.0);
}

#[test]
fn a_gltf_chain_samples_the_linear_midpoint() {
    let scene = load_gltf(&MemorySource::new(&skinned_glb()), &no_files).unwrap();
    let skin = scene.skins.first().unwrap();
    let skeleton = Skeleton::from_skin(skin).unwrap();
    assert_eq!(skeleton.len(), 2);
    assert_eq!(skeleton.get(JointIndex::new(0)).unwrap().parent, None);
    assert_eq!(
        skeleton.get(JointIndex::new(1)).unwrap().parent,
        Some(JointIndex::new(0))
    );
    assert_eq!(skeleton.joints()[1].name, "knee");
    let clip = scene.clips.iter().find(|clip| clip.name == "move").unwrap();
    let mut buffers = PoseBuffers::bind(skeleton.len());
    assert!(buffers.sample(&skeleton, clip, 0.5));
    assert_eq!(buffers.pose()[0].translation.x, 1.0);
    assert_eq!(buffers.pose()[0].translation.y, 1.0);
    assert_eq!(buffers.pose()[0].translation.z, 0.0);
    assert_eq!(buffers.pose()[1].translation.y, -0.5);
}

#[test]
fn the_pose_probe_names_the_failure_and_the_rest_check() {
    let text = pose_probe_text();
    assert!(text.contains("rest_identity=1"));
    assert!(text.contains("rejected_parent_after_child=1"));
    assert!(text.contains("pose_rejection=root exceeds its box by 15.000 degrees"));
    assert!(text.contains("clamped_pose_valid=1"));
    assert!(text.contains("grew=0"));
    assert!(text.contains("palette_bytes=48"));
    assert!(text.contains("joints=2"));
}

struct Bin(Vec<u8>);

impl Bin {
    fn align(&mut self) {
        while !self.0.len().is_multiple_of(4) {
            self.0.push(0);
        }
    }

    fn f32s(&mut self, values: &[f32]) -> usize {
        self.align();
        let offset = self.0.len();
        for value in values {
            self.0.extend(value.to_le_bytes());
        }
        offset
    }
}

fn glb(json: &str, bin: &[u8]) -> Vec<u8> {
    let mut json = json.as_bytes().to_vec();
    while !json.len().is_multiple_of(4) {
        json.push(b' ');
    }
    let mut bin = bin.to_vec();
    while !bin.len().is_multiple_of(4) {
        bin.push(0);
    }
    let total = 12 + 8 + json.len() + 8 + bin.len();
    let total = u32::try_from(total).unwrap();
    let mut out = Vec::new();
    out.extend(0x4654_6C67u32.to_le_bytes());
    out.extend(2u32.to_le_bytes());
    out.extend(total.to_le_bytes());
    out.extend(u32::try_from(json.len()).unwrap().to_le_bytes());
    out.extend(0x4E4F_534Au32.to_le_bytes());
    out.extend(json);
    out.extend(u32::try_from(bin.len()).unwrap().to_le_bytes());
    out.extend(0x004E_4942u32.to_le_bytes());
    out.extend(bin);
    out
}

fn skinned_glb() -> Vec<u8> {
    let mut bin = Bin(Vec::new());
    let inverse = bin.f32s(&[
        1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 0.0,
        0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.5, 0.0, 1.0,
    ]);
    let times = bin.f32s(&[0.0, 1.0]);
    let values = bin.f32s(&[0.0, 1.0, 0.0, 2.0, 1.0, 0.0]);
    let byte_length = bin.0.len();
    let json = format!(
        r#"{{
            "asset": {{"version": "2.0"}},
            "scene": 0,
            "scenes": [{{"nodes": [0]}}],
            "nodes": [
                {{"name": "hips", "translation": [0, 1, 0], "children": [1]}},
                {{"name": "knee", "translation": [0, -0.5, 0]}}
            ],
            "skins": [{{"name": "body", "joints": [0, 1], "inverseBindMatrices": 0}}],
            "animations": [{{
                "name": "move",
                "samplers": [{{"input": 1, "output": 2, "interpolation": "LINEAR"}}],
                "channels": [{{"sampler": 0, "target": {{"node": 0, "path": "translation"}}}}]
            }}],
            "buffers": [{{"byteLength": {byte_length}}}],
            "bufferViews": [{{"buffer": 0, "byteOffset": 0, "byteLength": {byte_length}}}],
            "accessors": [
                {{"bufferView": 0, "byteOffset": {inverse}, "componentType": 5126, "count": 2, "type": "MAT4"}},
                {{"bufferView": 0, "byteOffset": {times}, "componentType": 5126, "count": 2, "type": "SCALAR"}},
                {{"bufferView": 0, "byteOffset": {values}, "componentType": 5126, "count": 2, "type": "VEC3"}}
            ]
        }}"#
    );
    glb(&json, &bin.0)
}
