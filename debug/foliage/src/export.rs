use genos_foliage::{
    catalogue::{recipe, SPECIES},
    procedural::{Detail, Habit},
};
use std::io::{self, Write};

fn channel(v: f32) -> u8 {
    let linear = f64::from(v.clamp(0., 1.));
    let srgb = if linear <= 0.003_130_8 {
        linear * 12.92
    } else {
        1.055 * linear.powf(1. / 2.4) - 0.055
    };
    // The exporter groups triangles by pigment. Bound the number of bark materials.
    u8::try_from(genos_math::floor_i32(srgb * 15. + 0.5)).unwrap_or_default() * 17
}

pub fn plant(id: usize, seed: Option<u32>) -> Result<(), String> {
    let mut base = *recipe(id).ok_or_else(|| format!("unknown recipe {id}"))?;
    let name = SPECIES
        .iter()
        .find(|species| species.bases.contains(&base))
        .map_or(base.kind.name(), |species| species.name);
    if let Some(seed) = seed {
        base.seed = seed;
    }
    let mesh = base.generate().mesh(Detail::Source);
    let mut out = io::BufWriter::new(io::stdout().lock());
    let mut solid = Vec::new();
    write!(
        out,
        r#"{{"name":"{name}","id":{id},"seed":{},"triangles":["#,
        base.seed
    )
    .map_err(|e| e.to_string())?;
    for (i, (points, color)) in mesh
        .vertices
        .as_chunks::<3>()
        .0
        .iter()
        .zip(mesh.colors.as_chunks::<3>().0)
        .enumerate()
    {
        if base.habit == Some(Habit::Almond) && points.iter().all(|p| p[0].hypot(p[2]) < 0.04) {
            solid.push(i);
        }
        let rgb = color[0].map(channel);
        let comma = if i == 0 { "" } else { "," };
        write!(
            out,
            "{comma}[{rgb:?},{:?},{:?},{:?}]",
            points[0], points[1], points[2]
        )
        .map_err(|e| e.to_string())?;
    }
    writeln!(out, r#"],"solid":{solid:?}}}"#)
        .and_then(|()| out.flush())
        .map_err(|e| e.to_string())
}
