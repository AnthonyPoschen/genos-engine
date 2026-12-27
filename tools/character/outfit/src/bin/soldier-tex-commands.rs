use genos_character_outfit::tex::config;
use genos_character_outfit::{args, json, option, Result};
fn main() -> Result {
    let Some(mut a) = args("soldier-tex-commands MAPS_DIR [--prefix PREFIX] [--config PATH]")
    else {
        return Ok(());
    };
    let prefix = option(&mut a, "--prefix", String::new())?;
    let cfg = config(&mut a)?;
    let [dir] = &a[..] else {
        return Err("expected maps dir".into());
    };
    let mut cmds = vec![];
    for part in cfg
        .order
        .get("part_materials")
        .ok_or("missing part_materials")?
    {
        cmds.push(json!({"command":"set_part_material","name":part,"material":cfg["part_materials"][part],"quiet":true}));
    }
    for part in cfg.order.get("atlas_roots").ok_or("missing atlas_roots")? {
        let atlas = cfg["atlas_roots"][part].as_str().ok_or("missing atlas")?;
        cmds.push(json!({"command":"set_texture","part":part,"path":format!("{dir}/{prefix}{atlas}_albedo.png"),"quiet":true}));
    }
    cmds.push(json!({"command":"describe"}));
    println!("{}", json!(cmds));
    Ok(())
}
