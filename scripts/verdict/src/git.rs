use crate::{
    fs, Args, Command, Error, Evidence, Fail, Outcome, Pass, Path, PathBuf, Result, Row, Unsure,
    Value,
};
use serde_json::json;
use std::{io::Write, process::Stdio};

pub const LOCK: &str = "genos-debug/verdict/gpu.lock";
pub fn checked(command: &mut Command) -> Result<String> {
    let result = command.output()?;
    if !result.status.success() {
        return Err(String::from_utf8_lossy(&result.stderr)
            .trim()
            .to_owned()
            .into());
    }
    Ok(String::from_utf8(result.stdout)?.trim().to_owned())
}
pub fn git(dir: &Path, args: &[&str]) -> Result<String> {
    checked(Command::new("git").current_dir(dir).args(args))
}
pub fn fetch(dir: &Path) -> Result<()> {
    if git(dir, &["remote"])?.lines().any(|r| r == "origin") {
        git(dir, &["fetch", "origin"])?;
    }
    Ok(())
}
pub fn resolve(repo: &Path, name: &str) -> Result<String> {
    let rev = |n: &str| git(repo, &["rev-parse", "--verify", "--end-of-options", n]);
    let local = name.strip_prefix("refs/heads/").unwrap_or(name);
    if name.starts_with("HEAD")
        || name.starts_with("origin/")
        || name.starts_with("refs/remotes/")
        || ((7..=40).contains(&name.len())
            && name.bytes().all(|c| c.is_ascii_hexdigit())
            && rev(name).is_ok_and(|v| v.starts_with(&name.to_lowercase())))
    {
        return rev(name);
    }
    if local == name {
        if let Ok(sha) = rev(&format!("origin/{name}")) {
            return Ok(sha);
        }
    }
    let Ok(sha) = rev(&format!("refs/heads/{local}")) else {
        return rev(name).map_err(|e| format!("unknown ref {name}: {e}").into());
    };
    if let Ok(upstream) = git(
        repo,
        &[
            "rev-parse",
            "--abbrev-ref",
            &format!("{local}@{{upstream}}"),
        ],
    ) {
        if git(repo, &["merge-base", "--is-ancestor", &upstream, &sha]).is_err() {
            return Err(format!("{local} is behind {upstream}").into());
        }
    }
    Ok(sha)
}

fn digest(head: &str, keys: &[String], inputs: &[String]) -> Result<String> {
    let mut child = Command::new("sha256sum")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    let mut pipe = child.stdin.take().ok_or("missing digest stdin")?;
    pipe.write_all(head.as_bytes())?;
    for key in keys {
        write!(pipe, "\0key\0{key}")?;
    }
    for file in inputs {
        write!(pipe, "\0file\0{file}")?;
        std::io::copy(&mut fs::File::open(file)?, &mut pipe)?;
    }
    drop(pipe);
    let out = child.wait_with_output()?;
    if !out.status.success() {
        return Err("sha256sum failed".into());
    }
    Ok(String::from_utf8(out.stdout)?
        .split_whitespace()
        .next()
        .ok_or("missing digest")?
        .into())
}
fn processes() -> String {
    fs::read_dir("/proc")
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            entry.file_name().to_str()?.parse::<u32>().ok()?;
            Some(
                String::from_utf8_lossy(&fs::read(entry.path().join("cmdline")).ok()?)
                    .replace('\0', " ")
                    .trim()
                    .to_owned(),
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}
fn utilization() -> Option<f64> {
    let drm = fs::read_dir("/sys/class/drm")
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            fs::read_to_string(e.path().join("device/gpu_busy_percent"))
                .ok()?
                .trim()
                .parse()
                .ok()
        })
        .reduce(f64::max);
    drm.or_else(|| {
        checked(Command::new("/usr/bin/nvidia-smi").args([
            "--query-gpu=utilization.gpu",
            "--format=csv,noheader,nounits",
        ]))
        .ok()?
        .lines()
        .filter_map(|l| l.trim().parse().ok())
        .reduce(f64::max)
    })
}

pub fn holder(path: &Path) -> Option<u32> {
    fs::read_to_string(path)
        .ok()?
        .trim()
        .parse::<u32>()
        .ok()
        .filter(|id| *id > 0 && Path::new(&format!("/proc/{id}")).exists())
}

fn gpu(a: &Args, ev: &Evidence, limit: f64) -> Result<Outcome> {
    let commands = if let Some(file) = a.opts.get("process-file") {
        fs::read_to_string(file)?
    } else {
        processes()
    };
    let util = if let Some(file) = a.opts.get("gpu-util-file") {
        fs::read_to_string(file)?
            .split_whitespace()
            .next()
            .filter(|v| !v.eq_ignore_ascii_case("unknown"))
            .map(str::parse::<f64>)
            .transpose()?
    } else {
        utilization()
    };
    let pid = holder(Path::new(a.get("lock", LOCK)));
    ev.write(
        "gpu.txt",
        format!(
            "commands\n{}\nutil {}\nlimit {limit}\nlock {}\n",
            commands.trim(),
            util.map_or("None".into(), |v| v.to_string()),
            pid.map_or("None".into(), |v| v.to_string())
        ),
    )?;
    if let Some(pid) = pid {
        return Ok((Unsure, format!("busy lock pid={pid}")));
    }
    if commands.split_whitespace().any(|s| {
        s.rsplit('/')
            .next()
            .is_some_and(|n| n.starts_with("genos-stress"))
    }) {
        return Ok((Unsure, "busy genos-stress".into()));
    }
    match util {
        Some(v) if v > limit => Ok((Unsure, format!("busy gpu {v:.0}%"))),
        Some(v) => Ok((Pass, format!("clear gpu {v:.0}%"))),
        None => Ok((Pass, "clear gpu unread".into())),
    }
}
fn cache(a: &Args, head: &str, digest: &str) -> PathBuf {
    Path::new(a.get("cache-dir", "genos-debug/verdict/cache"))
        .join(head)
        .join(digest)
}
pub fn store(
    a: &Args,
    ev: &Evidence,
    head: &str,
    digest: &str,
    (status, reason): &Outcome,
) -> Result<()> {
    if *status == Unsure {
        return Ok(());
    }
    let path = cache(a, head, digest);
    fs::create_dir_all(path.parent().ok_or("invalid cache path")?)?;
    let data = json!({"sha":head,"input_hash":digest,"status":status.name(),"reason":reason,"code":status.code(),"evidence":ev.dir});
    fs::write(path, serde_json::to_string_pretty(&data)? + "\n")?;
    Ok(())
}

pub fn check(
    a: &Args,
    ev: &mut Evidence,
    base: &str,
    head: &str,
    keys: &[String],
) -> Result<(String, Outcome)> {
    let limit = a.get("gpu-busy-percent", "50").parse::<f64>()?;
    if !(0.0..=100.0).contains(&limit) {
        return Err("gpu busy percent must be from 0 to 100".into());
    }
    let digest = digest(head, keys, &a.inputs)?;
    ev.refs = vec![("base", base.into()), ("head", head.into())];
    ev.record(a)?;
    ev.write("sha.txt", ev.sha_lines() + &format!("input {digest}\n"))?;
    let merge = Command::new("git")
        .current_dir(a.repo())
        .args(["merge-tree", "--write-tree", "--name-only", base, head])
        .output()?;
    let log = String::from_utf8_lossy(&merge.stdout).to_string()
        + &String::from_utf8_lossy(&merge.stderr);
    ev.write("merge-tree.log", &log)?;
    if merge.status.code() == Some(1) {
        return Ok((
            digest,
            (Fail, format!("merge conflict with {}", a.get("base", base))),
        ));
    }
    if !merge.status.success() {
        return Err(log.into());
    }
    let result = gpu(a, ev, limit)?;
    let path = cache(a, head, &digest);
    if result.0 == Pass && path.is_file() {
        let data: Value = serde_json::from_slice(&fs::read(path)?)?;
        if data["sha"] == head && data["input_hash"] == digest {
            if let Some(s) = [Pass, Fail, Unsure, Error]
                .into_iter()
                .find(|s| data["status"] == s.name())
            {
                ev.write("skipped.txt", "cache hit\n")?;
                ev.write("cache.json", serde_json::to_string_pretty(&data)? + "\n")?;
                return Ok((
                    digest,
                    (
                        s,
                        format!(
                            "cached {}",
                            data["reason"].as_str().ok_or("missing cache reason")?
                        ),
                    ),
                ));
            }
        }
    }
    Ok((digest, result))
}
pub fn before_live(
    a: &Args,
    ev: &mut Evidence,
    base: &str,
    head: &str,
    keys: &[String],
) -> Result<std::result::Result<String, Outcome>> {
    let mut pre = Evidence {
        dir: if a.has("out") {
            ev.dir.join("precheck")
        } else {
            std::env::current_dir()?
                .join("genos-debug/verdict/precheck")
                .join(head)
        },
        refs: vec![],
    };
    let (digest, result) = check(a, &mut pre, base, head, keys)?;
    if result.0 != Pass || result.1.starts_with("cached ") {
        *ev = pre;
        return Ok(Err(result));
    }
    Ok(Ok(digest))
}
pub fn precheck(a: &Args, ev: &mut Evidence) -> Result<Outcome> {
    let base = a.need("base")?;
    for input in &a.inputs {
        if !Path::new(input).is_file() {
            return Err(format!("input missing {input}").into());
        }
    }
    if !(0.0..=100.0).contains(&a.get("gpu-busy-percent", "50").parse::<f64>()?) {
        return Err("gpu busy percent must be from 0 to 100".into());
    }
    if a.dry() {
        return ev.dry(a);
    }
    fetch(a.repo())?;
    let sha = resolve(a.repo(), a.get("sha", a.get("head", "HEAD")))?;
    *ev = Evidence::new(a, "precheck", &sha)?;
    let head = resolve(a.repo(), a.get("head", &sha))?;
    Ok(check(a, ev, &resolve(a.repo(), base)?, &head, &a.keys)?.1)
}

pub fn watch(a: &Args, ev: &Evidence) -> Result<Outcome> {
    if a.dry() {
        return ev.dry(a);
    }
    if !a.has("prs-file") {
        fetch(a.repo())?;
    }
    let path = Path::new(a.get("state", "genos-debug/verdict/pr-watch/state.json"));
    let previous: Row = if path.is_file() {
        serde_json::from_slice(&fs::read(path)?)?
    } else {
        Row::new()
    };
    let text = if let Some(file) = a.opts.get("prs-file") {
        fs::read_to_string(file)?
    } else {
        checked(Command::new("gh").current_dir(a.repo()).args([
            "pr",
            "list",
            "--state",
            "open",
            "--json",
            "number,headRefOid,url",
            "--limit",
            "100",
        ]))?
    };
    let prs: Vec<Value> = serde_json::from_str(&text)?;
    let mut current = Row::new();
    let mut fresh = vec![];
    let mut rows = vec![];
    for pr in prs {
        let n = pr["number"].to_string().trim_matches('"').to_owned();
        let head = pr["head"]
            .as_str()
            .filter(|h| !h.is_empty())
            .or_else(|| pr["headRefOid"].as_str())
            .filter(|v| !v.is_empty())
            .ok_or_else(|| format!("pr {n} has no head"))?;
        let url = pr["url"].as_str().unwrap_or_default();
        if !previous.is_empty() && previous.get(&n).map(String::as_str) != Some(head) {
            fresh.push(format!("{n} {head} {url}").trim_end().to_owned() + "\n");
        }
        rows.push(json!({"number":n,"head":head,"url":url}));
        current.insert(n, head.into());
    }
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    fs::write(path, serde_json::to_string_pretty(&current)? + "\n")?;
    ev.record(a)?;
    ev.write("new-heads.txt", fresh.join(""))?;
    ev.write("prs.json", serde_json::to_string_pretty(&rows)? + "\n")?;
    if previous.is_empty() {
        Ok((Pass, format!("baseline {} prs", rows.len())))
    } else if fresh.is_empty() {
        Ok((Pass, "no new heads".into()))
    } else {
        Ok((Unsure, format!("new heads count={}", fresh.len())))
    }
}
