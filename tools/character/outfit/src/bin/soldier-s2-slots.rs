use genos_character_outfit::{args, fs, Result};
fn main() -> Result {
    let help = "soldier-s2-slots OUT";
    let Some(a) = args(help) else { return Ok(()) };
    let [out] = a.as_slice() else {
        return Err(help.into());
    };
    fs::write(out, include_str!("../../recipes/slots.json"))?;
    println!("20 slots");
    Ok(())
}
