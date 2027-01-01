use genos_lighting_tools::{
    args,
    captures::{darker, find, marks, report, rows},
    frame::Frame,
    number, Result,
};
use std::path::Path;
fn ages(log: &Path) -> Result {
    let text = report(log, log.parent().unwrap_or(Path::new(".")))?;
    let rows = rows(&text, "lightingage ");
    println!("log {} age_lines {}", log.display(), rows.len());
    for (tag, frame) in marks(&text) {
        let Some(row) = rows.iter().min_by_key(|r| r["frame"].abs_diff(frame)) else {
            println!("{tag} frame {frame} no age line");
            continue;
        };
        let n = |key: &str| row.get(key).copied().unwrap_or(0);
        let share = |k: &str, d| {
            if d == 0 {
                "None".into()
            } else {
                format!("{:?}", number(n(k)) / number(d))
            }
        };
        let committed = n("red").saturating_sub(n("never"));
        print!(
            "{tag} mark {frame} age_frame {} red {} mean_age {}",
            n("frame"),
            n("red"),
            share("sum_age", committed)
        );
        for k in [
            "age0",
            "age1_3",
            "age4_7",
            "age8_15",
            "age16",
            "predates",
            "postdates",
            "nostamp",
        ] {
            print!(" {k} {}", share(k, committed));
        }
        for k in ["never", "noslot", "slanted"] {
            print!(" {k} {}", n(k));
        }
        let feed = n("feed_n");
        let patch = n("patch_n");
        println!(" feed_n {feed} feed_mean {} feed_pre {} feed_post {} feed_none {} probes {} patch_n {patch} patch_mean {} patch_pre {} patch_none {}",share("feed_sum",feed),share("feed_pre",feed),share("feed_post",feed),n("feed_none"),n("probes"),share("patch_sum",patch),share("patch_pre",patch),n("patch_none"));
    }
    Ok(())
}
fn main() -> Result {
    let help = "shown_age ages LOG | pair OFF_DIR ON_DIR | split OFF_DIR ON_DIR NORMAL";
    let Some(a) = args(help) else {
        return Ok(());
    };
    let a: Vec<_> = a.iter().map(String::as_str).collect();
    let (off, on, normal) = match a.as_slice() {
        ["ages", path] => return ages(Path::new(path)),
        ["pair", off, on] => (Path::new(off), Path::new(on), None),
        ["split", off, on, p] => (
            Path::new(off),
            Path::new(on),
            Some(Frame::load(Path::new(p), |v| {
                f64::from(v[..3].iter().any(|&n| n <= 1 || n >= 254))
            })?),
        ),
        _ => return Err(help.into()),
    };
    let alb = find(off, "albedo", "albedo")?;
    for tag in ["mid", "stop", "after"] {
        let (Some(a), Some(b)) = (find(off, tag, "full")?, find(on, tag, "full")?) else {
            println!("{tag} missing picture");
            continue;
        };
        let depth = find(off, tag, "depth")?;
        let show = |label: &str, mask| -> Result {
            let row = darker(&a, &b, depth.as_deref(), alb.as_deref(), mask, None)?;
            println!("{tag}{label} {}", genos_json::encode(&row));
            Ok(())
        };
        if let Some(m) = &normal {
            show(" axis", Some((m, true)))?;
            show(" slanted", Some((m, false)))?;
            show(" all", None)?;
        } else {
            show("", None)?;
        }
    }
    Ok(())
}
