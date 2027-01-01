use genos_character_outfit::sheet::Sheet;
use genos_character_outfit::{args, fs, json, list, mesh, read, Path, Result, Value, MESH_DO};
use std::process::Command;
type View = (String, Value, Vec<String>);
fn gate(doc: &str) -> Result<Value> {
    let output = format!("{doc}.contact.json");
    let status = Command::new("cargo")
        .args([
            "run",
            "--release",
            "-q",
            "-p",
            "genos-character-outfit",
            "--bin",
            "soldier-s2-contact",
            "--",
            doc,
            "--json",
            &output,
        ])
        .output()?;
    if !status.status.success()
        && (status.status.code() != Some(1)
            || !String::from_utf8_lossy(&status.stdout).contains("contact: "))
    {
        return Err(String::from_utf8_lossy(&status.stderr).to_string().into());
    }
    read(output)
}
fn label(rows: &Value, items: &[String]) -> Result<String> {
    let rows = list(rows)?;
    let mut labels = vec![];
    for item in items {
        let row = rows
            .iter()
            .find(|r| r["item"] == *item && r["missing"] != true);
        let text = match row {
            None => "none".to_owned(),
            Some(r) if r["facing"] == 0 => "FAIL no mounting face".to_owned(),
            Some(r) => format!(
                "{} {:.0}% <=2mm, max {:.1} mm",
                if r["pass"] == true { "ok" } else { "FAIL" },
                r["share"].as_f64().ok_or("missing share")? * 100.,
                r["max_mm"].as_f64().ok_or("missing max")?
            ),
        };
        labels.push(format!("{item}: {text}"));
    }
    Ok(labels.join("  |  "))
}
fn render(doc: &str, prefix: &str, views: &[View]) -> Result {
    let mut cmds = vec![];
    for (name, fields, _) in views {
        let mut c = fields.clone();
        c["command"] = json!("render_view");
        c["size"] = json!(384);
        c["png"] = json!(format!("{prefix}_{name}.png"));
        cmds.push(c);
    }
    if mesh(MESH_DO, doc, &json!(cmds), false).is_err() {
        for c in &mut cmds {
            c.as_object_mut()
                .ok_or("invalid view")?
                .remove("hide_slots");
        }
        mesh(MESH_DO, doc, &json!(cmds), false)?;
    }
    Ok(())
}
fn main() -> Result {
    let Some(a) = args("soldier-s2-contact-pairs BEFORE AFTER OUTDIR TAG") else {
        return Ok(());
    };
    let [before, after, dir, tag] = &a[..] else {
        return Err("expected before after outdir tag".into());
    };
    let views: Vec<View> = serde_json::from_str(include_str!("../../recipes/views.json"))?;
    let sheets: Vec<(String, Vec<String>)> =
        serde_json::from_str(include_str!("../../recipes/sheets.json"))?;
    fs::create_dir_all(dir)?;
    let rb = gate(before)?;
    let ra = gate(after)?;
    render(before, "pb", &views)?;
    render(after, "pa", &views)?;
    let path = |name: &str| Path::new(dir).join(format!("{tag}_{name}.png"));
    for (name, _, items) in &views {
        let mut pair = Sheet::new(768, 444, [0; 3]);
        for (prefix, x) in [("pb", 0), ("pa", 384)] {
            pair.paste(
                &Sheet::load(format!("{prefix}_{name}.png"))?,
                [x, 60],
                [384; 2],
            );
        }
        pair.text(
            [8, 6],
            &format!("BEFORE: {}", label(&rb, items)?),
            [255, 110, 110],
        );
        pair.text(
            [8, 30],
            &format!("AFTER:  {}", label(&ra, items)?),
            [120, 255, 120],
        );
        pair.write(path(name))?;
    }
    for (sheet, names) in &sheets {
        let mut image = Sheet::new(768, 444 * names.len(), [0; 3]);
        for (i, name) in names.iter().enumerate() {
            image.paste(&Sheet::load(path(name))?, [0, 444 * i], [768, 444]);
        }
        image.write(path(&format!("sheet_{sheet}")))?;
    }
    println!("{} pairs and {} sheets in {dir}", views.len(), sheets.len());
    Ok(())
}
