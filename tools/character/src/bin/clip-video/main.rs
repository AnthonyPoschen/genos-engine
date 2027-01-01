mod studio;
use clap::Parser;
use genos_character::Result;
use serde_json::{json, Value};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};
/// Record an animation on private Weston and lavapipe. Requires curl, magick and `FFmpeg`.
#[derive(Parser)]
struct Args {
    /// Mesh document
    mesh: PathBuf,
    /// Clip name or animator
    #[arg(long)]
    clip: String,
    /// Animator parameter object
    #[arg(long, default_value = "{}",value_parser=|s:&str| serde_json::from_str::<Value>(s))]
    params: Value,
    /// Viewer JSON (target, distance, yaw, pitch, `hide_slots` or wear)
    #[arg(long, default_value = "{}",value_parser=|s:&str| serde_json::from_str::<Value>(s))]
    view: Value,
    /// Start in seconds
    #[arg(long, default_value_t = 0.)]
    start: f64,
    /// Samples per second (1–60)
    #[arg(long,default_value_t=24,value_parser=clap::value_parser!(u32).range(1..=60))]
    fps: u32,
    /// Frame count (1–240)
    #[arg(long,default_value_t=24,value_parser=clap::value_parser!(u32).range(1..=240))]
    frames: u32,
    /// Also write a synchronized skeleton overlay
    #[arg(long)]
    debug: bool,
    /// Editor executable
    #[arg(long, default_value = "target/release/genos-editor")]
    editor: PathBuf,
    /// Parent of a new clip directory
    #[arg(long, default_value = "genos-debug/animation")]
    out: PathBuf,
}
type Call<'a> = dyn FnMut(&str, &Value) -> Result<Value> + 'a;
fn settle(call: &mut Call) -> Result<Vec<String>> {
    let start = Instant::now();
    call("screenshot", &json!({"timeout_s":30}))?;
    loop {
        let stats = call("render.get_material_stats", &json!({}))?;
        let lines: Vec<_> = stats["stream"]
            .as_array()
            .ok_or("no stream")?
            .iter()
            .filter_map(Value::as_str)
            .filter(|s| s.starts_with("texture_stream "))
            .map(str::to_owned)
            .collect();
        let settled = |line: &String| {
            let field = |key: &str| {
                line.split_whitespace()
                    .find_map(|s| s.strip_prefix(key)?.parse::<u32>().ok())
            };
            matches!((field("shown="),field("wanted=")),(Some(a),Some(b)) if a<=b)
        };
        if stats["textures"] == lines.len() && lines.iter().all(settled) {
            return Ok(lines);
        }
        if start.elapsed().as_secs() >= 120 {
            return Err(format!("texture detail did not settle: {lines:?}").into());
        }
        std::thread::park_timeout(Duration::from_millis(150));
    }
}
fn save(data: &Value, path: &Path, label: Option<&str>) -> Result<()> {
    let bytes = genos_workbench::decode_base64(data.as_str().ok_or("expected PNG")?)
        .ok_or("invalid image")?;
    let mut cmd = Command::new("magick");
    cmd.args([
        "png:-", "-alpha", "off", "-gravity", "North", "-chop", "0x32", "-gravity", "South",
        "-chop", "0x32",
    ]);
    if let Some(text) = label {
        let font = String::from_utf8(
            Command::new("fc-match")
                .args(["-f", "%{file}", "sans"])
                .output()?
                .stdout,
        )?;
        cmd.args([
            "-gravity",
            "NorthWest",
            "-font",
            font.trim(),
            "-pointsize",
            "12",
            "-fill",
            "white",
            "-stroke",
            "black",
            "-strokewidth",
            "2",
            "-annotate",
            "+10+8",
            text,
            "-stroke",
            "none",
            "-annotate",
            "+10+8",
            text,
        ]);
    }
    let mut p = cmd.arg(path).stdin(Stdio::piped()).spawn()?;
    p.stdin.take().ok_or("missing pipe")?.write_all(&bytes)?;
    if !p.wait()?.success() {
        return Err("image conversion failed".into());
    }
    Ok(())
}
fn record(
    args: &Args,
    dir: &Path,
    call: &mut Call,
    mut save: impl FnMut(&Value, &Path, Option<&str>) -> Result<()>,
) -> Result<Value> {
    let mut view = json!({"target":[0,0.88,0],"distance":2.25,"yaw":0.65,"pitch":0.04});
    for (k, v) in args.view.as_object().ok_or("invalid view")? {
        view[k] = v.clone();
    }
    let mut request = view.clone();
    request["do"] = json!("viewer_view");
    request["drawer"] = json!("");
    request["checks"] = json!(false);
    request["bones"] = json!(false);
    let mut state = call("editor.viewer", &request)?;
    let doc = state.get("doc").ok_or("mesh not open")?.clone();
    if args.params != json!({}) {
        call(
            "editor.anim_params",
            &json!({"document":doc,"params":args.params}),
        )?;
    }
    let mut samples = vec![];
    let mut maps = vec![];
    for i in 0..args.frames {
        let at = args.start + f64::from(i) / f64::from(args.fps);
        state = call(
            "editor.viewer",
            &json!({"do":"viewer_view","time":at,"clip":args.clip,"play":false,"bones":false}),
        )?;
        if state["clip"] != args.clip
            || state["playing"] != false
            || state["error"].as_str().is_some_and(|s| !s.is_empty())
        {
            return Err(format!("could not pause at {at}: {state}").into());
        }
        let time = state["time"].as_f64().ok_or("no clip time")?;
        let mut row = json!({"frame":i,"seconds":at,"clip_time":time});
        if args.clip == "animator" {
            row["animator"] = call("editor.anim_state", &json!({"document":doc}))?;
        }
        samples.push(row);
        if i == 0 {
            maps = settle(call)?;
        }
        for mode in ["clean", "debug"]
            .into_iter()
            .take(1 + usize::from(args.debug))
        {
            let label = if mode == "debug" {
                let overlay = call("editor.viewer", &json!({"do":"viewer_view","bones":true}))?;
                if overlay["show_bones"] != true || overlay["time"] != state["time"] {
                    return Err(format!("overlay lost sync at {i}").into());
                }
                Some(format!("{}    frame {i}    {time:.3} s", args.clip))
            } else {
                None
            };
            let shot = call("screenshot", &json!({"timeout_s":30}))?;
            save(
                &shot,
                &dir.join(format!("{mode}-{i:04}.png")),
                label.as_deref(),
            )?;
        }
    }
    Ok(
        json!({"document":doc,"mesh":args.mesh,"revision":state["revision"],"renderer":state["renderer"],"slots":state["slots"],"first_frame_maps":maps,"params":args.params,"view":view,"clip":args.clip,"fps":args.fps,"samples":samples}),
    )
}
fn main() -> Result<()> {
    let args = Args::parse();
    if !args.start.is_finite()
        || args.start < 0.
        || !args.params.is_object()
        || (args.params != json!({}) && args.clip != "animator")
    {
        return Err("invalid start or animator parameters".into());
    }
    if !args.view.as_object().is_some_and(|v| {
        v.keys().all(|s| {
            matches!(
                s.as_str(),
                "target" | "distance" | "yaw" | "pitch" | "hide_slots" | "wear"
            )
        })
    }) {
        return Err("unsupported view field".into());
    }
    fs::create_dir_all(&args.out)?;
    let out = tempfile::Builder::new()
        .prefix("clip-")
        .tempdir_in(&args.out)?
        .keep();
    println!("{}", out.display());
    let frames = tempfile::tempdir_in(&out)?;
    let mut editor = studio::Studio::new(&args, &out)?;
    let report = record(&args, frames.path(), &mut |n, a| editor.call(n, a), save)?;
    editor.close()?;
    drop(editor);
    fs::write(out.join("frames.json"), serde_json::to_vec_pretty(&report)?)?;
    for mode in ["clean", "debug"]
        .into_iter()
        .take(1 + usize::from(args.debug))
    {
        let file = format!("{mode}.mp4");
        let status = Command::new("ffmpeg")
            .current_dir(frames.path())
            .args([
                "-v",
                "error",
                "-nostdin",
                "-framerate",
                &args.fps.to_string(),
                "-i",
                &format!("{mode}-%04d.png"),
                "-c:v",
                "libx264",
                "-threads",
                "2",
                "-crf",
                "16",
                "-pix_fmt",
                "yuv420p",
                "-movflags",
                "+faststart",
                &file,
            ])
            .status()?;
        if !status.success() {
            return Err("failed to encode clip".into());
        }
        fs::rename(frames.path().join(&file), out.join(file))?;
    }
    Ok(())
}

#[test]
fn overlay_and_clean_samples_stay_together_across_a_loop() -> Result<()> {
    let args = Args::try_parse_from([
        "clip-video",
        "sample",
        "--clip",
        "walk",
        "--start",
        "0.75",
        "--frames",
        "3",
        "--fps",
        "4",
        "--debug",
    ])?;
    let mut times = vec![];
    let mut probes = 0;
    let mut state = json!({"doc":"sample","revision":1,"slots":[]});
    let mut shots = vec![];
    let report = record(
        &args,
        Path::new("."),
        &mut |name, params| match name {
            "editor.viewer" => {
                if let Some(time) = params["time"].as_f64() {
                    times.push(time);
                    state["time"] = json!(time % 1.);
                    state["clip"] = params["clip"].clone();
                    state["playing"] = params["play"].clone();
                }
                state["show_bones"] = params["bones"].clone();
                Ok(state.clone())
            }
            "render.get_material_stats" => {
                probes += 1;
                Ok(
                    json!({"textures":2,"stream":["texture_stream texture=0 wanted=1 shown=0",format!("texture_stream texture=1 wanted=0 shown={}",if probes>1{0}else{4}),"texture_stream_part texture=0 wanted=0 shown=4"]}),
                )
            }
            "screenshot" => Ok(json!([state["time"], state["show_bones"], probes > 1])),
            _ => Err(name.to_owned().into()),
        },
        |frame, _, label| {
            assert_eq!(frame[1], label.is_some());
            shots.push(frame.clone());
            Ok(())
        },
    )?;
    assert_eq!(times, [0.75, 1., 1.25]);
    assert_eq!(shots.len(), 6);
    for (i, time) in [0.75, 0., 0.25].into_iter().enumerate() {
        assert_eq!(report["samples"][i]["clip_time"], time);
        assert_eq!(shots[2 * i], json!([time, false, true]));
        assert_eq!(shots[2 * i + 1], json!([time, true, true]));
    }
    Ok(())
}
