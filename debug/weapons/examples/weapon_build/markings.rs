use super::{
    json,
    model::{num, Model},
    Value,
};
use num_traits::ToPrimitive;

fn rounded(x: f64) -> f64 {
    format!("{x:.7}").parse().unwrap_or(x)
}

impl Model {
    fn glyphs(&self, text: &str, outward: f64, z: f64, y: f64, height: f64) -> Vec<[f64; 4]> {
        let pixel = height / 7.;
        let mut start = z + outward * text.len().to_f64().unwrap_or_default() * 6. * pixel / 2.;
        let mut result = Vec::new();
        for ch in text.chars() {
            if let Some(rows) = self.font[ch.to_string()].as_array() {
                for (row, line) in rows.iter().enumerate() {
                    for (col, bit) in line.as_str().unwrap_or_default().bytes().enumerate() {
                        if bit == b'1' {
                            let a = start - col.to_f64().unwrap_or_default() * pixel * outward;
                            let b = a - pixel * outward;
                            let bottom = y + (6 - row).to_f64().unwrap_or_default() * pixel;
                            result.push([a.min(b), a.max(b), bottom, bottom + pixel]);
                        }
                    }
                }
            }
            start -= 6. * pixel * outward;
        }
        result
    }
    pub fn stamp(&mut self, part: &str, p: &Value) -> super::Result<()> {
        let (x, outward, depth) = (num(&p["x_face"]), num(&p["outward"]), num(&p["depth"]));
        let (a, b) = (x - depth * 0.5 * outward, x + depth * outward);
        for [z0, z1, y0, y1] in self.glyphs(
            p["text"].as_str().ok_or("expected str")?,
            outward,
            num(&p["z0"]),
            num(&p["y0"]),
            num(&p["height"]),
        ) {
            self.cuboid(part, [a.min(b), y0, z0], [a.max(b), y1, z1]);
        }
        Ok(())
    }
    pub fn engrave(&mut self, p: &Value) -> super::Result<()> {
        let (x, outward, height) = (num(&p["x_face"]), num(&p["outward"]), num(&p["height"]));
        let cell = height / 14.;
        let mut glyphs: Vec<[f64; 4]> = serde_json::from_value(p["rects"].clone())?;
        for line in p["texts"].as_array().ok_or("expected array")? {
            glyphs.extend(self.glyphs(
                line[0].as_str().ok_or("expected str")?,
                outward,
                num(&line[1]),
                num(&line[2]),
                height,
            ));
        }
        let nodes = |axis: usize| {
            let lo = glyphs.iter().map(|r| r[axis]).fold(f64::INFINITY, f64::min) - 2. * cell;
            let hi = glyphs
                .iter()
                .map(|r| r[axis + 1])
                .fold(f64::NEG_INFINITY, f64::max)
                + 2. * cell;
            let count = ((hi - lo) / cell).ceil().to_usize().unwrap_or_default();
            let centre = lo + count.to_f64().unwrap_or_default() * cell / 2.;
            let positions = (0..=count)
                .map(|i| {
                    centre
                        + (i.to_f64().unwrap_or_default() - count.to_f64().unwrap_or_default() / 2.)
                            * cell
                })
                .collect::<Vec<_>>();
            (count, centre, positions)
        };
        let (ny, yc, ys) = nodes(2);
        let (nz, zc, zs) = nodes(0);
        let sheet = format!(
            "{}_engraving",
            p["face_part"].as_str().ok_or("expected str")?
        );
        let fill = format!("{sheet}_fill");
        self.add(&sheet,json!({"kind":"grid","width":rounded(ny.to_f64().unwrap_or_default()*cell),"depth":rounded(nz.to_f64().unwrap_or_default()*cell),"cells_x":ny,"cells_z":nz}),[x,yc,zc],json!([0,0,-90.*outward]));
        let mut corners = vec![vec![0; nz + 1]; ny + 1];
        for (i, y) in ys.windows(2).enumerate() {
            for (j, z) in zs.windows(2).enumerate() {
                let cy = f64::midpoint(y[0], y[1]);
                let cz = f64::midpoint(z[0], z[1]);
                if glyphs
                    .iter()
                    .any(|r| r[0] <= cz && cz <= r[1] && r[2] <= cy && cy <= r[3])
                {
                    for row in &mut corners[i..=i + 1] {
                        row[j] += 1;
                        row[j + 1] += 1;
                    }
                }
            }
        }
        self.commands
            .push(json!({"command":"select_mode","mode":"vertex"}));
        let eps = cell * 0.25;
        for threshold in [1, 4] {
            for (i, row) in corners.iter().enumerate() {
                let mut j = 0;
                while j <= nz {
                    if row[j] < threshold {
                        j += 1;
                        continue;
                    }
                    let first = j;
                    while j <= nz && row[j] >= threshold {
                        j += 1;
                    }
                    self.commands
                        .push(json!({"command":"select","by":"box","op":"set",
 "min":[rounded(x-0.00001),rounded(ys[i]-eps),rounded(zs[first]-eps)],
 "max":[rounded(x+0.00001),rounded(ys[i]+eps),rounded(zs[j-1]+eps)]}));
                    let command = if threshold == 4 {
                        json!({"command":"select_move","delta":[rounded(-outward*num(&p["depth"])),0,0]})
                    } else if self.parts.insert(fill.clone()) {
                        json!({"command":"add_part","name":fill,"parent":sheet})
                    } else {
                        json!({"command":"part_add_verts","name":fill})
                    };
                    self.commands.push(command);
                }
            }
        }
        self.commands
            .push(json!({"command":"select_mode","mode":"face"}));
        Ok(())
    }
}
