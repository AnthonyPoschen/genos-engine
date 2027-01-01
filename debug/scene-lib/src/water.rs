use genos_scene::water::{GerstnerWave, RiverPoint, Water, WaterAppearance, WidePos, WindSea};

fn number<T: std::str::FromStr>(word: &str) -> Result<T, String> {
    word.parse().map_err(|_| format!("bad water number {word}"))
}

pub(super) fn add(water: &mut Water, words: &[&str]) -> Result<(), String> {
    match words {
        ["beach", x0, z0, x1, z1, height, r, g, b] => {
            water.set_beach(
                [number(x0)?, number(z0)?, number(x1)?, number(z1)?],
                number(height)?,
                [number(r)?, number(g)?, number(b)?],
            )?;
        }
        ["beach", ..] => return Err("water beach needs x0 z0 x1 z1 height r g b".into()),
        ["tide", amplitude, period, elapsed] => {
            water.set_tide(number(amplitude)?, number(period)?, number(elapsed)?)?;
        }
        ["tide", ..] => return Err("water tide needs amplitude period elapsed".into()),
        ["ocean", level, depth, "wind", speed, heading, fetch] => {
            let wind = WindSea {
                speed: number(speed)?,
                heading_degrees: number(heading)?,
                fetch: number(fetch)?,
            };
            let depth = number(depth)?;
            water.add_ocean(number(level)?, depth, wind.waves(depth)?)?;
        }
        ["ocean", _, _, "wind", ..] => {
            return Err("ocean wind needs speed heading fetch".into());
        }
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
        ["motion", region, rest @ ..] => {
            let (rows, []) = rest.as_chunks::<3>() else {
                return Err("each river pier needs x z radius".into());
            };
            let mut piers = Vec::with_capacity(rows.len());
            for [x, z, radius] in rows {
                piers.push([number(x)?, number(z)?, number(radius)?]);
            }
            water.enable_river_motion(number(region)?, &piers)?;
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
        _ => return Err("water needs ocean, tide, beach, lake, river, motion or appearance".into()),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tide_moves_the_sea_above_a_fixed_bed_and_leaves_lakes_alone() -> Result<(), String> {
        let entry = crate::parse_str(
            "name bay\nkind stress\nwater ocean 3 25\nwater tide 0.75 40 10\n\
             water lake 8 2 0 0 6 0 6 6 0 6\ncheckpoint open 0 1 0 yaw 0\ncheck open mean 1\n",
        )?;
        for (time, expected) in [(0., 3.75), (20., 2.25), (40., 3.75)] {
            let sea = entry
                .water
                .sample(WidePos::new(-10., 3., 0.), time)
                .ok_or("sea")?;
            assert!((sea.surface_y - expected).abs() < 1e-5);
            assert!((sea.surface_y - f64::from(sea.depth) + 22.).abs() < 1e-5);
            let lake = entry
                .water
                .sample(WidePos::new(3., 8., 3.), time)
                .ok_or("lake")?;
            assert_eq!(lake.surface_y, 8.);
        }
        Ok(())
    }

    #[test]
    fn river_motion_uses_existing_regions_and_wet_piers() -> Result<(), String> {
        let source = "water river 0 10 0 12 3 1 100 9 0 12 3 1\n";
        let scene = crate::parse_str(&format!(
            "{source}water motion 0 40 2 1 40 -2 1\nname pass\nkind stress\n\
             checkpoint open 0 1 0 yaw 0\ncheck open mean 1\n"
        ))?;
        assert_eq!(
            scene.water.river_motion(0).ok_or("missing motion")?,
            [[40., 2., 1.], [40., -2., 1.]]
        );
        for args in ["1", "0 40 2", "0 40 -2 -1", "0 40 20 1"] {
            let row = format!("{source}water motion {args}\n");
            assert!(crate::parse_str(&row).unwrap_err().starts_with("line 2:"));
        }
        Ok(())
    }

    #[test]
    fn wind_generates_a_playable_ocean_without_replacing_the_local_lake() -> Result<(), String> {
        let entry = crate::parse_str(
            "name coast\nkind stress\nwater ocean 3 25 wind 14 90 5000\n\
             water appearance 0 0.1 0.2 0.3 2\nwater lake 8 2 0 0 6 0 6 6 0 6\n\
             checkpoint open 0 1 0 yaw 0\ncheck open mean 1\n",
        )?;
        let lake = entry
            .water
            .sample(WidePos::new(3.0, 8.0, 3.0), 1.0)
            .ok_or("missing water")?;
        assert_eq!(lake.surface_y, 8.0);
        let sea = entry
            .water
            .sample(WidePos::new(-20.0, 0.0, 7.0), 1.0)
            .ok_or("missing water")?;
        assert_eq!(sea.region, 0);
        assert!(sea.velocity.length() > 0.05);
        assert_eq!(entry.water.appearance(0).ok_or("no tint")?.clarity, 2.0);
        for args in ["-1 30 100", "1 NaN 100", "2 0 0", "3 30", "1 2 3 4"] {
            let row = format!("water ocean 3 3 wind {args}\n");
            assert!(crate::parse_str(&row).unwrap_err().starts_with("line 1:"));
        }
        Ok(())
    }
}
