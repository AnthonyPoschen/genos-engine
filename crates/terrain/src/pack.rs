use crate::{check_length, Header, EDGE};
use std::fs::{self, File};
use std::io::{self, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::Path;

/// Pack a little-endian R16 grid into a new terrain file. X varies fastest.
/// Adjacent cells read their shared border from the same input samples.
///
/// # Errors
/// Rejects invalid dimensions, height ranges, or input lengths, an existing output,
/// and any file error.
pub fn pack(
    input: &Path,
    output: &Path,
    origin: [i32; 2],
    cells: [u32; 2],
    height_m: [f32; 2],
) -> Result<(), String> {
    pack_grids(input, None, output, origin, cells, height_m)
}

/// Pack heights and a matching grid of sRGB triples in red, green, blue order.
///
/// # Errors
/// Returns the same errors as [`pack`]. Both grids must have the same sample count.
pub fn pack_with_albedo(
    input: &Path,
    albedo: &Path,
    output: &Path,
    origin: [i32; 2],
    cells: [u32; 2],
    height_m: [f32; 2],
) -> Result<(), String> {
    pack_grids(input, Some(albedo), output, origin, cells, height_m)
}

fn pack_grids(
    input: &Path,
    albedo: Option<&Path>,
    output: &Path,
    origin: [i32; 2],
    cells: [u32; 2],
    height_m: [f32; 2],
) -> Result<(), String> {
    let header = Header::new(origin, cells, height_m, albedo.is_some())?;
    let [width, depth] = cells.map(|count| u64::from(count) * u64::from(EDGE - 1) + 1);
    let open = |path: &Path, bytes: u16| -> Result<_, String> {
        let file = File::open(path).map_err(|e| format!("{} ({e})", path.display()))?;
        check_length(&file, path, width * depth * u64::from(bytes))?;
        Ok((file, bytes))
    };
    let mut planes = vec![open(input, 2)?];
    if let Some(path) = albedo {
        planes.push(open(path, 3)?);
    }
    let target = File::create_new(output).map_err(|e| format!("{} ({e})", output.display()))?;
    if let Err(error) = write_cells(&header, &mut planes, target, width) {
        let _ = fs::remove_file(output);
        return Err(format!(
            "cannot pack {} to {} ({error})",
            input.display(),
            output.display()
        ));
    }
    Ok(())
}

fn write_cells(
    header: &Header,
    planes: &mut [(File, u16)],
    target: File,
    width: u64,
) -> io::Result<()> {
    let mut writer = BufWriter::new(target);
    header.write(&mut writer)?;
    let mut buffer = vec![0; usize::from(EDGE) * 3];
    for z in 0..header.cells[1] {
        for x in 0..header.cells[0] {
            let start = (u64::from(z) * width + u64::from(x)) * u64::from(EDGE - 1);
            for (source, bytes) in planes.iter_mut() {
                let row = &mut buffer[..usize::from(EDGE) * usize::from(*bytes)];
                for dz in 0..EDGE {
                    let offset = (start + u64::from(dz) * width) * u64::from(*bytes);
                    source.seek(SeekFrom::Start(offset))?;
                    source.read_exact(row)?;
                    writer.write_all(row)?;
                }
            }
        }
    }
    writer.flush()
}
