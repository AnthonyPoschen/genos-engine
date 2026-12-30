use genos_tools::{compare, files, root, Counts, Result, SHADERS};
use regex::Regex;
use std::{fs, path::Path};

fn main() -> Result<()> {
    if std::env::args().len() > 1 {
        println!("lint-shader-constants\nCheck unnamed comparison thresholds and scale/offset pairs in shaders.");
        return Ok(());
    }
    let comment = Regex::new(r"(?s)/\*.*?(?:\*/|\z)|//[^\n]*")?;
    let named = Regex::new(r"^\s*(?:const\b|#define\b)")?;
    let number = r"((?:[0-9]+\.[0-9]*|\.[0-9]+)(?:[eE][+-]?\d+)?)";
    let threshold = Regex::new(&format!(r"[<>]=?\s*[+-]?\s*{number}"))?;
    let affine = Regex::new(&format!(r"\*\s*{number}\s*[+-]\s*{number}"))?;
    let count = |path: &Path| -> Result<usize> {
        let source = fs::read_to_string(path)?;
        let stripped = comment.replace_all(&source, " ");
        let code = stripped
            .lines()
            .filter(|l| !named.is_match(l))
            .collect::<Vec<_>>()
            .join("\n");
        let mut total = 0;
        for hit in threshold
            .captures_iter(&code)
            .chain(affine.captures_iter(&code))
        {
            let end = hit.get(0).ok_or("missing shader match")?.end();
            if code
                .as_bytes()
                .get(end)
                .is_some_and(|c| c.is_ascii_alphanumeric() || *c == b'_')
            {
                continue;
            }
            let mut parameters = hit.iter().skip(1).flatten();
            if parameters.all(|m| !matches!(m.as_str().parse::<f64>(), Ok(0.0 | 0.5 | 1.0))) {
                total += 1;
            }
        }
        Ok(total)
    };
    if count(&root().join("lint/fail/shader_magic.comp"))? != 2
        || count(&root().join("lint/pass/shader_named.glsl"))? != 0
    {
        return Err("shader fixture mismatch".into());
    }
    let mut found = Counts::new();
    for file in files(root(), SHADERS, &[".git", "lint", "target", "genos-debug"])? {
        let total = count(&file)?;
        if total > 0 {
            found.insert(
                file.strip_prefix(root())?.to_string_lossy().into_owned(),
                total,
            );
        }
    }
    compare(
        "shader constants",
        "unnamed parameters",
        "shader-magic-baseline.txt",
        &found,
        |_| true,
    )
}
