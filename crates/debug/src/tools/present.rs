//! What the tools answer after a frame is presented: frame waits, settle
//! holds, captures, saved shots and their diffs.

use std::collections::HashMap;
use std::path::PathBuf;

use genos_mcp::json::Value;

use super::{FrameCapture, Job, SettleHold, Shot, Then};
use crate::image::{Image, Region};
use crate::value::{list, num, obj, text};

pub(super) fn frames_reply(frame: u64, left: &mut u32, accepted: u64) -> Option<Value> {
    *left = left.saturating_sub(1);
    (*left == 0).then(|| {
        obj(vec![
            ("frame", num(frame as f64)),
            ("accepted", num(accepted as f64)),
        ])
    })
}

/// The picture this draw should read, if any.
///
/// `completed` is the present count before this draw. The draw itself will be
/// numbered `completed + 1`.
pub(super) fn read_this_draw(completed: u64, job: &Job) -> Option<Shot> {
    let next = completed.saturating_add(1);
    match job {
        Job::Shots { shots, got, at, .. } => {
            let take = match at {
                Some(target) => *target == next && got.is_empty(),
                None => got.len() < shots.len(),
            };
            take.then(|| shots.get(got.len()).copied()).flatten()
        }
        Job::Settle {
            hold: Some(hold), ..
        } => (hold.left == 1)
            .then(|| {
                hold.capture.as_ref().map(|cap| Shot {
                    look: cap.look,
                    ui: cap.ui,
                })
            })
            .flatten(),
        Job::Flicker { shot, .. } => Some(*shot),
        Job::Reference(job) if job.live_due() => job.shot,
        _ => None,
    }
}

/// `requested` is the capture `frame` argument. A present that has already
/// been drawn cannot be saved later.
pub(super) fn capture_at(now: u64, requested: Option<u32>) -> Result<Option<u64>, String> {
    let Some(target) = requested else {
        return Ok(None);
    };
    let target = u64::from(target);
    if target <= now {
        Err(format!("capture frame {target} already presented at {now}"))
    } else {
        Ok(Some(target))
    }
}

pub(super) fn stamp_frame(result: Result<Value, String>, frame: u64) -> Result<Value, String> {
    let mut value = result?;
    if let Value::Object(pairs) = &mut value {
        pairs.push(("frame".to_string(), num(frame as f64)));
    }
    Ok(value)
}

#[expect(
    clippy::too_many_arguments,
    reason = "the settle reply's fields stay in one place. docs/LINT_RULES.md"
)]
pub(super) fn settle_reply(
    settled: bool,
    frames: u32,
    wall_ms: f64,
    still: u32,
    settled_frame: Option<u64>,
    saved: u64,
    captured: bool,
    picture: Option<Value>,
) -> Value {
    let mut pairs = vec![
        ("settled".to_string(), Value::Bool(settled)),
        ("frames".to_string(), num(f64::from(frames))),
        ("wall_ms".to_string(), num((wall_ms * 10.0).round() / 10.0)),
        ("still_frames".to_string(), num(f64::from(still))),
        ("frame".to_string(), num(saved as f64)),
        (
            "settled_frame".to_string(),
            settled_frame.map_or(Value::Null, |frame| num(frame as f64)),
        ),
        ("captured".to_string(), Value::Bool(captured)),
    ];
    if let Some(Value::Object(extra)) = picture {
        for (key, value) in extra {
            if key != "frame" {
                pairs.push((key, value));
            }
        }
    }
    Value::Object(pairs)
}

#[expect(
    clippy::too_many_arguments,
    reason = "the settle job's fields stay in one place. docs/LINT_RULES.md"
)]
pub(super) fn settle_on_present(
    frame: u64,
    image: Option<&Image>,
    settled_now: bool,
    still_frames: u32,
    frame_wall_ms: f64,
    left: &mut u32,
    quiet: &mut u32,
    need: u32,
    frames: &mut u32,
    wall_ms: &mut f64,
    then_frames: Option<u32>,
    capture: &mut Option<FrameCapture>,
    hold: &mut Option<SettleHold>,
    captures: &mut HashMap<String, Image>,
) -> Option<Result<Value, String>> {
    if let Some(hold) = hold {
        hold.left = hold.left.saturating_sub(1);
        if hold.left > 0 {
            return None;
        }
        let expected = hold.settled_frame.saturating_add(u64::from(hold.total));
        if frame != expected {
            return Some(Err(format!(
                "capture frame {frame} is not settled frame {} plus {}",
                hold.settled_frame, hold.total
            )));
        }
        let Some(cap) = hold.capture.clone() else {
            return Some(Ok(settle_reply(
                true,
                hold.settled_frames,
                hold.settled_wall_ms,
                hold.settled_still,
                Some(hold.settled_frame),
                frame,
                false,
                None,
            )));
        };
        let Some(image) = image else {
            return Some(Err(format!("missing capture at frame {frame}")));
        };
        let saved = save_frame(image, &cap, captures);
        return Some(saved.map(|picture| {
            settle_reply(
                true,
                hold.settled_frames,
                hold.settled_wall_ms,
                hold.settled_still,
                Some(hold.settled_frame),
                frame,
                true,
                Some(picture),
            )
        }));
    }
    *frames = frames.saturating_add(1);
    *wall_ms += frame_wall_ms;
    *quiet = if settled_now {
        quiet.saturating_add(1)
    } else {
        0
    };
    *left = left.saturating_sub(1);
    let settled = *quiet >= need;
    if settled {
        let tail = then_frames.unwrap_or(0);
        if tail == 0 {
            return Some(Ok(settle_reply(
                true,
                *frames,
                *wall_ms,
                still_frames,
                Some(frame),
                frame,
                false,
                None,
            )));
        }
        *hold = Some(SettleHold {
            left: tail,
            total: tail,
            settled_frame: frame,
            settled_still: still_frames,
            settled_frames: *frames,
            settled_wall_ms: *wall_ms,
            capture: capture.take(),
        });
        None
    } else if *left == 0 {
        Some(Ok(settle_reply(
            false,
            *frames,
            *wall_ms,
            still_frames,
            None,
            frame,
            false,
            None,
        )))
    } else {
        None
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "the capture job's fields stay in one place. docs/LINT_RULES.md"
)]
pub(super) fn shots_on_present(
    frame: u64,
    image: Option<&Image>,
    image_used: &mut bool,
    shots: &[Shot],
    got: &mut Vec<Image>,
    then: &Then,
    at: Option<u64>,
    captures: &mut HashMap<String, Image>,
) -> Option<Result<Value, String>> {
    if let Some(target) = at {
        if frame < target {
            return None;
        }
        if frame > target {
            return Some(Err(format!(
                "capture frame {frame} is not scheduled frame {target}"
            )));
        }
        if got.len() >= shots.len() {
            return Some(stamp_frame(finish_shots(shots, got, then, captures), frame));
        }
        let Some(image) = image.filter(|_| !*image_used) else {
            return Some(Err(format!("missing capture at frame {frame}")));
        };
        got.push(image.clone());
        *image_used = true;
        if got.len() == shots.len() {
            Some(stamp_frame(finish_shots(shots, got, then, captures), frame))
        } else {
            Some(Err(format!("missing capture at frame {frame}")))
        }
    } else {
        if !*image_used && got.len() < shots.len() {
            if let Some(image) = image {
                got.push(image.clone());
                *image_used = true;
            }
        }
        (got.len() == shots.len())
            .then(|| stamp_frame(finish_shots(shots, got, then, captures), frame))
    }
}

pub(super) fn save_frame(
    image: &Image,
    cap: &FrameCapture,
    captures: &mut HashMap<String, Image>,
) -> Result<Value, String> {
    let pictures = [image.clone()];
    finish_shots(
        &[Shot {
            look: cap.look,
            ui: cap.ui,
        }],
        &pictures,
        &Then::Save {
            paths: vec![cap.path.clone()],
            names: vec![None],
            size: cap.size,
            region: Region::default(),
        },
        captures,
    )
}

pub(super) fn finish_shots(
    shots: &[Shot],
    got: &[Image],
    then: &Then,
    captures: &mut HashMap<String, Image>,
) -> Result<Value, String> {
    match then {
        Then::Save {
            paths,
            names,
            size,
            region,
        } => {
            let mut out = Vec::new();
            for (i, img) in got.iter().enumerate() {
                let img = match size {
                    Some((w, h)) => img.resized(*w, *h),
                    None => img.clone(),
                };
                let lum = img.luminance(*region);
                let path = paths.get(i).cloned().flatten();
                if let Some(p) = &path {
                    img.save(p)?;
                }
                if let Some(Some(name)) = names.get(i) {
                    captures.insert(name.clone(), img.clone());
                }
                out.push(obj(vec![
                    ("mode", text(shots[i].look.name())),
                    (
                        "path",
                        path.map_or(Value::Null, |p| text(p.display().to_string())),
                    ),
                    ("width", num(img.width as f64)),
                    ("height", num(img.height as f64)),
                    ("luminance", num(lum.mean as f64)),
                    ("min", num(lum.min as f64)),
                    ("max", num(lum.max as f64)),
                    ("black_share", num(lum.black_share as f64)),
                ]));
            }
            Ok(if out.len() == 1 {
                out.remove(0)
            } else {
                list(out)
            })
        }
        Then::Diff {
            out,
            threshold,
            gain,
            region,
        } => diff_value(&got[0], &got[1], out.clone(), *threshold, *gain, *region),
    }
}

pub(super) fn crop(img: &Image, region: Region) -> Image {
    let (x0, y0, x1, y1) = region.pixels(img.width, img.height);
    let mut rgb = Vec::new();
    for y in y0..y1 {
        let a = ((y * img.width + x0) * 3) as usize;
        let b = ((y * img.width + x1) * 3) as usize;
        rgb.extend_from_slice(&img.rgb[a..b]);
    }
    Image {
        width: x1 - x0,
        height: y1 - y0,
        rgb,
    }
}

pub(super) fn diff_value(
    a: &Image,
    b: &Image,
    out: Option<PathBuf>,
    threshold: u8,
    gain: f32,
    region: Region,
) -> Result<Value, String> {
    let b = b.resized(a.width, a.height);
    let (a, b) = (crop(a, region), crop(&b, region));
    let (d, picture) = a.diff(&b, threshold, gain);
    if let Some(p) = &out {
        picture.save(p)?;
    }
    let la = a.luminance(Region::default()).mean;
    let lb = b.luminance(Region::default()).mean;
    Ok(obj(vec![
        ("mean_abs", num(d.mean_abs as f64)),
        ("max_abs", num(d.max_abs as f64)),
        ("over_share", num(d.over_share as f64)),
        ("luminance_a", num(la as f64)),
        ("luminance_b", num(lb as f64)),
        ("mean_luminance_delta", num(d.mean_luminance_delta as f64)),
        (
            "out",
            out.map_or(Value::Null, |p| text(p.display().to_string())),
        ),
    ]))
}
