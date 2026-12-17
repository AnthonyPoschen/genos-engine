//! A wheel station uses the authored hub, inner pivots and two spring seats.
//! All dimensions come from the loaded pose, independent of vehicle size.
use super::{Mat4, Part, RoadCar, Vec3, World};
use genos_load::GltfScene;

pub(super) struct Linkage {
    corner: usize,
    part: Part,
    motion: Motion,
}

#[derive(Clone, Copy)]
enum Motion {
    Lift(f32),
    Link { pivot: f32, span: f32 },
    Coil { top: f32, length: f32, ratio: f32 },
}

impl Motion {
    fn transform(self, travel: f32) -> Mat4 {
        let mut m = Mat4::IDENTITY;
        match self {
            Self::Lift(ratio) => m.cols[13] = travel * ratio,
            Self::Link { pivot, span } => {
                m.cols[1] = travel / span;
                m.cols[13] = -pivot * m.cols[1];
            }
            Self::Coil { top, length, ratio } => {
                let compression = travel * ratio / length;
                m.cols[5] -= compression;
                m.cols[13] = top * compression;
            }
        }
        m
    }
}

impl Linkage {
    pub(super) fn load(
        world: &mut World,
        body: &GltfScene,
    ) -> Result<(Vec<Part>, Vec<Self>), String> {
        let mut bindings = vec![None; body.instances.len()];
        for (corner, name) in ["fl", "fr", "rl", "rr"].into_iter().enumerate() {
            let prefix = format!("suspension.{name}.");
            if !body.instances.iter().any(|n| {
                n.node_name
                    .as_deref()
                    .is_some_and(|s| s.starts_with(&prefix))
            }) {
                continue;
            }
            let anchor = |kind: &str| {
                let key = format!("{prefix}{kind}");
                let mut found = body
                    .instances
                    .iter()
                    .enumerate()
                    .filter(|(_, n)| n.node_name.as_ref() == Some(&key));
                let (i, node) = found.next().ok_or_else(|| format!("missing {key}"))?;
                if found.next().is_some() {
                    return Err(format!("duplicate {key}"));
                }
                Ok((
                    i,
                    Mat4::from_cols(node.transform).transform_point(Vec3::ZERO),
                ))
            };
            let (hub, outer) = anchor("hub")?;
            let (arm, inner) = anchor("arm")?;
            let (shaft, stub) = anchor("shaft")?;
            let (coil, top) = anchor("coil")?;
            let (seat, bottom) = anchor("seat")?;
            let span = outer.x - inner.x;
            let length = top.y - bottom.y;
            let ratio = (bottom.x - inner.x) / span;
            if span.abs() < 0.001
                || (outer.x - stub.x).abs() < 0.001
                || length < 0.001
                || !(0.0..=1.0).contains(&ratio)
            {
                return Err(format!("invalid suspension pivots for {name}"));
            }
            for (i, motion) in [
                (hub, Motion::Lift(1.)),
                (
                    arm,
                    Motion::Link {
                        pivot: inner.x,
                        span,
                    },
                ),
                (
                    shaft,
                    Motion::Link {
                        pivot: stub.x,
                        span: outer.x - stub.x,
                    },
                ),
                (seat, Motion::Lift(ratio)),
                (
                    coil,
                    Motion::Coil {
                        top: top.y,
                        length,
                        ratio,
                    },
                ),
            ] {
                bindings[i] = Some((corner, motion));
            }
        }
        let mut chassis = Vec::new();
        let mut links = Vec::new();
        for (node, index) in world.add_gltf_instances(body, &Mat4::IDENTITY.cols, false) {
            let Some(part) = Part::get(world, index) else {
                continue;
            };
            if let Some((corner, motion)) = bindings[node] {
                links.push(Self {
                    corner,
                    part,
                    motion,
                });
            } else {
                chassis.push(part);
            }
        }
        Ok((chassis, links))
    }

    pub(super) fn place(&self, car: &RoadCar, world: &mut World) -> bool {
        let travel = car.suspension().map_or(0., |ride| ride.travel[self.corner]);
        let pose = Mat4::from_cols(car.body()) * self.motion.transform(travel);
        self.part.place(world, pose).is_some()
    }
}
