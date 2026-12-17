use std::fs;
use std::path::Path;

use genos_audio::{Arrival, Face, Paths, Route};
use genos_json::{array, encode, float, int, object, string, Value};

use crate::RATE;

pub fn number(value: usize) -> Value {
    int(i64::try_from(value).unwrap_or(i64::MAX))
}

pub fn snapshot(paths: &Paths) -> Value {
    object([
        (
            "source_medium",
            string(format!("{:?}", paths.source_medium)),
        ),
        (
            "listener_medium",
            string(format!("{:?}", paths.listener_medium)),
        ),
        ("omitted_faces", number(paths.omitted_faces)),
        ("omitted_echoes", number(paths.omitted_echoes)),
        (
            "paths",
            array(paths.arrivals().iter().map(arrival).collect()),
        ),
    ])
}

fn face(hit: Face) -> Value {
    object([
        ("surface", int(i64::from(hit.surface))),
        ("side", int(i64::from(hit.side))),
    ])
}

fn arrival(path: &Arrival) -> Value {
    let (route, faces) = match path.route {
        Route::Direct => ("direct", vec![]),
        Route::Bounce(a) => ("reflection", vec![face(a)]),
        Route::Double(a, b) => ("reflection", vec![face(a), face(b)]),
        Route::WaterSurface => ("water_surface", vec![]),
    };
    let v = path.direction;
    object([
        ("route", string(route)),
        ("faces", array(faces)),
        ("meters", float(f64::from(path.meters))),
        ("water_meters", float(f64::from(path.water_meters))),
        (
            "interface_crossings",
            float(f64::from(path.interface_crossings)),
        ),
        ("ms", float(f64::from(path.seconds) * 1000.0)),
        ("frame", number(path.frame(RATE))),
        (
            "direction",
            array([v.x, v.y, v.z].map(|x| float(f64::from(x))).into()),
        ),
        ("gain", float(f64::from(path.gain))),
        (
            "gain_125_1000_8000_hz",
            array(
                [125.0, 1000.0, 8000.0]
                    .map(|hz| float(f64::from(path.gain_at(hz, RATE))))
                    .into(),
            ),
        ),
        ("crossings", int(i64::from(path.crossings))),
        (
            "cutoffs_hz",
            array(
                path.cutoffs_hz
                    .iter()
                    .filter(|f| **f > 0.0)
                    .map(|x| float(f64::from(*x)))
                    .collect(),
            ),
        ),
    ])
}

pub fn save(root: &str, name: &str, samples: &[i16], metrics: &Value) -> Result<(), String> {
    let dir = Path::new(root).join("audio");
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let write = |ext: &str, data: &[u8]| {
        let path = dir.join(format!("{name}.{ext}"));
        fs::write(&path, data).map_err(|e| format!("{} {e}", path.display()))
    };
    write("wav", &wav(samples)?)?;
    write("json", encode(metrics).as_bytes())?;
    write("png", &waveform(samples, name))
}

fn wav(samples: &[i16]) -> Result<Vec<u8>, String> {
    let size = u32::try_from(samples.len() * 2).map_err(|e| e.to_string())?;
    let mut bytes = Vec::with_capacity(44 + samples.len() * 2);
    bytes.extend(b"RIFF");
    bytes.extend((36 + size).to_le_bytes());
    bytes.extend(b"WAVEfmt ");
    bytes.extend(16_u32.to_le_bytes());
    bytes.extend(1_u16.to_le_bytes());
    bytes.extend(2_u16.to_le_bytes());
    bytes.extend(RATE.to_le_bytes());
    bytes.extend((RATE * 4).to_le_bytes());
    bytes.extend(4_u16.to_le_bytes());
    bytes.extend(16_u16.to_le_bytes());
    bytes.extend(b"data");
    bytes.extend(size.to_le_bytes());
    for sample in samples {
        bytes.extend(sample.to_le_bytes());
    }
    Ok(bytes)
}

const WIDTH: usize = 1056;
const HEIGHT: usize = 352;
const PLOT: usize = 960;
const LEFT: usize = 56;

fn label(pixels: &mut [[u8; 3]], text: &str, x: usize, y: usize) {
    let (dots, _) = genos_ui::small_text(text, 0.0, 0.0, [1.0; 3]);
    let columns: Vec<_> = (0..528_u16).map(f32::from).collect();
    for dot in dots {
        let col = x + 2 * columns.partition_point(|v| *v < dot.x);
        let row = y + 2 * columns.partition_point(|v| *v < dot.y);
        for dy in 0..2 {
            let i = (row + dy) * WIDTH + col;
            pixels[i..i + 2].fill([214, 228, 240]);
        }
    }
}

fn waveform(samples: &[i16], name: &str) -> Vec<u8> {
    let mut pixels = vec![[15, 23, 35]; WIDTH * HEIGHT];
    let peak = samples
        .iter()
        .map(|s| usize::from(s.unsigned_abs()))
        .max()
        .unwrap_or(0)
        .max(1);
    let frames = samples.as_chunks::<2>().0;
    label(&mut pixels, name, LEFT, 20);
    label(
        &mut pixels,
        &format!("48 KHZ   PEAK {peak:5}"),
        WIDTH - 270,
        20,
    );
    for mark in 0..=6 {
        let x = LEFT + mark * PLOT / 6;
        for y in 55..306 {
            pixels[y * WIDTH + x] = [43, 57, 72];
        }
        let ms = frames.len() * mark / 288;
        let text = ms.to_string();
        label(&mut pixels, &text, x - 6 * text.len(), 316);
    }
    label(&mut pixels, "MS", 12, 316);
    for (channel, (name, y, color)) in [("L", 116, [94, 220, 202]), ("R", 244, [251, 176, 104])]
        .into_iter()
        .enumerate()
    {
        label(&mut pixels, name, 21, y - 7);
        for x in 0..PLOT {
            let window = &frames[x * frames.len() / PLOT..(x + 1) * frames.len() / PLOT];
            let (mut up, mut down) = (0, 0);
            for pair in window {
                let sample = pair[channel];
                let height = usize::from(sample.unsigned_abs()) * 58 / peak;
                if sample >= 0 {
                    up = up.max(height);
                } else {
                    down = down.max(height);
                }
            }
            for row in y - up..=y + down {
                pixels[row * WIDTH + LEFT + x] = if up + down == 0 { [66, 85, 104] } else { color };
            }
        }
    }
    genos_debug::png::encode_rgb(1056, 352, pixels.as_flattened())
}
