//! Regenerate the glTF fixtures with `cargo run -p genos-load --example make_gltf -- --out crates/load/fixtures`.

use std::error::Error;
use std::fs;
use std::path::PathBuf;

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let out = match args.as_slice() {
        [flag] if flag == "--help" || flag == "-h" => {
            println!("make_gltf [--out DIR]\n  Write cube.gltf, quad.glb, tri.gltf and tri.bin to DIR (default ./genos-debug/fixtures).");
            return Ok(());
        }
        [flag, dir] if flag == "--out" => PathBuf::from(dir),
        [] => PathBuf::from("genos-debug/fixtures"),
        _ => return Err("usage: make_gltf [--out DIR]".into()),
    };

    fs::create_dir_all(&out)?;
    fs::write(out.join("cube.gltf"), cube())?;
    fs::write(
        out.join("quad.glb"),
        quad(include_bytes!("../../fixtures/gradient-444.jpg"))?,
    )?;
    let bin = triangle();
    let tri = include_str!("tri.json.in")
        .trim()
        .replace("@length@", &bin.len().to_string());
    fs::write(out.join("tri.bin"), bin)?;
    fs::write(out.join("tri.gltf"), tri)?;
    Ok(())
}

fn cube() -> String {
    let positions = [
        [-1., -1., -1.],
        [1., -1., -1.],
        [1., 1., -1.],
        [-1., 1., -1.],
        [-1., -1., 1.],
        [1., -1., 1.],
        [1., 1., 1.],
        [-1., 1., 1.],
    ];
    let indices: [[u16; 6]; 6] = [
        [0, 2, 1, 0, 3, 2],
        [4, 5, 6, 4, 6, 7],
        [0, 1, 5, 0, 5, 4],
        [3, 7, 6, 3, 6, 2],
        [0, 4, 7, 0, 7, 3],
        [1, 2, 6, 1, 6, 5],
    ];
    let normals = positions.map(|vertex| vertex.map(|value| value / 3_f32.sqrt()));
    let mut bin: Vec<_> = positions
        .into_iter()
        .chain(normals)
        .flatten()
        .flat_map(f32::to_le_bytes)
        .collect();
    bin.extend(indices.into_iter().flatten().flat_map(u16::to_le_bytes));
    include_str!("cube.json.in")
        .trim()
        .replace("@length@", &bin.len().to_string())
        .replace("@data@", &genos_json::base64(&bin))
}

fn triangle() -> Vec<u8> {
    let positions = [0., 0., 0., 1., 0., 0., 0., 1., 0.];
    let mut bin: Vec<_> = positions.into_iter().flat_map(f32::to_le_bytes).collect();
    bin.extend(2_u16.to_le_bytes());
    bin.extend([0, 0]);
    bin.extend([0., 3., 0.].into_iter().flat_map(f32::to_le_bytes));
    bin
}

fn quad(jpeg: &[u8]) -> Result<Vec<u8>, Box<dyn Error>> {
    let vertices = [
        [0., 0., 0., 0., 1.],
        [1., 0., 0., 1., 1.],
        [0., 1., 0., 0., 0.],
        [1., 1., 0., 1., 0.],
    ];
    let mut bin: Vec<_> = vertices
        .into_iter()
        .flatten()
        .flat_map(f32::to_le_bytes)
        .collect();
    bin.extend([0, 1, 2, 2, 1, 3, 0, 0]);
    bin.extend([0, 1, 2, 3]);
    bin.extend_from_slice(jpeg);
    bin.resize(bin.len().next_multiple_of(4), 0);

    // Preserve the original generator field and JSON spacing for byte-identical GLBs.
    let mut json = include_str!("quad.json.in")
        .trim()
        .lines()
        .map(str::trim)
        .collect::<Vec<_>>()
        .join(" ")
        .replace("@length@", &bin.len().to_string())
        .replace("@jpeg_length@", &jpeg.len().to_string())
        .into_bytes();
    json.resize(json.len().next_multiple_of(4), b' ');

    let mut glb = b"glTF".to_vec();
    glb.extend(2_u32.to_le_bytes());
    glb.extend(u32::try_from(12 + 8 + json.len() + 8 + bin.len())?.to_le_bytes());
    for (kind, chunk) in [(b"JSON", json), (b"BIN\0", bin)] {
        glb.extend(u32::try_from(chunk.len())?.to_le_bytes());
        glb.extend_from_slice(kind);
        glb.extend(chunk);
    }
    Ok(glb)
}
