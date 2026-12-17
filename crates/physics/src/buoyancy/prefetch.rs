//! A live renderer lends its water worker to worlds using the same regions.
//! Predict only the queries whose inputs are known after contact. Forces still
//! use the body's actual velocity and the solver's dt at the start of the step.

use super::{FloatBox, Immersion};
use crate::water::{Water, WaterSample};
use crate::{WidePos, World};
use genos_math::{f32_from_f64, Quat, Vec3};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread::Thread;

#[derive(Clone, Copy, PartialEq)]
struct BoxPose {
    position: Vec3,
    orientation: Quat,
    volume: FloatBox,
}

struct Request {
    water: Water,
    seconds: f32,
    origin: WidePos,
    poses: Vec<BoxPose>,
}

pub(crate) type Samples = [Option<WaterSample>; 16];

pub(crate) struct Batch {
    request: Request,
    samples: Vec<Samples>,
}

#[derive(Default)]
pub(crate) struct Queue {
    owner: OnceLock<Thread>,
    pending: Mutex<Option<Request>>,
    ready: Mutex<Option<Batch>>,
    completed: AtomicU64,
    used: AtomicU64,
}

impl Queue {
    pub(crate) fn bind(self: &Arc<Self>, water: &Water, thread: &Thread) {
        self.owner.get_or_init(|| thread.clone());
        water.bind(self);
    }

    pub(crate) fn counts(&self) -> (u64, u64) {
        (
            self.completed.load(Ordering::Acquire),
            self.used.load(Ordering::Relaxed),
        )
    }

    pub(crate) fn process(&self) {
        let Some(request) = self.pending.lock().ok().and_then(|mut q| q.take()) else {
            return;
        };
        let samples = request
            .poses
            .iter()
            .map(|pose| {
                std::array::from_fn(|node| {
                    let mid = Immersion::offset(pose.orientation, pose.volume, node);
                    let point = Immersion::point(request.origin, pose.position, mid);
                    request.water.sample(point, request.seconds)
                })
            })
            .collect();
        if let Ok(mut ready) = self.ready.lock() {
            *ready = Some(Batch { request, samples });
            drop(ready);
            self.completed.fetch_add(1, Ordering::Release);
        }
    }
}

fn poses(world: &World) -> impl Iterator<Item = BoxPose> + '_ {
    world.buoyancy.iter().flat_map(|floater| {
        let body = world.bodies.get(floater.body);
        floater.volumes.iter().filter_map(move |&volume| {
            body.map(|b| BoxPose {
                position: b.position,
                orientation: b.orientation,
                volume,
            })
        })
    })
}

pub(crate) fn submit(world: &World) {
    let Some(queue) = world.water.queue() else {
        return;
    };
    let Some(worker) = queue.owner.get() else {
        return;
    };
    let request = Request {
        water: world.water.clone(),
        seconds: f32_from_f64(world.water_seconds),
        origin: world.origin,
        poses: poses(world).collect(),
    };
    let Ok(mut slot) = queue.pending.try_lock() else {
        return;
    };
    *slot = Some(request);
    drop(slot);
    worker.unpark();
}

impl Batch {
    pub(crate) fn take(world: &World, seconds: f32) -> Option<Self> {
        let queue = world.water.queue()?;
        let batch = queue.ready.try_lock().ok()?.take()?;
        let request = &batch.request;
        if world.buoyancy.iter().any(|f| f.body >= world.bodies.len())
            || request.seconds.to_bits() != seconds.to_bits()
            || request.origin != world.origin
            || !request.water.shares_columns(&world.water)
            || request.water != world.water
            || !poses(world).eq(request.poses.iter().copied())
        {
            return None;
        }
        queue.used.fetch_add(1, Ordering::Relaxed);
        Some(batch)
    }

    pub(crate) fn samples(&self, index: usize) -> &Samples {
        &self.samples[index]
    }
}
