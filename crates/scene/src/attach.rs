//! A rigid mesh held on a joint by sockets (animation plan stage 5).
//!
//! A weapon is its own mesh document. Its `grip_r` socket is a frame in its
//! own space; the character's `weapon` socket is a frame in the character's
//! rest pose, on a joint. The weapon is placed so its grip frame lands on the
//! character's socket frame, and then it moves with that joint. The same
//! [`Attachment`] places the weapon for drawing (the viewer skins its
//! vertices rigidly to the joint) and for a game (the host reads
//! [`Attachment::world`] after the animator's tick), and maps the weapon's
//! other sockets (`foregrip_l`) to IK targets on the joint.

use genos_math::{Quat, Vec3};

use crate::ik::{conj, mul};

/// A rigid frame: a rotation, then a translation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    pub rotation: Quat,
    pub translation: Vec3,
}

impl Frame {
    pub const IDENTITY: Frame = Frame { rotation: Quat::IDENTITY, translation: Vec3::ZERO };

    #[must_use]
    pub fn new(rotation: Quat, translation: Vec3) -> Frame {
        Frame { rotation: rotation.normalize(), translation }
    }

    /// `p` in this frame's space, moved to the space the frame is in.
    #[must_use]
    pub fn point(self, p: Vec3) -> Vec3 {
        self.translation + self.rotation.rotate(p)
    }

    /// This frame applied after `inner`.
    #[must_use]
    pub fn then(self, inner: Frame) -> Frame {
        Frame { rotation: mul(self.rotation, inner.rotation).normalize(), translation: self.point(inner.translation) }
    }

    #[must_use]
    pub fn inverse(self) -> Frame {
        let back = conj(self.rotation);
        Frame { rotation: back, translation: back.rotate(self.translation) * -1.0 }
    }
}

/// A mesh held on a joint: where the mesh's own frame sits in the joint's frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Attachment {
    pub joint: usize,
    pub local: Frame,
}

impl Attachment {
    /// Hold a mesh on `joint` so its `grip` socket (a frame in the mesh's own
    /// space) lands on `socket` (a frame in the character's rest pose).
    /// `joint_rest` is the joint's frame in the rest pose: for a mesh
    /// document's rig, no rotation at the bone's head.
    #[must_use]
    pub fn new(joint: usize, joint_rest: Frame, socket: Frame, grip: Frame) -> Attachment {
        Attachment { joint, local: joint_rest.inverse().then(socket.then(grip.inverse())) }
    }

    /// The mesh's frame in the character's rest pose.
    #[must_use]
    pub fn rest(&self, joint_rest: Frame) -> Frame {
        joint_rest.then(self.local)
    }

    /// The mesh's frame in model space, from each joint's model-space
    /// rotation and position ([`crate::ik::world`]). `None` when the joint is
    /// not in `frames`.
    #[must_use]
    pub fn world(&self, frames: &[(Quat, Vec3)]) -> Option<Frame> {
        let (rotation, translation) = frames.get(self.joint).copied()?;
        Some(Frame { rotation, translation }.then(self.local))
    }

    /// A point of the mesh (its own space) as an offset in the joint's frame:
    /// what [`crate::animator::Animator::set_socket`] takes for an IK target.
    #[must_use]
    pub fn offset_of(&self, p: Vec3) -> Vec3 {
        self.local.point(p)
    }
}
