use super::{cell_pair, marked_json, Marks, DETAIL_M, FINE_SIZES, MARK_LIMIT};
use genos_json::{array, encode, object, parse, string, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs, io,
    path::Path,
};

mod plan;
pub(in crate::window) use plan::plan;

#[derive(Clone, PartialEq)]
pub(in crate::window) struct Group {
    pub cell_m: f32,
    pub cells: Marks,
    pub description: String,
    pub parent: Option<String>,
    pub notes: BTreeMap<(u16, [i32; 2]), String>,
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
                    .map(|(&(size, cell), text)| {
                        let pair = array(cell.map(|n| genos_json::int(i64::from(n))).to_vec());
                        if size == 256 {
                            object([("cell", pair), ("text", string(text))])
                        } else {
                            object([
                                ("cell_m", genos_json::int(i64::from(size))),
                                ("cell", pair),
                                ("text", string(text)),
                            ])
                        }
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
    pub fn fits_inside(&self, parent: &Self) -> bool {
        self.cell_m.to_bits() == parent.cell_m.to_bits()
            && self.cells.regional.is_subset(&parent.cells.regional)
            && self
                .cells
                .local_cells()
                .all(|(size, cell)| parent.cells.contains_at(cell, size, self.cell_m))
    }

    pub fn contains_detail(&self, cell: [i32; 2]) -> bool {
        self.cells.contains_at(cell, 256, self.cell_m)
    }

    pub fn set_note(&mut self, size: u16, cell: [i32; 2], text: &str) -> Result<(), String> {
        if !(size == 256 || FINE_SIZES.contains(&size))
            || !self.cells.contains_at(cell, size, self.cell_m)
        {
            return Err("Choose a detail cell inside this group".into());
        }
        if text.chars().count() > 1024 || text.chars().any(char::is_control) {
            return Err("Use up to 1024 characters on one line".into());
        }
        if text.trim().is_empty() {
            self.notes.remove(&(size, cell));
        } else {
            self.notes.insert((size, cell), text.into());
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
        if let Some((size, [x, z])) = group
            .notes
            .keys()
            .find(|&&(size, cell)| !group.cells.contains_at(cell, size, group.cell_m))
        {
            return Err(format!(
                "Remove the {size} m note at {x}, {z} before shrinking {name}"
            ));
        }
        let Some(parent_name) = group.parent.as_ref() else {
            continue;
        };
        let parent = groups.get(parent_name).ok_or("Unknown parent group")?;
        if !group.fits_inside(parent) {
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

fn size_m(value: &Value) -> Result<u16, String> {
    value
        .as_i64()
        .and_then(|n| u16::try_from(n).ok())
        .ok_or_else(|| "Invalid cell size".into())
}

fn decode_marks(marks: &Value, cell_m: f32) -> Result<Marks, String> {
    let invalid = "Invalid cell group marks";
    let read_cells = |layer: &Value, key: &str| -> Result<_, String> {
        let list = layer.get(key).and_then(Value::as_array).ok_or(invalid)?;
        let mut cells = BTreeSet::new();
        for pair in list {
            if pair.as_array().is_none_or(|p| p.len() != 2) || !cells.insert(cell_pair(pair)?) {
                return Err(invalid.into());
            }
        }
        Ok(cells)
    };
    let mut cells = Marks {
        regional: read_cells(marks, "cells")?,
        detail: read_cells(marks, "detail_cells")?,
        fine: BTreeMap::new(),
    };
    if cell_m <= 0.
        || marks.get("detail_cell_m").and_then(Value::as_f64) != Some(f64::from(DETAIL_M))
        || cells
            .detail
            .iter()
            .any(|cell| cell_m <= DETAIL_M || super::covered(*cell, &cells.regional, cell_m))
    {
        return Err(invalid.into());
    }
    if let Some(planning) = marks.get("planning") {
        let mut layers = BTreeMap::new();
        for layer in planning.as_array().ok_or(invalid)? {
            let size = size_m(layer.get("cell_m").ok_or(invalid)?)?;
            let marked = read_cells(layer, "cells")?;
            if !FINE_SIZES.contains(&size)
                || cell_m < DETAIL_M
                || marked.is_empty()
                || layers.insert(size, marked).is_some()
            {
                return Err(invalid.into());
            }
        }
        for (size, marked) in layers.into_iter().rev() {
            if marked
                .iter()
                .any(|&cell| cells.contains_at(cell, size, cell_m))
            {
                return Err(invalid.into());
            }
            cells.fine.insert(size, marked);
        }
    }
    if cells.is_empty() || cells.len() > MARK_LIMIT {
        return Err(invalid.into());
    }
    Ok(cells)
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
        let cells = decode_marks(marks, cell_m)?;
        if groups.contains_key(name) {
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
                let size = note.get("cell_m").map(size_m).transpose()?.unwrap_or(256);
                let text = note.get("text").and_then(Value::as_str).ok_or(invalid)?;
                if pair.as_array().is_none_or(|a| a.len() != 2)
                    || text.trim().is_empty()
                    || group.notes.contains_key(&(size, cell))
                {
                    return Err(invalid.into());
                }
                group.set_note(size, cell, text)?;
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
    persist(path, previous, &next)?;
    Ok(next)
}

fn persist(path: &Path, previous: &Groups, next: &Groups) -> Result<(), String> {
    let dir = path.parent().ok_or("Missing group directory")?;
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    // Lock the directory because renaming the replacement changes the file inode.
    let directory = fs::File::open(dir).map_err(|e| e.to_string())?;
    directory
        .try_lock()
        .map_err(|e| format!("Cannot lock cell groups: {e}"))?;
    let temp = path.with_extension(format!("{}.tmp", std::process::id()));
    let file = fs::File::create_new(&temp).map_err(|e| e.to_string())?;
    let result = (|| {
        use io::Write;
        let mut file = file;
        writeln!(file, "{}", encode(&describe(next))).map_err(|e| e.to_string())?;
        file.sync_all().map_err(|e| e.to_string())?;
        if &read(path)? != previous {
            return Err("Groups changed. Reopen Cells".into());
        }
        fs::rename(&temp, path).map_err(|e| e.to_string())?;
        Ok(())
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
            farm.notes.get(&(256, [-20, 19])).map(String::as_str),
            Some("Windbreak")
        );
        assert!(decode(&source.replace("-20", "-21")).is_err());
        assert!(decode(&source.replacen("-20", "-19", 1)).is_err());
        assert!(decode(&source.replace(r#""parent":"Valley""#, r#""parent":"Farm""#)).is_err());
        Ok(())
    }

    #[test]
    fn planning_notes_keep_their_scale_and_fit_the_parent() -> Result<(), String> {
        let source = r#"[
          {"name":"Apron","marks":{"cell_m":5120,"detail_cell_m":256,"cells":[],"detail_cells":[],
             "planning":[{"cell_m":128,"cells":[[-1,0]]}]}},
          {"name":"Tower","parent":"Apron","notes":[{"cell_m":16,"cell":[-1,0],"text":"Stairs"},{"cell_m":32,"cell":[-1,0],"text":"ATC"}],
           "marks":{"cell_m":5120,"detail_cell_m":256,"cells":[],"detail_cells":[],
             "planning":[{"cell_m":32,"cells":[[-1,0]]}]}}
        ]"#;
        let reopened = decode(&encode(&describe(&decode(source)?)))?;
        let tower = reopened.get("Tower").ok_or("Tower missing")?;
        assert_eq!(
            tower.notes.get(&(16, [-1, 0])).map(String::as_str),
            Some("Stairs")
        );
        assert_eq!(
            tower.notes.get(&(32, [-1, 0])).map(String::as_str),
            Some("ATC")
        );
        assert!(decode(&source.replacen("[-1,0]", "[0,0]", 1)).is_err());
        assert!(decode(&source.replace("128", "126")).is_err());
        assert!(decode(&source.replace(r#""cell_m":16"#, r#""cell_m":64"#)).is_err());
        assert!(decode(&source.replace(
            r#""cell_m":128"#,
            r#""cell_m":16,"cells":[[-1,0]]},{"cell_m":128"#
        ))
        .is_err());
        Ok(())
    }
}
