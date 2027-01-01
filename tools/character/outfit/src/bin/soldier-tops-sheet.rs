use genos_character_outfit::sheet::Sheet;
use genos_character_outfit::tops::{array, wear, TOOL};
use genos_character_outfit::{
    args, fs, json, list, mesh, option, read, replies, save, BTreeMap, Body, Path, Result,
};
fn color(binary: &str, work: &str, base: &str, groups: &str) -> Result<String> {
    let path = format!("{base}_work.json");
    mesh(binary, work, &json!({"command":"save","path":path}), false)?;
    fs::remove_file(work)?;
    let mut doc = read(&path)?;
    let body = Body::parse(&doc)?;
    let names: Vec<_> = groups.split(',').collect();
    let entries = array(&mut doc["mesh"]["groups"]["list"])?;
    entries.retain(|g| !names.contains(&g[0].as_str().unwrap_or("")));
    for name in names {
        if body.parts.contains_key(name) {
            let vertices: Vec<_> = body.tree(name)?.iter().map(|&v| [v, 1]).collect();
            entries.push(json!([name, vertices, null]));
        }
    }
    save(&path, &doc)?;
    Ok(path)
}
fn main() -> Result {
    let Some(mut a)=args("soldier-tops-sheet DOC SHEET 'LABEL|WEAR|POSE|YAW|CX,CY,CZ|EXTENT[|PITCH]' ... [--clips PATH] [--cols 4] [--tile 192] [--mesh-do PATH] [--groups PART,...]")else{return Ok(())};
    let clips = option(
        &mut a,
        "--clips",
        String::from("genos-debug/soldier/tops/posed/pose_clips.json"),
    )?;
    let cols = option(&mut a, "--cols", 4usize)?;
    let tile = option(&mut a, "--tile", 192usize)?;
    let binary = option(&mut a, "--mesh-do", TOOL.to_owned())?;
    let groups = option(&mut a, "--groups", String::new())?;
    let [input, sheet, views @ ..] = &a[..] else {
        return Err("expected doc sheet views".into());
    };
    if views.is_empty() || cols == 0 || tile == 0 {
        return Err("invalid sheet".into());
    }
    let table = read(clips)?;
    let mut cmds = vec![];
    for key in ["normal", "extreme", "production"] {
        cmds.extend_from_slice(list(&table[key]).unwrap_or_default());
    }
    let slots = replies(&mesh(&binary, input, &json!([{"command":"slots"}]), false)?)?;
    let mut defaults = BTreeMap::new();
    for slot in list(&slots[0])? {
        defaults.insert(
            slot["name"].as_str().ok_or("unnamed slot")?.to_owned(),
            slot["default"].as_str().unwrap_or("none").to_owned(),
        );
    }
    let base = Path::new(sheet)
        .with_extension("")
        .to_string_lossy()
        .into_owned();
    let mut tiles = vec![];
    for (i, view) in views.iter().enumerate() {
        let fields: Vec<_> = view.split('|').collect();
        let [label, wearing, pose, yaw, center, extent, ref extra @ ..] = fields[..] else {
            return Err("invalid view".into());
        };
        let mut choice = defaults.clone();
        if wearing != "-" {
            choice.extend(wear(wearing.split('+'), true)?);
        }
        for (slot, opt) in choice {
            cmds.push(json!({"command":"set_active","slot":slot,"option":opt}));
        }
        let png = format!("{base}_{i:02}.png");
        let center = center
            .split(',')
            .map(str::parse::<f64>)
            .collect::<std::result::Result<Vec<_>, _>>()?;
        let mut cmd = json!({"command":"render_view","size":tile*2,"yaw":yaw.parse::<f64>()?,"pitch":extra.first().unwrap_or(&"8").parse::<f64>()?,"center":center,"extent":extent.parse::<f64>()?,"png":png,"worn":true});
        if !groups.is_empty() {
            cmd["groups"] = json!(groups.split(',').collect::<Vec<_>>());
        }
        if pose != "rest" {
            cmd["clip"] = json!(pose);
            cmd["time"] = json!(0);
        }
        cmds.push(cmd);
        tiles.push((label, png));
    }
    let mut work = format!("{base}_work.gmesh");
    fs::copy(input, &work)?;
    if !groups.is_empty() {
        work = color(&binary, &work, &base, &groups)?;
    }
    let path = format!("{base}_commands.json");
    save(&path, &json!(cmds))?;
    let output = std::process::Command::new(binary)
        .args([&work, &path, "--no-save"])
        .output()?;
    fs::remove_file(work)?;
    fs::remove_file(path)?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).to_string().into());
    }
    let mut image = Sheet::new(
        tile * cols,
        tiles.len().div_ceil(cols) * (tile + 14),
        [255; 3],
    );
    for (i, (label, path)) in tiles.into_iter().enumerate() {
        let im = Sheet::load(&path)?;
        let largest = im.width.max(im.height).max(tile);
        let thumb_width = im.width * tile / largest;
        let thumb_height = im.height * tile / largest;
        let x = i % cols * tile;
        let y = i / cols * (tile + 14);
        image.paste(
            &im,
            [x + (tile - thumb_width) / 2, y + 14],
            [thumb_width, thumb_height],
        );
        image.text([x + 3, y + 1], label, [0; 3]);
        fs::remove_file(path)?;
    }
    image.write(sheet)?;
    println!("sheet {}x{}: {sheet}", image.width, image.height);
    Ok(())
}
