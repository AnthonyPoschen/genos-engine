use genos_scene::water::{GerstnerWave, RiverPoint, Water, WaterAppearance, WidePos};

fn number<T: std::str::FromStr>(word: &str) -> Result<T, String> {
    word.parse().map_err(|_| format!("bad water number {word}"))
}

pub(super) fn add(water: &mut Water, words: &[&str]) -> Result<(), String> {
    match words {
        ["ocean", level, depth, rest @ ..] => {
            let (rows, []) = rest.as_chunks::<6>() else {
                return Err(
                    "each ocean wave needs dx dz amplitude wavelength speed steepness".into(),
                );
            };
            let mut waves = Vec::with_capacity(rows.len());
            for [x, z, amplitude, wavelength, speed, steepness] in rows {
                waves.push(GerstnerWave {
                    direction: [number(x)?, number(z)?],
                    amplitude: number(amplitude)?,
                    wavelength: number(wavelength)?,
                    speed: number(speed)?,
                    steepness: number(steepness)?,
                });
            }
            water.add_ocean(number(level)?, number(depth)?, waves)?;
        }
        ["lake", level, depth, rest @ ..] => {
            let (rows, []) = rest.as_chunks::<2>() else {
                return Err("each lake vertex needs x z".into());
            };
            let mut polygon = Vec::with_capacity(rows.len());
            for [x, z] in rows {
                polygon.push([number(x)?, number(z)?]);
            }
            water.add_lake(polygon, number(level)?, number(depth)?)?;
        }
        ["river", rest @ ..] => {
            let (rows, []) = rest.as_chunks::<6>() else {
                return Err("each river point needs x y z width depth speed".into());
            };
            let mut points = Vec::with_capacity(rows.len());
            for [x, y, z, width, depth, speed] in rows {
                points.push(RiverPoint {
                    center: WidePos::new(number(x)?, number(y)?, number(z)?),
                    width: number(width)?,
                    depth: number(depth)?,
                    speed: number(speed)?,
                });
            }
            water.add_river(points)?;
        }
        ["appearance", region, r, g, b, clarity] => {
            water.set_appearance(
                number(region)?,
                WaterAppearance {
                    color: [number(r)?, number(g)?, number(b)?],
                    clarity: number(clarity)?,
                },
            )?;
        }
        ["appearance", ..] => return Err("water appearance needs region r g b clarity".into()),
        ["ocean" | "lake", ..] => return Err("water needs a surface level and depth".into()),
        _ => return Err("water needs ocean, lake, river or appearance".into()),
    }
    Ok(())
}
