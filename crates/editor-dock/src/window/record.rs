//! The change record. Every change to the scene, from a person or an agent,
//! is one entry with its author. Ctrl+Z undoes the person's last change and
//! skips an agent's, so an agent never makes it surprising; "undo agent"
//! undoes the agent's last batch (one `drive` call) as one step. An undo that
//! would write over a later change to the same property is refused, and the
//! message names that change.

use genos_json::Value;

use super::{field_value, Editor, FieldWrite, Removed, Step};

/// Frames an agent's change keeps its ring: about three-quarters of a second.
pub(super) const PULSE_FRAMES: u8 = 45;

/// The most changes kept. The oldest go first.
const HISTORY_LIMIT: usize = 4096;

/// Who made a change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Author {
    /// A person, at the pointer and the keys.
    You,
    /// An agent, through `drive`.
    Agent,
}

impl Author {
    /// The word the record and its errors use.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::You => "you",
            Self::Agent => "an agent",
        }
    }
}

/// One recorded change.
#[derive(Clone, Debug)]
pub(crate) struct Entry {
    id: u64,
    author: Author,
    /// Changes of one author that undo together.
    batch: u64,
    /// What it touched, as (object name, field). A field of `*` is the whole object.
    touches: Vec<(String, String)>,
    label: String,
    /// The tuning session it belongs to, until lock-in or discard.
    session: Option<String>,
    step: Step,
}

/// The pose fields are one value, so a change to any of them touches them all.
fn family(field: &str) -> &str {
    if matches!(field, "x" | "y" | "z" | "rotation" | "scale") {
        "pose"
    } else {
        field
    }
}

fn overlap(a: &(String, String), b: &(String, String)) -> bool {
    a.0 == b.0 && (family(&a.1) == family(&b.1) || a.1 == "*" || b.1 == "*")
}

impl Entry {
    fn clashes(&self, other: &Self) -> Option<&(String, String)> {
        self.touches.iter().find(|mine| other.touches.iter().any(|theirs| overlap(mine, theirs)))
    }
}

impl Entry {
    pub(super) fn session(&self) -> Option<&str> {
        self.session.as_deref()
    }
    pub(super) fn author(&self) -> Author {
        self.author
    }
    pub(super) fn step(&self) -> &Step {
        &self.step
    }
}

impl Editor {
    /// Record one change by the current author, and drop any redo it would write over.
    pub(super) fn record(&mut self, step: Step) {
        let (touches, label) = self.describe_step(&step);
        if self.author == Author::You {
            self.batch = self.batch.saturating_add(1);
        }
        let entry = Entry {
            id: self.next_change,
            author: self.author,
            batch: self.batch,
            touches,
            label,
            session: self.tuning_tag.clone(),
            step,
        };
        self.next_change = self.next_change.saturating_add(1);
        let author = self.author;
        self.redo.retain(|old| old.author != author && old.clashes(&entry).is_none());
        self.undo.push(entry);
        if self.undo.len() > HISTORY_LIMIT {
            self.undo.remove(0);
        }
    }

    fn describe_step(&self, step: &Step) -> (Vec<(String, String)>, String) {
        let star = |name: &str| (name.to_string(), "*".to_string());
        match step {
            Step::Fields(writes) => {
                let touches: Vec<_> = writes.iter().map(|w| (w.name.clone(), w.field.clone())).collect();
                let label = writes.first().map_or_else(String::new, |w| format!("set {} of {}", w.field, w.name));
                (touches, label)
            }
            Step::Rename { before, after, .. } => (vec![star(before), star(after)], format!("rename {before} to {after}")),
            Step::Reparent { child, .. } => {
                let name = self.row_name(*child).unwrap_or_default();
                (vec![star(&name)], format!("reparent {name}"))
            }
            Step::Birth(removed) => (vec![star(&removed.name)], format!("add {}", removed.name)),
            Step::Death(removed) => (vec![star(&removed.name)], format!("delete {}", removed.name)),
        }
    }

    /// An agent changed the scene outside `drive` (an MCP edit). `old` is the
    /// scene before it. Each pose or colour that differs on an object that
    /// lived through the edit, each object born and each object that died is
    /// recorded, as one agent batch, so Ctrl+Z skips it and "undo agent"
    /// reverses it.
    pub(super) fn record_outside_edit(&mut self, mut old: genos_scene::Scene) {
        let mut writes = Vec::new();
        for row in &self.rows {
            if !old.object_world().alive(row.handle) {
                continue;
            }
            for field in ["x", "color"] {
                let (Ok(before), Ok(after)) =
                    (field_value(&old, row.handle, field), field_value(&self.scene, row.handle, field))
                else {
                    continue;
                };
                if format!("{before:?}") != format!("{after:?}") {
                    writes.push(FieldWrite {
                        name: row.name.clone(),
                        handle: row.handle,
                        field: field.to_string(),
                        before,
                        after,
                    });
                }
            }
        }
        let born: Vec<_> = self
            .rows
            .iter()
            .filter(|row| !old.object_world().alive(row.handle))
            .filter_map(|row| self.snapshot(row.handle).ok())
            .collect();
        // Deaths are read from the old scene, so put it in place for a moment.
        std::mem::swap(&mut self.scene, &mut old);
        self.rebuild();
        let died: Vec<_> = self
            .rows
            .iter()
            .filter(|row| !old.object_world().alive(row.handle))
            .filter_map(|row| self.snapshot(row.handle).ok())
            .collect();
        std::mem::swap(&mut self.scene, &mut old);
        self.rebuild();
        if writes.is_empty() && born.is_empty() && died.is_empty() {
            return;
        }
        self.mark_agent_edit(&writes, &born, &died);
        let was = self.author;
        self.author = Author::Agent;
        self.batch = self.batch.saturating_add(1);
        if !writes.is_empty() {
            self.record(Step::Fields(writes));
        }
        for removed in born {
            self.record(Step::Birth(removed));
        }
        for removed in died {
            self.record(Step::Death(removed));
        }
        self.author = was;
    }

    /// Say what an agent just changed: one line under the viewport, and a
    /// brief ring round each object that is still there.
    fn mark_agent_edit(&mut self, writes: &[FieldWrite], born: &[Removed], died: &[Removed]) {
        let mut names: Vec<&str> = Vec::new();
        for name in writes
            .iter()
            .map(|write| write.name.as_str())
            .chain(born.iter().map(|removed| removed.name.as_str()))
            .chain(died.iter().map(|removed| removed.name.as_str()))
        {
            if !names.contains(&name) {
                names.push(name);
            }
        }
        self.note = match (names.as_slice(), writes.first(), born.first(), died.first()) {
            ([name], Some(write), None, None) if write.field == "color" => format!("an agent recoloured {name}"),
            ([name], Some(_), None, None) => format!("an agent moved {name}"),
            ([name], None, Some(_), None) => format!("an agent added {name}"),
            ([name], None, None, Some(_)) => format!("an agent deleted {name}"),
            (list, ..) => format!("an agent changed {} objects", list.len()),
        };
        self.pulse = self
            .rows
            .iter()
            .filter(|row| names.contains(&row.name.as_str()))
            .map(|row| (row.handle, PULSE_FRAMES))
            .collect();
    }

    /// How many of `entries` an agent's undo can step back: its batches.
    pub(super) fn agent_batches(entries: &[Entry]) -> usize {
        let mut seen: Vec<u64> = Vec::new();
        for entry in entries.iter().filter(|entry| entry.author == Author::Agent) {
            if !seen.contains(&entry.batch) {
                seen.push(entry.batch);
            }
        }
        seen.len()
    }

    /// Undo `who`'s last batch as one step.
    pub(super) fn undo_by(&mut self, who: Author) -> Result<(), String> {
        let Some(last) = self.undo.iter().rposition(|entry| entry.author == who) else {
            return Err(if self.undo.is_empty() {
                "undo ring is empty".to_string()
            } else {
                format!("nothing of {}'s to undo", who.name())
            });
        };
        let batch = self.undo[last].batch;
        let at: Vec<usize> =
            (0..self.undo.len()).filter(|&i| self.undo[i].author == who && self.undo[i].batch == batch).collect();
        for &i in &at {
            for later in self.undo.iter().skip(i.saturating_add(1)).enumerate() {
                let index = i.saturating_add(1).saturating_add(later.0);
                if at.contains(&index) {
                    continue;
                }
                if let Some((object, field)) = self.undo[i].clashes(later.1) {
                    return Err(format!(
                        "blocked: change {} by {} to {object} {field} came after: {}",
                        later.1.id,
                        later.1.author.name(),
                        later.1.label
                    ));
                }
            }
        }
        let mut taken: Vec<(usize, Entry)> = at.iter().rev().map(|&i| (i, self.undo.remove(i))).collect();
        taken.reverse();
        let mut failure = None;
        let mut done = 0_usize;
        for (_, entry) in taken.iter_mut().rev() {
            if let Err(err) = self.revert_step(&mut entry.step) {
                failure = Some(err);
                break;
            }
            done = done.saturating_add(1);
        }
        if let Some(err) = failure {
            let from = taken.len().saturating_sub(done);
            for (_, entry) in taken.iter_mut().skip(from) {
                let _ = self.reapply_step(&mut entry.step);
            }
            for (i, entry) in taken {
                self.undo.insert(i, entry);
            }
            return Err(err);
        }
        self.redo.extend(taken.into_iter().map(|(_, entry)| entry));
        self.rebuild();
        Ok(())
    }

    /// Redo `who`'s last undone batch.
    pub(super) fn redo_by(&mut self, who: Author) -> Result<(), String> {
        let Some(last) = self.redo.iter().rposition(|entry| entry.author == who) else {
            return Err("redo ring is empty".into());
        };
        let batch = self.redo[last].batch;
        let at: Vec<usize> =
            (0..self.redo.len()).filter(|&i| self.redo[i].author == who && self.redo[i].batch == batch).collect();
        let mut taken: Vec<(usize, Entry)> = at.iter().rev().map(|&i| (i, self.redo.remove(i))).collect();
        taken.reverse();
        let mut failure = None;
        let mut done = 0_usize;
        for (_, entry) in &mut taken {
            if let Err(err) = self.reapply_step(&mut entry.step) {
                failure = Some(err);
                break;
            }
            done = done.saturating_add(1);
        }
        if let Some(err) = failure {
            for (_, entry) in taken.iter_mut().take(done).rev() {
                let _ = self.revert_step(&mut entry.step);
            }
            for (i, entry) in taken {
                self.redo.insert(i, entry);
            }
            return Err(err);
        }
        self.undo.extend(taken.into_iter().map(|(_, entry)| entry));
        self.rebuild();
        Ok(())
    }

    /// The last changes, newest first, for `inspect`.
    pub(super) fn changes_json(&self) -> Value {
        let list = self
            .undo
            .iter()
            .rev()
            .take(32)
            .map(|entry| {
                genos_json::object([
                    ("id", genos_json::int(i64::try_from(entry.id).unwrap_or(0))),
                    ("author", genos_json::string(entry.author.name().to_string())),
                    ("label", genos_json::string(entry.label.clone())),
                ])
            })
            .collect();
        genos_json::array(list)
    }
}
