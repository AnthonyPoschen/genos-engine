use std::collections::BTreeMap;

/// Read the last count for each path, ignoring blank lines and comments.
///
/// # Errors
/// Returns the line number of an invalid baseline row.
pub fn parse(text: &str) -> Result<BTreeMap<&str, usize>, String> {
    let mut counts = BTreeMap::new();
    for (index, line) in text.lines().map(str::trim).enumerate() {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let invalid = || format!("expected path and count on line {}", index + 1);
        let (path, count) = line.rsplit_once(' ').ok_or_else(invalid)?;
        counts.insert(path, count.parse().map_err(|_| invalid())?);
    }
    Ok(counts)
}
