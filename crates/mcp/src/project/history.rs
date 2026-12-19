mod retention;

use super::{number, solids::Delta, text, HistorySettings};
use crate::{
    json::{self, array, object, string, Value},
    Host,
};
use genos_scene::saved::{SavedObjects, SavedSolid};
use std::{
    collections::{BTreeSet, HashSet, VecDeque},
    sync::Arc,
};

pub(super) const AUTHOR: &str = "author";

pub(super) enum Action {
    Edit,
    Undo { id: u64, author: bool },
    Redo(u64),
}

pub(super) enum Inverse {
    Remove,
    Restore(SavedSolid),
    Set(Value),
    Batch(Vec<Delta>),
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
        if let Some(rows) = value.as_array() {
            return Ok(Self::Batch(
                rows.iter().map(Delta::restore).collect::<Result<_, _>>()?,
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
            Self::Batch(rows) => array(rows.iter().map(Delta::value).collect()),
        }
    }
}

pub(super) struct Change {
    pub revision: u64,
    pub client: String,
    pub target: String,
    pub inverse: Inverse,
    pub action: Action,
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
                Action::Undo { id, .. } => ("undo_of", number(id)),
                Action::Redo(rev) => ("redo_of", number(rev)),
            },
            (
                "undo_author",
                json::bool(matches!(self.action, Action::Undo { author: true, .. })),
            ),
        ])
    }

    fn targets(&self) -> Vec<(&str, BTreeSet<&str>)> {
        match &self.inverse {
            Inverse::Batch(rows) => rows
                .iter()
                .map(|d| {
                    (
                        d.target.as_str(),
                        d.fields.iter().map(String::as_str).collect(),
                    )
                })
                .collect(),
            Inverse::Set(Value::Object(fields)) => vec![(
                &self.target,
                fields
                    .iter()
                    .map(|(k, _)| k.as_str())
                    .filter(|key| *key != "handle")
                    .collect(),
            )],
            Inverse::Remove | Inverse::Restore(_) | Inverse::Set(_) => {
                vec![(&self.target, BTreeSet::new())]
            }
        }
    }

    pub fn fields(&self) -> Vec<String> {
        let mut fields = BTreeSet::new();
        match &self.inverse {
            Inverse::Batch(rows) => {
                for row in rows {
                    if row.fields.is_empty() {
                        fields.insert(if row.index().is_some() {
                            "remove"
                        } else {
                            "spawn"
                        });
                    } else {
                        fields.extend(row.fields.iter().map(String::as_str));
                    }
                }
            }
            Inverse::Remove => {
                fields.insert("spawn");
            }
            Inverse::Restore(_) => {
                fields.insert("remove");
            }
            Inverse::Set(_) => {
                for (_, keys) in self.targets() {
                    fields.extend(keys);
                }
            }
        }
        fields.into_iter().take(12).map(str::to_owned).collect()
    }

    fn overlaps(&self, other: &Self) -> bool {
        let later = other.targets();
        self.targets().iter().any(|(a, fields)| {
            later.iter().any(|(b, keys)| {
                a == b && (fields.is_empty() || keys.is_empty() || !fields.is_disjoint(keys))
            })
        })
    }
}

#[derive(Clone, Default)]
pub(super) struct History {
    settings: HistorySettings,
    changes: VecDeque<Arc<Change>>,
    receipts: VecDeque<Arc<Value>>,
    bytes: usize,
    receipt_bytes: usize,
    needs_compaction: bool,
}

fn receipt(id: &str, client: &str, revision: u64, target: &str) -> Value {
    object([
        ("request_id", string(id)),
        ("outcome", string("committed")),
        ("client", string(client)),
        ("revision", number(revision)),
        ("handle", string(target)),
    ])
}

fn next_revision(row: &Value, last: &mut u64, revision: u64) -> Result<u64, String> {
    let rev = row
        .get("revision")
        .and_then(Value::as_u64)
        .filter(|r| *r > *last && *r <= revision)
        .ok_or("invalid edit history")?;
    *last = rev;
    Ok(rev)
}

impl History {
    pub fn restore(
        value: &Value,
        host: &Host,
        revision: u64,
        settings: HistorySettings,
    ) -> Result<Self, String> {
        let mut history = Self {
            settings,
            ..Self::default()
        };
        if value.is_null() {
            return Ok(history);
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
        let edits = value
            .get("edits")
            .and_then(Value::as_array)
            .ok_or(invalid)?;
        let receipts = value.get("receipts");
        let mut last = 0;
        for row in edits {
            let rev = next_revision(row, &mut last, revision)?;
            let client = text(row, "client")?;
            let target = text(row, "target")?;
            let action = match (
                row.get("undo_of").and_then(Value::as_u64),
                row.get("redo_of").and_then(Value::as_u64),
            ) {
                (None, None) => Action::Edit,
                (Some(id), None) if id < rev => {
                    let author = if let Some(flag) = row.get("undo_author") {
                        flag.as_bool().ok_or(invalid)?
                    } else {
                        let index = edits
                            .binary_search_by_key(&Some(id), |e| {
                                e.get("revision").and_then(Value::as_u64)
                            })
                            .map_err(|_| invalid)?;
                        text(&edits[index], "client")? == AUTHOR
                    };
                    Action::Undo { id, author }
                }
                (None, Some(id)) if id < rev => Action::Redo(id),
                _ => return Err(invalid.into()),
            };
            if receipts.is_none() {
                if let Some(id) = row.get("request_id").and_then(Value::as_str) {
                    history.push_receipt(receipt(id, client, rev, target));
                }
            }
            history.push_edit(Change {
                revision: rev,
                client: client.into(),
                target: target.into(),
                inverse: Inverse::restore(row.get("inverse").ok_or(invalid)?)?,
                action,
            });
        }
        if let Some(rows) = receipts {
            let mut last = 0;
            for row in rows.as_array().ok_or(invalid)? {
                let rev = next_revision(row, &mut last, revision)?;
                let id = text(row, "request_id")?;
                if id.is_empty() || id.len() > 128 {
                    return Err("invalid request receipt".into());
                }
                history.push_receipt(receipt(id, text(row, "client")?, rev, text(row, "handle")?));
            }
        }
        Ok(history)
    }

    pub fn receipt(&self, id: &str) -> Option<Value> {
        self.receipts
            .iter()
            .rev()
            .find(|row| row.get("request_id").and_then(Value::as_str) == Some(id))
            .map(|row| (**row).clone())
    }

    pub fn push(&mut self, edit: Change, request_id: Option<&str>) {
        if let Some(id) = request_id {
            self.push_receipt(receipt(id, &edit.client, edit.revision, &edit.target));
        }
        self.push_edit(edit);
    }

    pub fn set_limits(&mut self, settings: HistorySettings) -> bool {
        self.settings = settings;
        self.trim();
        if self.needs_compaction {
            self.changes.shrink_to_fit();
            self.receipts.shrink_to_fit();
        }
        self.needs_compaction
    }

    pub fn snapshot(&mut self, host: &Host) -> Value {
        self.needs_compaction = false;
        let (ids, next) = host.solid_ids();
        object([
            ("ids", array(ids.into_iter().map(number).collect())),
            ("next", number(next)),
            (
                "edits",
                array(self.changes.iter().map(|entry| entry.value()).collect()),
            ),
            (
                "receipts",
                array(self.receipts.iter().map(|row| (**row).clone()).collect()),
            ),
        ])
    }

    fn oldest_revision(&self) -> Value {
        self.changes
            .front()
            .map_or(Value::Null, |entry| number(entry.revision))
    }

    pub fn status(&self) -> [(&'static str, Value); 5] {
        let count = |size| number(u64::try_from(size).unwrap_or(u64::MAX));
        [
            ("undo_count", count(self.changes.len())),
            ("history_bytes", count(self.bytes)),
            ("receipt_count", count(self.receipts.len())),
            ("receipt_bytes", count(self.receipt_bytes)),
            ("oldest_revision", self.oldest_revision()),
        ]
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
            .changes
            .iter()
            .filter(|e| e.revision > expected)
            .flat_map(|e| e.targets().into_iter().map(|(id, _)| id))
            .collect();
        Err(json::encode(&object([
            ("error", string("stale revision")),
            ("oldest_revision", self.oldest_revision()),
            (
                "changed_targets_complete",
                json::bool(
                    expected < revision
                        && self
                            .changes
                            .front()
                            .is_some_and(|first| expected >= first.revision - 1),
                ),
            ),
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
        for edit in self.changes.iter().rev() {
            if let Action::Undo { id: original, .. } = edit.action {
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
        self.changes.iter().flat_map(|edit| match &edit.inverse {
            Inverse::Batch(rows) => rows.iter().filter_map(Delta::index).collect::<Vec<_>>(),
            Inverse::Restore(solid) => vec![solid.handle.0],
            Inverse::Remove | Inverse::Set(_) => Vec::new(),
        })
    }

    pub fn redo(&self) -> Result<&Change, String> {
        let mut redone = HashSet::new();
        let mut later = Vec::new();
        for edit in self.changes.iter().rev() {
            let author = match edit.action {
                Action::Redo(undo) => {
                    redone.insert(undo);
                    continue;
                }
                Action::Undo { author, .. } => author,
                Action::Edit => edit.client == AUTHOR,
            };
            if !author {
                later.push(edit);
                continue;
            }
            if matches!(edit.action, Action::Edit) || matches!(edit.inverse, Inverse::Remove) {
                break;
            }
            if redone.contains(&edit.revision) {
                continue;
            }
            if let Some(blocker) = later.into_iter().find(|other| edit.overlaps(other)) {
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
