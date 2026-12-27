use genos_tools::{compare, files, root, Counts, Result, SHADERS};
use regex::Regex;
use std::{fs, path::Path};

fn main() -> Result<()> {
    if std::env::args().len() > 1 {
        println!("lint-shader-constants\nCompare fractional shader literals against the baseline.");
        return Ok(());
    }
    let comment = Regex::new(r"(?s)/\*.*?(?:\*/|\z)|//[^\n]*")?;
    let named = Regex::new(r"^\s*(?:const\b|#define\b)")?;
    let number = Regex::new(r"(?:[0-9]+\.[0-9]*|\.[0-9]+)(?:[eE][+-]?\d+)?")?;
    let word = |c: u8| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'_');
    let count = |path: &Path| -> Result<usize> {
        let source = fs::read_to_string(path)?;
        Ok(comment
            .replace_all(&source, " ")
            .lines()
            .filter(|l| !named.is_match(l))
            .map(|line| {
                let b = line.as_bytes();
                number
                    .find_iter(line)
                    .filter(|m| {
                        (m.start() == 0 || !word(b[m.start() - 1]))
                            && !b.get(m.end()).is_some_and(|c| word(*c))
                            && !matches!(m.as_str().parse::<f64>(), Ok(0.0 | 1.0))
                    })
                    .count()
            })
            .sum())
    };
    if count(&root().join("lint/fail/shader_magic.comp"))? == 0
        || count(&root().join("lint/pass/shader_named.glsl"))? > 0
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
        "magic numbers",
        "shader-magic-baseline.txt",
        &found,
        |_| true,
    )
}
