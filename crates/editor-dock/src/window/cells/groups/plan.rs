use super::{
    cell_pair, describe, encode, persist, read, size_m, valid_name, validate, Group, Groups, Marks,
    Value, DETAIL_M, FINE_SIZES, MARK_LIMIT,
};
use std::{collections::BTreeSet, path::Path};

fn fields(row: &Value, allowed: &[&str]) -> Result<(), String> {
    let Value::Object(items) = row else {
        return Err("Expected an object".into());
    };
    let mut seen = BTreeSet::new();
    for (key, _) in items {
        if !allowed.contains(&key.as_str()) || !seen.insert(key) {
            return Err(format!("Unexpected or repeated field {key}"));
        }
    }
    Ok(())
}

fn pair(value: &Value) -> Result<[i32; 2], String> {
    if value.as_array().is_none_or(|p| p.len() != 2) {
        return Err("Expected [x,z]".into());
    }
    cell_pair(value)
}

fn subgroup(row: &Value, groups: &Groups) -> Result<Group, String> {
    fields(
        row,
        &["name", "parent", "cell_m", "cells", "description", "notes"],
    )?;
    let parent = row
        .get("parent")
        .and_then(Value::as_str)
        .ok_or("Provide a parent group")?;
    let cell_m = groups
        .get(parent)
        .ok_or_else(|| format!("Unknown parent {parent}"))?
        .cell_m;
    let width = row.get("cell_m").ok_or("Provide cell_m")?;
    let list = row
        .get("cells")
        .and_then(Value::as_array)
        .filter(|a| !a.is_empty() && a.len() <= MARK_LIMIT)
        .ok_or("Provide 1 to 4096 cells")?;
    let mut cells = Marks::default();
    let target = if width.as_f64() == Some(f64::from(cell_m)) {
        &mut cells.regional
    } else {
        match size_m(width)? {
            256 if cell_m > DETAIL_M => &mut cells.detail,
            m if cell_m >= DETAIL_M && FINE_SIZES.contains(&m) => cells.fine.entry(m).or_default(),
            _ => return Err("Unsupported cell_m".into()),
        }
    };
    for value in list {
        if !target.insert(pair(value)?) {
            return Err("Repeated cell".into());
        }
    }
    let mut group = Group {
        cell_m,
        cells,
        parent: Some(parent.into()),
        description: String::new(),
        notes: std::collections::BTreeMap::new(),
        elevation_m: None,
    };
    if let Some(text) = row.get("description") {
        group.set_description(text.as_str().ok_or("Expected a description string")?)?;
    }
    Ok(group)
}

fn add_notes(group: &mut Group, notes: &Value) -> Result<(), String> {
    for note in notes
        .as_array()
        .filter(|a| !a.is_empty())
        .ok_or("Provide one or more notes")?
    {
        fields(note, &["cell_m", "cell", "text"])?;
        let size = size_m(note.get("cell_m").ok_or("Provide note cell_m")?)?;
        let cell = pair(note.get("cell").ok_or("Provide note cell")?)?;
        let text = note
            .get("text")
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .ok_or("Provide note text")?;
        if group.notes.contains_key(&(size, cell)) {
            return Err(format!("A note already exists at {cell:?} ({size} m)"));
        }
        group.set_note(size, cell, text)?;
    }
    Ok(())
}

pub(in crate::window) fn plan(
    path: &Path,
    changes: &Value,
    apply: bool,
    expected: Option<&str>,
) -> Result<Value, String> {
    let rows = changes
        .as_array()
        .filter(|a| !a.is_empty())
        .ok_or("Provide one or more changes")?;
    let previous = read(path)?;
    if apply && expected.is_none() {
        return Err("A revision is required to apply changes".into());
    }
    if expected.is_some_and(|value| value != encode(&describe(&previous))) {
        return Err("Groups changed. Reopen Cells".into());
    }
    let mut next = previous.clone();
    let mut touched = BTreeSet::new();
    for row in rows {
        let name = row
            .get("name")
            .and_then(Value::as_str)
            .filter(|s| valid_name(s))
            .ok_or("Provide a valid group name")?;
        if !touched.insert(name) {
            return Err(format!("Repeated group {name}"));
        }
        let mut group = if let Some(group) = previous.get(name) {
            fields(row, &["name", "notes"])
                .map_err(|_| format!("{name} already exists. Only new notes can be added"))?;
            if row.get("notes").is_none() {
                return Err(format!("No notes for {name}"));
            }
            group.clone()
        } else {
            subgroup(row, &next)?
        };
        if let Some(notes) = row.get("notes") {
            add_notes(&mut group, notes)?;
        }
        next.insert(name.into(), group);
    }
    validate(&next)?;
    if apply {
        persist(path, &previous, &next)?;
    }
    next.retain(|name, _| touched.contains(name.as_str()));
    Ok(describe(&next))
}

#[cfg(test)]
mod tests {
    use super::super::plan;
    use genos_json::{encode, parse};
    use std::fs;

    #[test]
    fn preview_and_apply_nested_groups_together() -> Result<(), String> {
        let dir = std::env::temp_dir().join(format!("genos-plan-{}", std::process::id()));
        fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let path = dir.join("atlas.json");
        let root = r#"[{"name":"Airfield","marks":{"cell_m":5120,"detail_cell_m":256,"cells":[[0,0]],"detail_cells":[]}}]"#;
        fs::write(&path, root).map_err(|e| e.to_string())?;
        let revision = || super::read(&path).map(|groups| encode(&super::describe(&groups)));
        let before = revision()?;
        let changes = parse(
            r#"[
        {"name":"Apron","parent":"Airfield","cell_m":256,"cells":[[0,0]]},
        {"name":"Tower","parent":"Apron","cell_m":32,"cells":[[7,7]],"description":"ATC"},
        {"name":"Stairs","parent":"Tower","cell_m":16,"cells":[[15,14]]}
        ]"#,
        )?;
        let preview = plan(&path, &changes, false, None)?;
        assert_eq!(fs::read_to_string(&path).map_err(|e| e.to_string())?, root);
        let outside = parse(&encode(&changes).replace("[15,14]", "[16,14]"))?;
        assert!(plan(&path, &outside, true, Some(&before)).is_err());
        assert_eq!(revision()?, before);
        assert_eq!(plan(&path, &changes, true, Some(&before))?, preview);
        let notes =
            parse(r#"[{"name":"Tower","notes":[{"cell_m":16,"cell":[14,14],"text":"Door"}]}]"#)?;
        assert!(plan(&path, &notes, true, Some(&before)).is_err());
        let updated = plan(&path, &notes, true, Some(&revision()?))?;
        assert_eq!(updated.as_array().map(<[_]>::len), Some(1));
        assert!(plan(&path, &notes, false, None).is_err());
        assert!(plan(&path, &changes, false, None).is_err());
        fs::remove_dir_all(dir).map_err(|e| e.to_string())
    }
}
