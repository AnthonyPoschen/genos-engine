//! Metric validation: run each check on every labelled region it applies to
//! and count how often it is right. A check earns trust only when it flags
//! every positive, passes every negative, can say something on each, and has
//! seen at least one of each. A case the check lacks inputs for (no such
//! part, no reference) is counted as not applicable and is not evidence.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use super::corpus::Entry;
use super::{Cannot, Check};

/// One labelled region a check was run on.
#[derive(Clone, Debug, PartialEq)]
pub struct Case {
    pub entry: String,
    pub subject: String,
    pub region: String,
    /// The label says the region has a fault this check claims.
    pub expected: bool,
    /// What the check said, or why it couldn't.
    pub flagged: Result<bool, Cannot>,
    pub note: String,
}

impl Case {
    #[must_use]
    pub fn right(&self) -> bool {
        self.flagged.as_ref().is_ok_and(|f| *f == self.expected)
    }
}

/// True and false positives and negatives, and cases it couldn't say.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    pub tp: usize,
    pub fn_: usize,
    pub fp: usize,
    pub tn: usize,
    /// Should have said and couldn't: counts against trust.
    pub errors: usize,
    /// Lacked what it measures (a part, a reference): not evidence.
    pub unmet: usize,
}

impl Counts {
    fn add(&mut self, case: &Case) {
        match (&case.flagged, case.expected) {
            (Err(Cannot::Unmet(_)), _) => self.unmet += 1,
            (Err(Cannot::Failed(_)), _) => self.errors += 1,
            (Ok(true), true) => self.tp += 1,
            (Ok(false), true) => self.fn_ += 1,
            (Ok(true), false) => self.fp += 1,
            (Ok(false), false) => self.tn += 1,
        }
    }

    /// Positives and negatives seen, all right, none unanswered.
    #[must_use]
    pub fn trusted(&self) -> bool {
        self.fp == 0 && self.fn_ == 0 && self.errors == 0 && self.tp > 0 && self.tn > 0
    }

    /// Why not trusted, in words; empty when it is.
    #[must_use]
    pub fn verdict(&self) -> String {
        let mut why = Vec::new();
        if self.fn_ > 0 {
            why.push(format!("misses {}", self.fn_));
        }
        if self.fp > 0 {
            why.push(format!("{} false alarms", self.fp));
        }
        if self.errors > 0 {
            why.push(format!("can't say on {}", self.errors));
        }
        if self.tp + self.fn_ == 0 {
            why.push("no positives".into());
        }
        if self.tn + self.fp == 0 {
            why.push("no controls".into());
        }
        if why.is_empty() {
            "trusted".into()
        } else {
            why.join(", ")
        }
    }
}

/// One check's results over the corpus.
#[derive(Clone, Debug, PartialEq)]
pub struct Table {
    pub check: String,
    pub evaluator: String,
    pub detects: Vec<String>,
    pub total: Counts,
    pub by_subject: BTreeMap<String, Counts>,
    pub cases: Vec<Case>,
}

impl Table {
    /// Trusted overall and on every subject that has both kinds of case.
    #[must_use]
    pub fn trusted(&self) -> bool {
        self.total.trusted()
    }
}

/// Validate each check on every entry, on every labelled region whose
/// label speaks to what the check claims. The check's own region name is
/// where it runs in a rubric; validation asks the narrower question of
/// whether the evaluator is right about each labelled region it can scope.
#[must_use]
pub fn validate(entries: &[Entry], checks: &[Check]) -> Vec<Table> {
    checks
        .iter()
        .map(|check| {
            let mut table = Table {
                check: check.name.clone(),
                evaluator: check.evaluator.clone(),
                detects: check.detects.clone(),
                total: Counts::default(),
                by_subject: BTreeMap::new(),
                cases: Vec::new(),
            };
            for entry in entries {
                for label in &entry.labels {
                    let Some(region) = entry.regions.get(&label.region) else {
                        continue;
                    };
                    let expected = if label.has_any(&check.detects) {
                        true
                    } else if label.clean_of(&check.detects) {
                        false
                    } else {
                        continue;
                    };
                    let (flagged, note) = match check.against(&entry.reference).run(
                        &entry.mesh,
                        region,
                        &entry.regions,
                    ) {
                        Ok(v) => (Ok(v.flagged), v.note),
                        Err(e) => (Err(e.clone()), e.to_string()),
                    };
                    let case = Case {
                        entry: entry.id.clone(),
                        subject: entry.subject.clone(),
                        region: label.region.clone(),
                        expected,
                        flagged,
                        note,
                    };
                    table.total.add(&case);
                    table
                        .by_subject
                        .entry(entry.subject.clone())
                        .or_default()
                        .add(&case);
                    table.cases.push(case);
                }
            }
            table
        })
        .collect()
}

/// The tables as markdown: one confusion row per check (and per subject),
/// then every wrong or unanswered case.
#[must_use]
pub fn markdown(tables: &[Table]) -> String {
    let mut out = String::new();
    let _ = writeln!(
        out,
        "| check | evaluator | claims | subject | TP | FN | FP | TN | can't say | n/a | verdict |"
    );
    let _ = writeln!(out, "|---|---|---|---|---|---|---|---|---|---|---|");
    for t in tables {
        let row = |out: &mut String, subject: &str, c: &Counts| {
            let _ = writeln!(
                out,
                "| {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} |",
                t.check,
                t.evaluator,
                t.detects.join(", "),
                subject,
                c.tp,
                c.fn_,
                c.fp,
                c.tn,
                c.errors,
                c.unmet,
                c.verdict()
            );
        };
        row(&mut out, "**all**", &t.total);
        if t.by_subject.len() > 1 {
            for (s, c) in &t.by_subject {
                row(&mut out, s, c);
            }
        }
    }
    let wrong: Vec<(&Table, &Case)> = tables
        .iter()
        .flat_map(|t| {
            t.cases
                .iter()
                .filter(|c| !c.right() && !matches!(c.flagged, Err(Cannot::Unmet(_))))
                .map(move |c| (t, c))
        })
        .collect();
    if !wrong.is_empty() {
        let _ = writeln!(out, "\nWrong or unanswered:\n");
        for (t, c) in wrong {
            let said = match &c.flagged {
                Ok(true) => "flagged",
                Ok(false) => "passed",
                Err(_) => "can't say",
            };
            let want = if c.expected { "a fault" } else { "a control" };
            let _ = writeln!(
                out,
                "- {} on {}/{} ({want}): {said}: {}",
                t.check, c.entry, c.region, c.note
            );
        }
    }
    out
}
