use genos_character_outfit::sheet::Sheet;
use genos_character_outfit::{args, json, list, read, save, Result};
fn main() -> Result {
    let Some(a) = args("soldier-s2-work init BODY OUT | chunk STEPS | views OUT") else {
        return Ok(());
    };
    match a.as_slice() {
        [op, body, out] if op == "init" => {
            let mut doc = read(body)?;
            doc["key"] = json!("5e2a7c41d09b3f68");
            save(out, &doc)?;
        }
        [op, path] if op == "chunk" => {
            let base = path
                .strip_suffix(".json")
                .ok_or("expected .json step list")?;
            for (k, c) in list(&read(path)?)?.chunks(1000).enumerate() {
                save(format!("{base}_c{k}.json"), &json!(c))?;
            }
        }
        [op, out] if op == "views" => {
            let mut sheet = Sheet::new(1800, 450, [0; 3]);
            for i in 0..4 {
                sheet.paste(&Sheet::load(format!("v_{i}.png"))?, [450 * i, 0], [450; 2]);
            }
            sheet.write(out)?;
        }
        _ => return Err("expected init, chunk or views".into()),
    }
    Ok(())
}
