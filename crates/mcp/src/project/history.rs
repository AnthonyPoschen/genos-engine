use super::{number, text};
use crate::{
    json::{self, array, object, string, Value},
    Host,
};
use std::collections::{BTreeSet, HashSet};

pub(super) struct Change {
    pub revision: u64,
    pub client: String,
    pub target: String,
    // A spawn has no prior fields. Its inverse removes the new solid.
    pub inverse: Value,
    pub undo_of: Option<u64>,
    pub request_id: Option<String>,
}

impl Change {
    fn value(&self) -> Value {
        object([
            ("revision", number(self.revision)),
            ("client", string(&self.client)),
            ("target", string(&self.target)),
            ("inverse", self.inverse.clone()),
            ("undo_of", self.undo_of.map_or(Value::Null, number)),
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
        let Value::Object(fields) = &self.inverse else {
            return true;
        };
        other.inverse.is_null()
            || fields
                .iter()
                .any(|(k, _)| k != "handle" && other.inverse.get(k).is_some())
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
                inverse: row.get("inverse").ok_or(invalid)?.clone(),
                undo_of: row.get("undo_of").and_then(Value::as_u64),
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

    pub fn undo(&self, client: &str) -> Result<&Change, String> {
        let mut undone = HashSet::new();
        let mut later: Vec<&Change> = Vec::new();
        for edit in self.0.iter().rev() {
            if let Some(original) = edit.undo_of {
                undone.insert(original);
                continue;
            }
            if undone.contains(&edit.revision) {
                continue;
            }
            if edit.client == client {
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
        Err("no edit by this client to undo".into())
    }
}
