use genos_character_outfit::sheet::Sheet;
use genos_character_outfit::{
    args, fs, json, kit, mesh, option, read, Body, Path, PathBuf, Result, MESH_DO,
};
use std::process::Command;
fn main() -> Result {
    let Some(mut a) = args("soldier-s2-pairs [--out ../soldier/s2] (from genos-debug/s2)") else {
        return Ok(());
    };
    let out = option(&mut a, "--out", PathBuf::from("../soldier/s2"))?;
    if !a.is_empty() {
        return Err("unexpected argument".into());
    }
    fs::create_dir_all(&out)?;
    for (part, stem, snap, views, labels) in [
        (
            "coat",
            "coat",
            "006_03_coat_fix_body_1_c0",
            vec![(0, 1.3, 0.05, 0.3), (35, 1.3, 0.05, 0.3)],
            [
                "BEFORE: push falloff 0.02 m, bumps over the clavicle ridge",
                "AFTER: offset 20 mm, falloff 0.09 m (coat alone)",
            ],
        ),
        (
            "helmet",
            "helm",
            "018_06_helmet_c0",
            vec![
                (0, 1.66, 0.06, 0.15),
                (35, 1.66, 0.06, 0.15),
                (90, 1.66, 0.04, 0.15),
            ],
            [
                "BEFORE: offset shell of the head faces (jagged rim, follows the skull)",
                "AFTER: quad-sphere dome, high-cut rim, chin strap, shroud, rails",
            ],
        ),
        (
            "eyewear",
            "eye",
            "028_07_eyewear_c0",
            vec![(0, 1.67, 0.1, 0.1), (50, 1.67, 0.1, 0.1)],
            [
                "BEFORE: offset shell of the eye faces (a mask into the eye insets)",
                "AFTER: wrapped lens, nose cut-out, temple arms",
            ],
        ),
    ] {
        let doc = format!("b_{stem}.json");
        fs::copy(format!("snaps/{snap}.snap"), &doc)?;
        let steps = if part == "coat" {
            coat(&doc)?
        } else {
            kit::build(&Body::load(&doc)?, part, 0.)?
        };
        for chunk in steps.chunks(1000) {
            mesh(MESH_DO, &doc, &json!(chunk), true)?;
        }
        let mut sheet = Sheet::new(views.len() * 450, 900, [0; 3]);
        for (prefix, input, y, color, label) in [
            ("pb", doc.as_str(), 0, [255, 80, 80], labels[0]),
            ("pa", "dressed.json", 450, [80, 255, 80], labels[1]),
        ] {
            let mut cmds = vec![];
            for (i, (yaw, cy, cz, extent)) in views.iter().enumerate() {
                let mut cmd = json!({"command":"render_view","yaw":yaw,"center":[0,cy,cz],"extent":extent,"size":700,"png":format!("{prefix}_{stem}_{i}.png")});
                if part == "coat" && y > 0 {
                    cmd["part"] = json!("coat");
                }
                cmds.push(cmd);
            }
            mesh(MESH_DO, input, &json!(cmds), false)?;
            for i in 0..views.len() {
                sheet.paste(
                    &Sheet::load(format!("{prefix}_{stem}_{i}.png"))?,
                    [450 * i, y],
                    [450; 2],
                );
            }
            sheet.text([10, y + 10], label, color);
        }
        sheet.write(out.join(format!("pair_{part}.png")))?;
        fs::remove_file(&doc)?;
        let history = format!("{doc}.history.json");
        if Path::new(&history).exists() {
            fs::remove_file(history)?;
        }
    }
    println!("pairs written");
    Ok(())
}
fn coat(doc: &str) -> Result<Vec<serde_json::Value>> {
    let status = Command::new("cargo")
        .args([
            "run",
            "-q",
            "--release",
            "-p",
            "genos-character",
            "--bin",
            "layer-gaps",
            "--",
            doc,
            "body",
            "coat",
            "--min",
            "0.012",
            "--radius",
            "0.02",
            "--fix",
            "tmp_fix.work",
        ])
        .status()?;
    if !status.success() {
        return Err("coat clearance calculation failed".into());
    }
    let steps = serde_json::from_value(read("tmp_fix.work")?)?;
    fs::remove_file("tmp_fix.work")?;
    Ok(steps)
}
