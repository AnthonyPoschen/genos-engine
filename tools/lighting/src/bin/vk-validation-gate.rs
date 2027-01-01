use genos_lighting_tools::{args, Result};
use std::{
    collections::{BTreeMap, BTreeSet},
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

fn manifest(vars: &BTreeMap<std::ffi::OsString, std::ffi::OsString>) -> Option<PathBuf> {
    let get = |name: &str| vars.get(std::ffi::OsStr::new(name)).cloned();
    let mut dirs = vec![];
    for key in ["VK_LAYER_PATH", "VK_ADD_LAYER_PATH"] {
        if let Some(val) = get(key) {
            dirs.extend(env::split_paths(&val).filter(|d| !d.as_os_str().is_empty()));
        }
    }
    let home = get("XDG_DATA_HOME").map_or_else(
        || PathBuf::from(get("HOME").unwrap_or_default()).join(".local/share"),
        PathBuf::from,
    );
    let data = get("XDG_DATA_DIRS").unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    dirs.extend(
        std::iter::once(home)
            .chain(env::split_paths(&data))
            .chain([PathBuf::from("/etc")])
            .map(|d| d.join("vulkan/explicit_layer.d")),
    );
    dirs.iter()
        .filter_map(|d| fs::read_dir(d).ok())
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .find(|path| {
            path.file_name().is_some_and(|s| {
                s.to_string_lossy()
                    .to_ascii_lowercase()
                    .starts_with("vklayer_khronos_validation")
                    && s.to_string_lossy().ends_with(".json")
            })
        })
}
fn errors(text: &str) -> BTreeMap<&str, usize> {
    let mut counts = BTreeMap::new();
    for part in text.split("Validation Error: [ ").skip(1) {
        if let Some((id, _)) = part.split_once(" ]") {
            if !id.is_empty() && !id.contains(']') && !id.contains(char::is_whitespace) {
                *counts.entry(id).or_default() += 1;
            }
        }
    }
    counts
}
fn run(release: bool, root: &Path, sub: &str, params: &[&str], marker: &str) -> Result<String> {
    let mut cmd = Command::new("cargo");
    cmd.arg(sub)
        .arg("--locked")
        .current_dir(root)
        .env("VK_INSTANCE_LAYERS", "VK_LAYER_KHRONOS_validation");
    if release {
        cmd.arg("--release");
    }
    if params.contains(&"cone_stability") {
        cmd.env_remove("GENOS_LIGHTING_PRESET");
    }
    cmd.args(params);
    println!("+ {cmd:?}");
    let out = cmd.output()?;
    println!("  {}", out.status);
    let log = String::from_utf8_lossy(&[out.stdout, out.stderr].concat()).into_owned();
    if !log.contains("Validation Error") && !log.contains(marker) {
        return Err(format!(
            "missing {marker}\n{}",
            log.lines().rev().take(30).collect::<Vec<_>>().join("\n")
        )
        .into());
    }
    Ok(log)
}
fn main() -> Result {
    let Some(args)=args("vk-validation-gate [--self-test | LOG...]\nWith no logs, run genos-camera and the render tests with Khronos validation.")else{return Ok(());};
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let limits = fs::read_to_string(root.join("lint/vk-device-limits.txt"))?;
    let allowed: BTreeSet<_> = limits
        .lines()
        .map(str::trim)
        .filter(|s| !s.starts_with('#') && !s.is_empty())
        .collect();
    if args == ["--self-test"] {
        let sample="Validation Error: [ VUID-vkCmdDraw-None-09600 ]\nValidation Error: [ VUID-vkCmdDispatch-groupCountX-00386 ]\nValidation Error: [ UNASSIGNED-Threading-MultipleThreads ]";
        assert_eq!(
            errors(sample)
                .into_keys()
                .filter(|s| !allowed.contains(s))
                .collect::<Vec<_>>(),
            [
                "UNASSIGNED-Threading-MultipleThreads",
                "VUID-vkCmdDraw-None-09600"
            ]
        );
        assert!(errors("no errors").is_empty());
        println!("vk-validation-gate self-test ok");
        return Ok(());
    }
    let mut log = String::new();
    if args.is_empty() {
        let vars = BTreeMap::from_iter(env::vars_os());
        let release = vars
            .get(std::ffi::OsStr::new("GENOS_GPU_INTEGRITY_RELEASE"))
            .is_some_and(|v| v == "1");
        let layer=manifest(&vars).ok_or("FAIL: install vulkan-validation-layers or point VK_ADD_LAYER_PATH at its explicit_layer.d")?;
        println!("validation layer: {}", layer.display());
        log += &run(
            release,
            &root,
            "run",
            &[
                "-q",
                "-p",
                "genos-camera",
                "--",
                "--frames",
                "60",
                "--lifecycle-full-destroy",
            ],
            "genos-camera frames=",
        )?;
        for (test, case, marker) in [
            ("gpu_frame", "", ""),
            (
                "swapchain_recreate",
                "a_resize_replaces_the_swapchain_and_keeps_presenting",
                "test result: ok. 1 passed",
            ),
            (
                "cone_stability",
                "the_room_corner_blocks_bounce_after_a_resize",
                "347x195 scale 4, peak bounce",
            ),
            ("skinned_regions", "", ""),
            ("scope_picture", "", ""),
        ] {
            let mut flags = vec!["-p", "genos-render", "--test", test];
            if case.is_empty() {
                flags.push("--");
            } else {
                flags.extend([case, "--", "--exact", "--nocapture"]);
            }
            flags.push("--test-threads=1");
            log += &run(release, &root, "test", &flags, marker)?;
        }
    } else {
        for path in args {
            log.push_str(&String::from_utf8_lossy(&fs::read(path)?));
        }
    }
    let mut bad = vec![];
    for (id, n) in errors(&log) {
        let note = if allowed.contains(id) {
            "  (device limit, allowed)"
        } else {
            bad.push(id);
            ""
        };
        println!("{n:6} {id}{note}");
    }
    if !bad.is_empty() {
        return Err(format!(
            "FAIL: {} Vulkan validation error kind(s): {}",
            bad.len(),
            bad.join(", ")
        )
        .into());
    }
    println!("vk validation: clean");
    Ok(())
}
