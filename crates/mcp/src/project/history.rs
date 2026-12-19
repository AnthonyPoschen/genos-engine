use super::{number, text};
use crate::{
    json::{self, array, object, string, Value},
    Host,
};
use genos_scene::saved::{SavedObjects, SavedSolid};
use std::collections::{BTreeSet, HashSet};

pub(super) const AUTHOR: &str = "author";

pub(super) enum Action {
    Edit,
    Undo(u64),
    Redo(u64),
}

pub(super) enum Inverse {
    Remove,
    Restore(SavedSolid),
    Set(Value),
}

impl Inverse {
    fn restore(value: &Value) -> Result<Self, String> {
        if value.is_null() {
            return Ok(Self::Remove);
        }
        if let Some(line) = value.as_str() {
            let mut saved = SavedObjects::default();
            saved.push(
                "solid",
                &line.split_whitespace().skip(1).collect::<Vec<_>>(),
            )?;
            return Ok(Self::Restore(
                saved.solids.pop().ok_or("missing removed solid")?,
            ));
        }
        Ok(Self::Set(value.clone()))
    }

    fn value(&self) -> Value {
        match self {
            Self::Remove => Value::Null,
            Self::Restore(solid) => {
                let saved = SavedObjects {
                    solids: vec![solid.clone()],
                    ..SavedObjects::default()
                };
                string(&saved.lines()[0])
            }
            Self::Set(patch) => patch.clone(),
        }
    }
}

pub(super) struct Change {
    pub revision: u64,
    pub client: String,
    pub target: String,
    pub inverse: Inverse,
    pub action: Action,
    pub request_id: Option<String>,
}

impl Change {
    fn value(&self) -> Value {
        object([
            ("revision", number(self.revision)),
            ("client", string(&self.client)),
            ("target", string(&self.target)),
            ("inverse", self.inverse.value()),
            match self.action {
                Action::Edit => ("undo_of", Value::Null),
                Action::Undo(rev) => ("undo_of", number(rev)),
                Action::Redo(rev) => ("redo_of", number(rev)),
            },
            (
                "request_id",
                self.request_id.as_ref().map_or(Value::Null, string),
            ),
        ])
    }

    fn overlaps(&self, other: &Self) -> bool {
        if self.target != other.target {
            return false;
        }
        let (Inverse::Set(Value::Object(fields)), Inverse::Set(patch)) =
            (&self.inverse, &other.inverse)
        else {
            return true;
        };
        fields
            .iter()
            .any(|(key, _)| key != "handle" && patch.get(key).is_some())
    }
}

#[derive(Default)]
pub(super) struct History(Vec<Change>);

impl History {
    pub fn restore(value: &Value, host: &Host, revision: u64) -> Result<Self, String> {
        if value.is_null() {
            return Ok(Self::default());
        }
        let invalid = "invalid edit history";
        let ids = value
            .get("ids")
            .and_then(Value::as_array)
            .ok_or(invalid)?
            .iter()
            .map(Value::as_u64)
            .collect::<Option<Vec<_>>>()
            .ok_or(invalid)?;
        host.restore_solid_ids(
            ids,
            value.get("next").and_then(Value::as_u64).ok_or(invalid)?,
        )?;
        let mut changes = Vec::new();
        let mut last = 0;
        for row in value
            .get("edits")
            .and_then(Value::as_array)
            .ok_or(invalid)?
        {
            let rev = row.get("revision").and_then(Value::as_u64).ok_or(invalid)?;
            if rev <= last || rev > revision {
                return Err(invalid.into());
            }
            last = rev;
            changes.push(Change {
                revision: rev,
                client: text(row, "client")?.into(),
                target: text(row, "target")?.into(),
                inverse: Inverse::restore(row.get("inverse").ok_or(invalid)?)?,
                action: match (
                    row.get("undo_of").and_then(Value::as_u64),
                    row.get("redo_of").and_then(Value::as_u64),
                ) {
                    (None, None) => Action::Edit,
                    (Some(id), None) if id < rev => Action::Undo(id),
                    (None, Some(id)) if id < rev => Action::Redo(id),
                    _ => return Err(invalid.into()),
                },
                request_id: row
                    .get("request_id")
                    .and_then(Value::as_str)
                    .map(str::to_owned),
            });
        }
        Ok(Self(changes))
    }

    pub fn receipt(&self, id: &str) -> Option<Value> {
        let change = self
            .0
            .iter()
            .rev()
            .find(|c| c.request_id.as_deref() == Some(id))?;
        Some(object([
            ("request_id", string(id)),
            ("outcome", string("committed")),
            ("client", string(&change.client)),
            ("revision", number(change.revision)),
            ("handle", string(&change.target)),
        ]))
    }

    pub fn push(&mut self, edit: Change) {
        self.0.push(edit);
    }

    pub fn snapshot(&self, host: &Host, extra: &Change) -> Value {
        let (ids, next) = host.solid_ids();
        object([
            ("ids", array(ids.into_iter().map(number).collect())),
            ("next", number(next)),
            (
                "edits",
                array(self.0.iter().chain([extra]).map(Change::value).collect()),
            ),
        ])
    }

    pub fn check(&self, args: &Value, revision: u64, client: &str) -> Result<(), String> {
        let expected = args
            .get("expected_revision")
            .and_then(Value::as_u64)
            .ok_or("expected_revision is required. Read the scene first.")?;
        if expected == revision {
            return Ok(());
        }
        let targets: BTreeSet<_> = self
            .0
            .iter()
            .filter(|e| e.revision > expected)
            .map(|e| e.target.as_str())
            .collect();
        Err(json::encode(&object([
            ("error", string("stale revision")),
            ("revision", number(revision)),
            ("client", string(client)),
            (
                "changed_targets",
                array(targets.into_iter().map(string).collect()),
            ),
        ])))
    }

    pub fn undo(&self, client: Option<&str>) -> Result<&Change, String> {
        let mut undone = HashSet::new();
        let mut later: Vec<&Change> = Vec::new();
        for edit in self.0.iter().rev() {
            if let Action::Undo(original) = edit.action {
                undone.insert(original);
                continue;
            }
            if undone.contains(&edit.revision) {
                continue;
            }
            if client.map_or(edit.client != AUTHOR, |id| id == edit.client) {
                if let Some(blocker) = later.iter().find(|other| edit.overlaps(other)) {
                    return Err(format!(
                        "{} changed at revision {}. Undo would overwrite a later edit.",
                        edit.target, blocker.revision
                    ));
                }
                return Ok(edit);
            }
            later.push(edit);
        }
        Err(match client {
            None => "no agent edit to undo",
            Some(_) => "no edit by this client to undo",
        }
        .into())
    }

    pub fn reserved_indices(&self) -> impl Iterator<Item = u32> + '_ {
        self.0
            .iter()
            .rev()
            .take_while(|edit| edit.client != AUTHOR || !matches!(edit.action, Action::Edit))
            .filter_map(|edit| match &edit.inverse {
                Inverse::Restore(solid) if edit.client == AUTHOR => Some(solid.handle.0),
                Inverse::Restore(_) | Inverse::Set(_) | Inverse::Remove => None,
            })
    }

    pub fn redo(&self) -> Result<&Change, String> {
        let mut redone = HashSet::new();
        let mut later = Vec::new();
        for edit in self.0.iter().rev() {
            let original = match edit.action {
                Action::Redo(undo) => {
                    redone.insert(undo);
                    continue;
                }
                Action::Undo(id) => {
                    let index = self
                        .0
                        .binary_search_by_key(&id, |e| e.revision)
                        .map_err(|_| "missing original edit")?;
                    &self.0[index]
                }
                Action::Edit => edit,
            };
            if original.client != AUTHOR {
                later.push(original);
                continue;
            }
            if matches!(edit.action, Action::Edit) || matches!(edit.inverse, Inverse::Remove) {
                break;
            }
            if redone.contains(&edit.revision) {
                continue;
            }
            if let Some(blocker) = later.into_iter().find(|other| original.overlaps(other)) {
                return Err(format!(
                    "{} changed at revision {}. Redo would overwrite another edit.",
                    edit.target, blocker.revision
                ));
            }
            return Ok(edit);
        }
        Err("no author edit to redo".into())
    }
}
