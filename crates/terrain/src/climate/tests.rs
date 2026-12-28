use super::{crc32, ClimatePack};
use std::{fs, path::PathBuf};

fn path(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!("genos-climate-{}-{name}", std::process::id()))
}

fn ramp(weight: u8) -> Result<Vec<u8>, String> {
    let months = ["[1,2,3,-4,5,6,7,8,0.0001]"; 12].join(",");
    let profiles = (0..13)
        .map(|i| format!(r#"{{"name":"P{i}","reference_m":120,"months":[{months}]}}"#))
        .collect::<Vec<_>>()
        .join(",");
    let json = format!(r#"{{"revision":1,"profiles":[{profiles}],"overrides":[]}}"#);
    let mut meta = b"GCLIMATE".to_vec();
    let length = i32::try_from(json.len()).map_err(|e| e.to_string())?;
    for word in [1, 1, -1, -1, 3, 3, 256, 20, 64, length] {
        meta.extend(word.to_le_bytes());
    }
    meta.extend([1; 64]);
    meta.extend(json.as_bytes());
    let mut tiles = Vec::new();
    let mut offset = 112 + u64::try_from(json.len()).map_err(|e| e.to_string())? + 9 * 24;
    for z in -1_i16..=1 {
        for x in -1_i16..=1 {
            let mut tile = Vec::new();
            for j in 0..20 {
                for i in 0..20 {
                    let mut record = [0; 64];
                    record[0] = weight;
                    record[13] = 2;
                    let center = (20 * x + i) * 2 + 1 + 2 * ((20 * z + j) * 2 + 1);
                    record[14..16].copy_from_slice(&(center * 50).to_le_bytes());
                    record[42] = 255;
                    tile.extend(record);
                }
            }
            meta.extend(i32::from(x).to_le_bytes());
            meta.extend(i32::from(z).to_le_bytes());
            meta.extend(offset.to_le_bytes());
            meta.extend(25_600_u32.to_le_bytes());
            meta.extend(crc32(&tile).to_le_bytes());
            offset += 25_600;
            tiles.extend(tile);
        }
    }
    let trailer = crc32(&meta);
    meta.extend(tiles);
    meta.extend(trailer.to_le_bytes());
    Ok(meta)
}

#[test]
fn climate_identity_matches_the_complete_file() -> Result<(), String> {
    let path = path("digest");
    let bytes = ramp(255)?;
    fs::write(&path, &bytes).map_err(|e| e.to_string())?;
    let pack = ClimatePack::open(&path)?;
    fs::remove_file(path).map_err(|e| e.to_string())?;
    assert_eq!(pack.pack_digest(), genos_load::sha256(&bytes));
    Ok(())
}

#[test]
fn ramp_is_continuous_across_all_four_edges_and_clamped_on_the_perimeter() -> Result<(), String> {
    let path = path("ramp");
    fs::write(&path, ramp(255)?).map_err(|e| e.to_string())?;
    let pack = ClimatePack::open(&path)?;
    let read = |x, z| pack.sample(x, z).map(|s| s.fields.temperature_offset_c);
    for offset in [-64.0, 0.0, 64.0] {
        for boundary in [0.0, 5120.0] {
            let m = boundary + offset;
            assert!((read(m, 512.0)? - (m / 256.0 + 4.0)).abs() < 1e-5);
            assert!((read(512.0, m)? - (2.0 + 2.0 * m / 256.0)).abs() < 1e-5);
        }
    }
    assert!((read(-5120.0, -5120.0)? + 58.5).abs() < 1e-5);
    assert!((read(10239.0, 10239.0)? - 118.5).abs() < 1e-5);
    assert!(pack.sample(10240.0, 0.0).is_err());
    assert!(pack.sample(f32::NAN, 0.0).is_err());
    assert_eq!(
        pack.sample(0.0, 0.0)?.sources,
        [
            ([-1, -1], 0.25),
            ([0, -1], 0.25),
            ([-1, 0], 0.25),
            ([0, 0], 0.25)
        ]
    );
    let summary = pack.summary([-1, 1]).ok_or("missing climate summary")?;
    assert!((summary.temperature_offset_c - 50.0).abs() < 0.001);
    fs::remove_file(&path).map_err(|e| e.to_string())
}

#[test]
fn rejects_invalid_weights_bad_revision_and_damaged_tile_before_sampling() -> Result<(), String> {
    let path = path("damaged");
    let reject = |bytes: &[u8], reason: &str| -> Result<(), String> {
        fs::write(&path, bytes).map_err(|e| e.to_string())?;
        let error = ClimatePack::open(&path)
            .err()
            .ok_or("accepted invalid pack")?;
        assert!(error.contains(reason), "{error}");
        Ok(())
    };
    reject(&ramp(254)?, "profile weights")?;
    let mut bytes = ramp(255)?;
    bytes[12] = 2;
    reject(&bytes, "profile revision")?;
    bytes[12] = 1;
    let last = bytes.len() - 5;
    bytes[last] ^= 1;
    reject(&bytes, "tile [1, 1] checksum mismatch")?;
    bytes.truncate(last);
    reject(&bytes, "length mismatch")?;
    fs::remove_file(&path).map_err(|e| e.to_string())?;
    assert!(ClimatePack::open(&path).is_err());
    Ok(())
}
