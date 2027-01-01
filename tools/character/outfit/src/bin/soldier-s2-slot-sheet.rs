use genos_character_outfit::sheet::Sheet;
use genos_character_outfit::{
    args, bounds, json, mesh, option, read, slots, Body, Result, MESH_DO,
};
fn main() -> Result {
    let Some(mut a) = args("soldier-s2-slot-sheet DOCUMENT OUT [--mesh-do PATH]") else {
        return Ok(());
    };
    let binary = option(&mut a, "--mesh-do", MESH_DO.to_owned())?;
    let [input, out] = &a[..] else {
        return Err("expected document out".into());
    };
    let doc = read(input)?;
    let body = Body::parse(&doc)?;
    let names = slots(&doc, false)?;
    let mut c = vec![];
    for (i, (_, part)) in names.iter().enumerate() {
        let pts: Vec<_> = body.tree(part)?.iter().map(|&v| body.pos[v]).collect();
        let (lo, hi) = bounds(&pts);
        c.push(json!({"command":"render_view","part":part,"yaw":35,"size":500,"center":(lo+hi)*0.5,"extent":(hi-lo).max_element()*0.6+0.01,"png":format!("slot_{i:02}.png")}));
    }
    mesh(&binary, input, &json!(c), false)?;
    let mut sheet = Sheet::new(1500, names.len().div_ceil(5) * 300, [0; 3]);
    for (i, (slot, part)) in names.iter().enumerate() {
        let x = i % 5 * 300;
        let y = i / 5 * 300;
        sheet.paste(&Sheet::load(format!("slot_{i:02}.png"))?, [x, y], [300; 2]);
        sheet.text([x + 6, y + 6], &format!("{slot}: {part}"), [255, 220, 120]);
    }
    println!("{} slot parts", names.len());
    sheet.write(out)
}
