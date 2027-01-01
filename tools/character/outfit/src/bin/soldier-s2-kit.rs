use genos_character_outfit::{args, kit, option, save, Body, Result, Value};
fn main() -> Result {
    let help="soldier-s2-kit PART DOCUMENT OUT [--finish SCALE]\nPART is trousers, boots, coat, gloves, hair, helmet, eyewear, armour, belt, knee_pads, armour_parts, budget_fill, hair_rim, coat_rim or knee_pads_redo.";
    let Some(mut a) = args(help) else {
        return Ok(());
    };
    let finish = option(&mut a, "--finish", 0.)?;
    let [name, path, out] = a.as_slice() else {
        return Err(help.into());
    };
    let commands = kit::build(&Body::load(path)?, name, finish)?;
    println!("{name}: {} commands", commands.len());
    save(out, &Value::Array(commands))
}
