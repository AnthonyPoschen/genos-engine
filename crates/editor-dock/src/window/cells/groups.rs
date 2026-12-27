use super::{cell_pair, marked_json, Marks, DETAIL_M, MARK_LIMIT};
use genos_json::{array, encode, object, parse, string, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs, io,
    path::Path,
};

#[derive(Clone, PartialEq)]
pub(in crate::window) struct Group {
    pub cell_m: f32,
    pub cells: Marks,
    pub description: String,
    pub parent: Option<String>,
    pub notes: BTreeMap<[i32; 2], String>,
    pub elevation_m: Option<[i32; 2]>,
}

pub(in crate::window) type Groups = BTreeMap<String, Group>;

pub(in crate::window) fn describe(groups: &Groups) -> Value {
    array(
        groups
            .iter()
            .map(|(name, g)| describe_one(name, g))
            .collect(),
    )
}

pub(in crate::window) fn describe_one(name: &str, g: &Group) -> Value {
    object([
        ("name", string(name)),
        ("parent", g.parent.as_ref().map_or(Value::Null, string)),
        (
            "notes",
            array(
                g.notes
                    .iter()
                    .map(|(cell, text)| {
                        object([
                            (
                                "cell",
                                array(cell.map(|n| genos_json::int(i64::from(n))).to_vec()),
                            ),
                            ("text", string(text)),
                        ])
                    })
                    .collect(),
            ),
        ),
        ("description", string(&g.description)),
        (
            "elevation_m",
            g.elevation_m.map_or(Value::Null, |pair| {
                array(pair.map(|n| genos_json::int(i64::from(n))).to_vec())
            }),
        ),
        ("marks", marked_json(Some(g.cell_m), &g.cells)),
    ])
}

fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.trim() == name
        && name.chars().count() <= 48
        && !name.chars().any(char::is_control)
}

impl Group {
    pub fn contains_detail(&self, cell: [i32; 2]) -> bool {
        self.cells.detail.contains(&cell) || super::covered(cell, &self.cells.regional, self.cell_m)
    }

    pub fn set_note(&mut self, cell: [i32; 2], text: &str) -> Result<(), String> {
        if !self.contains_detail(cell) {
            return Err("Choose a detail cell inside this group".into());
        }
        if text.chars().count() > 1024 || text.chars().any(char::is_control) {
            return Err("Use up to 1024 characters on one line".into());
        }
        if text.trim().is_empty() {
            self.notes.remove(&cell);
        } else {
            self.notes.insert(cell, text.into());
        }
        Ok(())
    }

    pub fn set_description(&mut self, text: &str) -> Result<(), String> {
        if text.chars().count() > 160 || text.chars().any(char::is_control) {
            return Err("Use up to 160 characters on one line".into());
        }
        self.description = text.into();
        Ok(())
    }

    pub fn set_elevation(&mut self, range: Option<[i32; 2]>) -> Result<(), String> {
        if range.is_some_and(|[low, high]| low > high) {
            return Err("Minimum elevation exceeds maximum".into());
        }
        self.elevation_m = range;
        Ok(())
    }
}

// Validate the whole tree after resolving forward references, including edits
// to a parent's marks which may otherwise leave its children outside the group.
fn validate(groups: &Groups) -> Result<(), String> {
    for (name, group) in groups {
        if let Some([x, z]) = group
            .notes
            .keys()
            .find(|cell| !group.contains_detail(**cell))
        {
            return Err(format!(
                "Remove the note at {x}, {z} before shrinking {name}"
            ));
        }
        let Some(parent_name) = group.parent.as_ref() else {
            continue;
        };
        let parent = groups.get(parent_name).ok_or("Unknown parent group")?;
        if group.cell_m.to_bits() != parent.cell_m.to_bits()
            || !group.cells.regional.is_subset(&parent.cells.regional)
            || group
                .cells
                .detail
                .iter()
                .any(|cell| !parent.contains_detail(*cell))
        {
            return Err(format!("{name} must fit inside {parent_name}"));
        }
        let mut current = parent;
        let mut seen = BTreeSet::new();
        while let Some(next) = &current.parent {
            if !seen.insert(next) {
                return Err("A group cannot be its own ancestor".into());
            }
            current = groups.get(next).ok_or("Unknown parent group")?;
        }
    }
    Ok(())
}

fn decode(text: &str) -> Result<Groups, String> {
    let data = parse(text)?;
    let mut groups = Groups::new();
    let invalid = "Invalid cell group file";
    for row in data.as_array().ok_or(invalid)? {
        let name = row
            .get("name")
            .and_then(Value::as_str)
            .filter(|n| valid_name(n))
            .ok_or(invalid)?;
        let marks = row.get("marks").ok_or(invalid)?;
        let width = marks.get("cell_m").and_then(Value::as_f64).ok_or(invalid)?;
        let cell_m = crate::window::px(width)?;
        let read_cells = |key: &str| -> Result<_, String> {
            let list = marks.get(key).and_then(Value::as_array).ok_or(invalid)?;
            let mut cells = BTreeSet::new();
            for pair in list {
                if pair.as_array().is_none_or(|p| p.len() != 2) || !cells.insert(cell_pair(pair)?) {
                    return Err(invalid.into());
                }
            }
            Ok(cells)
        };
        let cells = Marks {
            regional: read_cells("cells")?,
            detail: read_cells("detail_cells")?,
        };
        if cell_m <= 0.
            || marks.get("detail_cell_m").and_then(Value::as_f64) != Some(f64::from(DETAIL_M))
            || cells.is_empty()
            || cells.len() > MARK_LIMIT
            || groups.contains_key(name)
            || cells
                .detail
                .iter()
                .any(|cell| cell_m <= DETAIL_M || super::covered(*cell, &cells.regional, cell_m))
        {
            return Err(invalid.into());
        }
        let mut group = Group {
            cell_m,
            cells,
            description: String::new(),
            parent: row
                .get("parent")
                .filter(|v| !v.is_null())
                .map(|v| {
                    v.as_str()
                        .filter(|n| valid_name(n))
                        .map(str::to_owned)
                        .ok_or(invalid)
                })
                .transpose()?,
            notes: BTreeMap::new(),
            elevation_m: None,
        };
        if let Some(notes) = row.get("notes") {
            for note in notes.as_array().ok_or(invalid)? {
                let pair = note.get("cell").ok_or(invalid)?;
                let cell = cell_pair(pair)?;
                let text = note.get("text").and_then(Value::as_str).ok_or(invalid)?;
                if pair.as_array().is_none_or(|a| a.len() != 2)
                    || text.trim().is_empty()
                    || group.notes.contains_key(&cell)
                {
                    return Err(invalid.into());
                }
                group.set_note(cell, text)?;
            }
        }
        if let Some(text) = row.get("description") {
            group.set_description(text.as_str().ok_or(invalid)?)?;
        }
        if let Some(range) = row.get("elevation_m").filter(|v| !v.is_null()) {
            if range.as_array().is_none_or(|a| a.len() != 2) {
                return Err(invalid.into());
            }
            group.set_elevation(Some(cell_pair(range)?))?;
        }
        groups.insert(name.to_owned(), group);
    }
    validate(&groups)?;
    Ok(groups)
}

pub(super) fn read(path: &Path) -> Result<Groups, String> {
    match fs::read_to_string(path) {
        Ok(text) => decode(&text),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Groups::new()),
        Err(e) => Err(format!("Cannot read cell groups: {e}")),
    }
}

pub(super) fn save(
    path: &Path,
    previous: &Groups,
    action: &str,
    name: &str,
    rename: Option<&str>,
    group: Group,
) -> Result<Groups, String> {
    if !valid_name(name) {
        return Err("Enter a group name (1–48 characters)".into());
    }
    let mut next = previous.clone();
    match action {
        "save" if previous.contains_key(name) => return Err("Group already exists".into()),
        "update" | "delete" | "note" if !previous.contains_key(name) => {
            return Err("Unknown cell group".into())
        }
        "parent" => {
            let saved = next.get_mut(name).ok_or("Unknown cell group")?;
            let text = rename.ok_or("Missing parent group")?;
            saved.parent = (!text.is_empty()).then(|| text.to_owned());
        }
        "description" | "elevation" => {
            let saved = next.get_mut(name).ok_or("Unknown cell group")?;
            let text = rename.ok_or("Missing group detail")?;
            if action == "description" {
                saved.set_description(text)?;
            } else {
                let mut values = text.split_whitespace();
                let mut metre = || values.next().and_then(|s| s.parse::<i32>().ok());
                let range = if text.is_empty() {
                    None
                } else {
                    let error = "Enter two whole metres, e.g. -50 1200";
                    let pair = [metre().ok_or(error)?, metre().ok_or(error)?];
                    if values.next().is_some() {
                        return Err(error.into());
                    }
                    Some(pair)
                };
                saved.set_elevation(range)?;
            }
        }
        "rename" => {
            let new = rename.filter(|n| valid_name(n)).ok_or("Enter a new name")?;
            if next.contains_key(new) {
                return Err("Group already exists".into());
            }
            let saved = next.remove(name).ok_or("Unknown cell group")?;
            next.insert(new.into(), saved);
            for child in next
                .values_mut()
                .filter(|g| g.parent.as_deref() == Some(name))
            {
                child.parent = Some(new.into());
            }
        }
        "delete" => {
            if next.values().any(|g| g.parent.as_deref() == Some(name)) {
                return Err("Move or detach subgroups before deleting this group".into());
            }
            next.remove(name);
        }
        "save" | "update" | "note" => {
            if group.cells.is_empty() {
                return Err("Mark cells first".into());
            }
            next.insert(name.into(), group);
        }
        _ => return Err("Unknown cell group action".into()),
    }
    validate(&next)?;
    let dir = path.parent().ok_or("Missing group directory")?;
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let temp = path.with_extension(format!("{}.tmp", std::process::id()));
    let file = fs::File::create_new(&temp).map_err(|e| e.to_string())?;
    let result = (|| {
        use io::Write;
        let mut file = file;
        writeln!(file, "{}", encode(&describe(&next))).map_err(|e| e.to_string())?;
        file.sync_all().map_err(|e| e.to_string())?;
        if &read(path)? != previous {
            return Err("Groups changed. Reopen Cells".into());
        }
        fs::rename(&temp, path).map_err(|e| e.to_string())?;
        Ok(next)
    })();
    if result.is_err() {
        let _ = fs::remove_file(temp);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::{decode, describe, encode};

    #[test]
    fn load_forward_parent_links_and_preserve_notes_at_negative_boundaries() -> Result<(), String> {
        let source = r#"[
          {"name":"Farm","parent":"Valley","notes":[{"cell":[-20,19],"text":"Windbreak"}],
           "marks":{"cell_m":5120,"detail_cell_m":256,"cells":[],"detail_cells":[[-20,19]]}},
          {"name":"Valley","marks":{"cell_m":5120,"detail_cell_m":256,"cells":[[-1,0]],"detail_cells":[]}}
        ]"#;
        let groups = decode(source)?;
        let reopened = decode(&encode(&describe(&groups)))?;
        let farm = reopened.get("Farm").ok_or("Farm missing")?;
        assert_eq!(farm.parent.as_deref(), Some("Valley"));
        assert_eq!(
            farm.notes.get(&[-20, 19]).map(String::as_str),
            Some("Windbreak")
        );
        assert!(decode(&source.replace("-20", "-21")).is_err());
        assert!(decode(&source.replacen("-20", "-19", 1)).is_err());
        assert!(decode(&source.replace(r#""parent":"Valley""#, r#""parent":"Farm""#)).is_err());
        Ok(())
    }
}
