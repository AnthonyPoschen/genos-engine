use genos_tools::{files, root, Result, SHADERS};
use regex::Regex;
use std::{fs, path::Path};
fn main() -> Result<()> {
    if std::env::args().len() > 1 {
        println!("lint-shader-hashes\nReject XOR of products in shader spatial hashes.");
        return Ok(());
    }
    let big = r"(?:0x[0-9a-fA-F]{5,}|\d{5,})u?";
    let pattern = Regex::new(&format!(r"\*\s*{big}\s*\)?\s*\^[^;]*?\*\s*{big}"))?;
    let hits = |path: &Path| -> Result<Vec<String>> {
        Ok(fs::read_to_string(path)?
            .lines()
            .enumerate()
            .filter(|(_, l)| pattern.is_match(l.split("//").next().unwrap_or("")))
            .map(|(n, _)| {
                format!(
                    "{}:{}: XOR of products hash; use hash_cell3 or chain lighting_hash",
                    path.display(),
                    n + 1
                )
            })
            .collect())
    };
    if hits(&root().join("lint/fail/shader_xor_hash.comp"))?.is_empty() {
        return Err("failing fixture did not trip".into());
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
