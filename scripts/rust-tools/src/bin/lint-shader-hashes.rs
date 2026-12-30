use genos_tools::{files, root, Result, SHADERS};
use regex::Regex;
use std::{fs, path::Path};
fn main() -> Result<()> {
    if std::env::args().len() > 1 {
        println!("lint-shader-hashes\nReject XOR of products in shader spatial hashes.\nFor local uint noise seeds in float or vector functions, append // visual noise: <reason>.");
        return Ok(());
    }
    let big = r"(?:0x[0-9a-fA-F]{5,}|\d{5,})u?";
    let pattern = Regex::new(&format!(r"\*\s*{big}\s*\)?\s*\^[^;]*?\*\s*{big}"))?;
    let appearance = Regex::new(r"^\s*(?:float|vec[234])\s+\w+\s*\([^()]*\)\s*\{$")?;
    let seed = Regex::new(r"^\s*uint\s+\w+\s*=\s*[^;{},]+;\s*//\s*visual noise:\s*\S")?;
    let hits = |path: &Path| -> Result<Vec<String>> {
        let mut found = Vec::new();
        let mut in_appearance = false;
        for (n, line) in fs::read_to_string(path)?.lines().enumerate() {
            let code = line.split("//").next().unwrap_or("").trim_end();
            if code.contains(['{', '}']) {
                in_appearance = appearance.is_match(code);
            }
            if pattern.is_match(code) && !(in_appearance && seed.is_match(line)) {
                found.push(format!(
                    "{}:{}: XOR of products can alias spatial keys. Use hash_cell3 or chain lighting_hash.",
                    path.display(),
                    n + 1
                ));
            }
        }
        Ok(found)
    };
    for (fixture, expected) in [
        ("fail/shader_xor_hash.comp", 1),
        ("fail/shader_noise_keys.glsl", 4),
        ("pass/shader_noise.glsl", 0),
    ] {
        let count = hits(&root().join("lint").join(fixture))?.len();
        if count != expected {
            return Err(
                format!("{fixture}: expected {expected} hash violations, got {count}").into(),
            );
        }
    }
    let mut bad = vec![];
    for file in files(root(), SHADERS, &[".git", "target", "genos-debug", "lint"])?
        .into_iter()
        .chain(files(&root().join("lint/pass"), SHADERS, &[])?)
    {
        bad.extend(hits(&file)?);
    }
    if bad.is_empty() {
        Ok(())
    } else {
        Err(bad.join("\n").into())
    }
}
