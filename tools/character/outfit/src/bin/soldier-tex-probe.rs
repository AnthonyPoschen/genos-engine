use genos_character_outfit::sheet::Sheet;
use genos_character_outfit::tex::{config, uvs, Ownership, Raster};
use genos_character_outfit::tops::strings;
use genos_character_outfit::{
    args, flag, list, num, option, percentile, read, BTreeMap, BTreeSet, Body, HashSet, Path,
    Result,
};
fn main() -> Result {
    let Some(mut a)=args("soldier-tex-probe DOC BAKE_DIR ATLAS [--config PATH] [--channel ao|rough|metal|luma] [--top 25] [--prefix PREFIX] [--check-mounts]")else{return Ok(())};
    let cfg = config(&mut a)?;
    let channel = option(&mut a, "--channel", String::from("ao"))?;
    let top = option(&mut a, "--top", 25usize)?;
    let prefix = option(&mut a, "--prefix", String::new())?;
    let check = flag(&mut a, "--check-mounts");
    let [path, bake, atlas] = &a[..] else {
        return Err("expected doc bake_dir atlas".into());
    };
    if check && (atlas != "kit" || channel != "ao") {
        return Err("--check-mounts requires kit and --channel ao".into());
    }
    let doc = read(path)?;
    let body = Body::parse(&doc)?;
    let owners = Ownership::new(&body)?;
    let lows: HashSet<_> = list(&cfg["runs"])?
        .iter()
        .filter(|r| r["atlas"] == *atlas)
        .flat_map(|r| strings(&r["low"]))
        .collect();
    let faces: Vec<_> = (0..body.faces.len())
        .filter(|&i| {
            lows.contains(if owners.owners[i].is_none() {
                "body"
            } else {
                owners.root(i)
            })
        })
        .collect();
    let map = if channel == "luma" { "albedo" } else { "orm" };
    let image = Sheet::load(Path::new(bake).join(format!("{prefix}{atlas}_{map}.png")))?;
    if image.width != image.height {
        return Err("expected square atlas".into());
    }
    let raster = Raster::new(&body, &faces, &uvs(&doc)?, image.width, None)?;
    let mut acc = BTreeMap::<&str, Vec<f64>>::new();
    for (&k, pixel) in raster.owner.iter().zip(image.rgb.as_chunks::<3>().0) {
        if k == usize::MAX {
            continue;
        }
        let [r, g, b] = [pixel[0], pixel[1], pixel[2]].map(|v| f64::from(v) / 255.);
        let value = match channel.as_str() {
            "ao" => r,
            "rough" => g,
            "metal" => b,
            "luma" => 0.3 * r + 0.59 * g + 0.11 * b,
            _ => return Err("unknown channel".into()),
        };
        acc.entry(owners.owners[k].as_deref().unwrap_or("None"))
            .or_default()
            .push(value);
    }
    let mut rows: Vec<_> = acc
        .into_iter()
        .map(|(part, values)| {
            (
                part,
                values.len(),
                values.iter().sum::<f64>() / num(values.len()),
                percentile(values, 0.1),
            )
        })
        .collect();
    rows.sort_by(|a, b| a.2.total_cmp(&b.2));
    for (part, n, mean, p10) in rows.iter().take(top) {
        println!("{part:32} texels {n:8}  mean {mean:.3}  p10 {p10:.3}");
    }
    if check {
        let mut mounts = BTreeSet::new();
        for slot in list(&doc["mesh"]["slots"])?
            .iter()
            .filter(|s| s["optional"] == true)
        {
            for o in list(&slot["options"])? {
                mounts
                    .extend(strings(&o["hides"]).filter(|s| {
                        s.starts_with("armour_under_") || s.starts_with("belt_under_")
                    }));
            }
        }
        if mounts.is_empty() {
            return Err("No removable kit mounts in this mesh".into());
        }
        let failed: Vec<_> = mounts
            .iter()
            .copied()
            .filter(|s| !rows.iter().any(|r| r.0 == *s && r.2 > 0.1))
            .collect();
        println!("{} mounts, {} dark or unmapped", mounts.len(), failed.len());
        if !failed.is_empty() {
            return Err(failed.join(", ").into());
        }
    }
    Ok(())
}
