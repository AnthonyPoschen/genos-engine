use super::{setting, LiveScene, Preview, Value};
use genos_json::{encode, int, object};
use std::collections::VecDeque;

pub(super) struct Replay {
    pub(super) ticks_per_frame: u32,
    segments: VecDeque<Segment>,
    tick: u32,
}

struct Segment {
    ticks: u32,
    throttle: f32,
    steer: f32,
    brake: f32,
}

pub(super) fn parse(command: &Value, active: bool) -> Result<Option<Replay>, String> {
    let ticks_per_frame = command
        .get("replay_ticks_per_frame")
        .map_or(Ok(0), |value| {
            value
                .as_u64()
                .and_then(|n| u32::try_from(n).ok())
                .ok_or("replay_ticks_per_frame requires a non-negative integer")
        })?;
    if ticks_per_frame > 0 && (active || command.get("replay").is_none()) {
        return Err("replay_ticks_per_frame requires a parked vehicle with a replay".into());
    }
    let Some(replay) = command.get("replay") else {
        return Ok(None);
    };
    let segments = replay.as_array().ok_or("vehicle replay must be an array")?;
    let mut remaining = 120 * 120;
    let mut result = VecDeque::new();
    for segment in segments {
        let ticks = segment
            .get("ticks")
            .and_then(Value::as_u64)
            .and_then(|n| u32::try_from(n).ok())
            .filter(|n| (1..=remaining).contains(n))
            .ok_or("vehicle replay needs positive ticks, up to 14400 in total")?;
        remaining -= ticks;
        let control = |key, min| {
            if segment.get(key).is_some() {
                setting(segment, key, min, 1.)
            } else {
                Ok(0.)
            }
        };
        result.push_back(Segment {
            ticks,
            throttle: control("throttle", -1.)?,
            steer: control("steer", -1.)?,
            brake: control("brake", 0.)?,
        });
    }
    Ok((!result.is_empty()).then_some(Replay {
        ticks_per_frame,
        segments: result,
        tick: 0,
    }))
}

impl Replay {
    pub(super) fn advance(&mut self, car: &mut Preview, live: &mut LiveScene) -> bool {
        const DT: f32 = 1. / 120.;
        let start = self.tick;
        while self.ticks_per_frame == 0 || self.tick - start < self.ticks_per_frame {
            let Some(segment) = self.segments.front_mut() else {
                break;
            };
            car.advance_drive(live, DT, segment.throttle, segment.steer, segment.brake);
            live.sync_terrain_damage(DT);
            self.tick += 1;
            segment.ticks -= 1;
            if segment.ticks > 0 {
                continue;
            }
            self.segments.pop_front();
            let report = object([
                ("tick", int(i64::from(self.tick))),
                ("motion", car.car.readout("motion")),
                ("suspension", car.suspension().map_or(Value::Null, |r| r.json())),
                ("collision", car.car.readout("collision")),
                ("wheels", car.car.readout("wheels")),
            ]);
            println!("vehicle replay {}", encode(&report));
        }
        self.tick > start
    }
}
