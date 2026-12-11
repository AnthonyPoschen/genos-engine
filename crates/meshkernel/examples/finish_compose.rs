//! `finish_compose STEM WEAR DIRT [--out OUT_STEM] [--compare]`: compose the
//! colour and ORM maps of the baked mesh at `STEM` (`STEM_albedo_clean.png`,
//! `STEM_orm_clean.png`, `STEM_finish.png`, `STEM_materials.json`) at a weapon
//! finish, as the viewer does (`genos_meshkernel::finish::compose`).
//!
//! `--out` writes `OUT_STEM_albedo.png` and `OUT_STEM_orm.png`. `--compare`
//! prints the share of covered texels whose metallic or roughness differs by
//! more than a quarter, and whose colour differs by more than 24 levels, from
//! the baked `STEM_albedo.png` and `STEM_orm.png`: run it at the finish the
//! bake used (the `.weapon` `finish`) to check the layers against the bake.

use std::process::ExitCode;

fn read(path: &str) -> Result<(u32, u32, Vec<u8>), String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{path}: {e}"))?;
    let image = genos_load::decode_image(&bytes).map_err(|e| format!("{path}: {e}"))?;
    Ok((image.width, image.height, image.pixels))
}

fn rgb(rgba: &[u8]) -> Vec<u8> {
    rgba.chunks(4).flat_map(|p| [p[0], p[1], p[2]]).collect()
}

fn run() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() < 3 || args.iter().any(|a| a == "-h" || a == "--help") {
        return Err("usage: finish_compose STEM WEAR DIRT [--out OUT_STEM] [--compare]".into());
    }
    let stem = &args[0];
    let wear: f64 = args[1].parse().map_err(|_| "WEAR is a number from 0 to 1")?;
    let dirt: f64 = args[2].parse().map_err(|_| "DIRT is a number from 0 to 1")?;
    let (w, h, albedo) = read(&format!("{stem}_albedo_clean.png"))?;
    let (_, _, orm) = read(&format!("{stem}_orm_clean.png"))?;
    let (_, _, finish) = read(&format!("{stem}_finish.png"))?;
    let legend = std::fs::read_to_string(format!("{stem}_materials.json")).map_err(|e| format!("{stem}_materials.json: {e}"))?;
    let materials = genos_meshkernel::finish::legend_materials(&legend)?;
    let (colour, orm_out) = genos_meshkernel::finish::compose(&albedo, &orm, &finish, &materials, wear, dirt)?;
    if let Some(at) = args.iter().position(|a| a == "--out") {
        let out = args.get(at + 1).ok_or("--out needs OUT_STEM")?;
        let size = usize::try_from(w).map_err(|e| e.to_string())?;
        if w != h {
            return Err("the maps are not square".into());
        }
        genos_meshkernel::build_asset::write_png(std::path::Path::new(&format!("{out}_albedo.png")), &rgb(&colour), size)?;
        genos_meshkernel::build_asset::write_png(std::path::Path::new(&format!("{out}_orm.png")), &rgb(&orm_out), size)?;
        println!("wrote {out}_albedo.png {out}_orm.png");
    }
    if args.iter().any(|a| a == "--compare") {
        let (_, _, baked_albedo) = read(&format!("{stem}_albedo.png"))?;
        let (_, _, baked_orm) = read(&format!("{stem}_orm.png"))?;
        let (mut covered, mut orm_off, mut colour_off) = (0_u64, 0_u64, 0_u64);
        for k in 0..finish.len() / 4 {
            if finish[k * 4 + 3] == 0 {
                continue;
            }
            covered += 1;
            let o = |v: &[u8], c: usize| i32::from(v[k * 4 + c]);
            if (o(&orm_out, 1) - o(&baked_orm, 1)).abs() > 64 || (o(&orm_out, 2) - o(&baked_orm, 2)).abs() > 64 {
                orm_off += 1;
            }
            if (0..3).any(|c| (o(&colour, c) - o(&baked_albedo, c)).abs() > 24) {
                colour_off += 1;
            }
        }
        let share = |n: u64| if covered == 0 { 0.0 } else { f64::from(u32::try_from(n).unwrap_or(u32::MAX)) / f64::from(u32::try_from(covered).unwrap_or(u32::MAX)) };
        println!("covered {covered}; roughness or metallic off: {:.4}; colour off: {:.4}", share(orm_off), share(colour_off));
    }
    Ok(())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("finish_compose: {e}");
            ExitCode::FAILURE
        }
    }
}
