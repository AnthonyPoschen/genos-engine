use genos_character_outfit::sheet::Sheet;
use genos_character_outfit::{args, num, option, Result};
use num_traits::ToPrimitive;
fn read_item(path: &str) -> Result<Sheet> {
    let Some((path, rect)) = path.rsplit_once('@') else {
        return Sheet::load(path);
    };
    let im = Sheet::load(path)?;
    let values = rect
        .split(',')
        .map(str::parse::<f64>)
        .collect::<std::result::Result<Vec<_>, _>>()?;
    if values.len() != 4 {
        return Err("expected x0,y0,x1,y1".into());
    }
    let mut crop = [0; 4];
    for (i, v) in values.iter().enumerate() {
        crop[i] = (v * num(if i % 2 == 0 { im.width } else { im.height }))
            .to_usize()
            .ok_or("invalid crop")?;
    }
    im.crop(crop)
}
fn main() -> Result {
    let Some(mut a)=args("soldier-tex-sheet OUT [--cols 4] [--width 768] [--title TEXT] LABEL=PATH[@x0,y0,x1,y1] ... (fractional crop)")else{return Ok(())};
    let cols = option(&mut a, "--cols", 4usize)?;
    let width = option(&mut a, "--width", 768usize)?;
    let title = option(&mut a, "--title", String::new())?;
    let [out, items @ ..] = &a[..] else {
        return Err("expected output and items".into());
    };
    if items.is_empty() || cols == 0 || cols > width {
        return Err("invalid sheet dimensions".into());
    }
    let cell = width / cols;
    let mut cells = vec![];
    let mut height = 0;
    for item in items {
        let (label, path) = item.split_once('=').ok_or("expected LABEL=PATH")?;
        let im = read_item(path)?;
        let h = im.height * cell / im.width;
        height = height.max(h);
        cells.push((label, im, h));
    }
    let top = if title.is_empty() { 0 } else { 18 };
    let mut sheet = Sheet::new(
        cell * cols,
        top + items.len().div_ceil(cols) * (height + 14),
        [24, 24, 28],
    );
    sheet.text([4, 3], &title, [255; 3]);
    for (i, (label, im, h)) in cells.iter().enumerate() {
        let x = i % cols * cell;
        let y = top + i / cols * (height + 14);
        sheet.paste(im, [x, y + 14], [cell, *h]);
        sheet.text([x + 3, y + 1], label, [255, 230, 120]);
    }
    sheet.write(out)?;
    println!("{out} ({}, {})", sheet.width, sheet.height);
    Ok(())
}
