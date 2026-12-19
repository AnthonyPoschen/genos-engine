use super::{Change, History};
use crate::json::Value;
use std::mem::size_of;
use std::sync::Arc;

const MIB: usize = 1024 * 1024;
const ALLOCATION: usize = 16;

fn text_bytes(text: &str) -> usize {
    text.len() + ALLOCATION
}

fn json_bytes(value: &Value) -> usize {
    size_of::<Value>()
        + match value {
            Value::String(text) => text_bytes(text),
            Value::Object(entries) => {
                ALLOCATION
                    + entries
                        .iter()
                        .map(|(key, value)| {
                            size_of::<String>() + text_bytes(key) + json_bytes(value)
                        })
                        .sum::<usize>()
            }
            Value::Array(items) => ALLOCATION + items.iter().map(json_bytes).sum::<usize>(),
            Value::Null | Value::Bool(_) | Value::Number(_) => 0,
        }
}

fn index_bytes<T>() -> usize {
    ALLOCATION + 2 * size_of::<usize>() + 2 * size_of::<Arc<T>>()
}

/// Charge the journal's JSON tree and two more trees for typed deltas,
/// including spare vector capacity and sparse field and override maps.
fn edit_bytes(row: &Value) -> usize {
    index_bytes::<Change>() + size_of::<Change>() + 3 * json_bytes(row)
}

fn receipt_bytes(row: &Value) -> usize {
    index_bytes::<Value>() + 2 * json_bytes(row)
}

impl History {
    pub(super) fn push_edit(&mut self, change: Change) {
        self.bytes += edit_bytes(&change.value());
        self.changes.push_back(Arc::new(change));
        self.trim();
    }

    pub(super) fn push_receipt(&mut self, receipt: Value) {
        self.receipt_bytes += receipt_bytes(&receipt);
        self.receipts.push_back(Arc::new(receipt));
        self.trim();
    }

    pub(super) fn trim(&mut self) {
        let budget = self.settings.history_mib.saturating_mul(MIB);
        while self.changes.len() > self.settings.undo_limit || self.bytes > budget {
            let Some(oldest) = self.changes.pop_front() else {
                break;
            };
            self.bytes -= edit_bytes(&oldest.value());
            self.needs_compaction = true;
        }
        while self.receipts.len() > self.settings.receipt_limit {
            let Some(oldest) = self.receipts.pop_front() else {
                break;
            };
            self.receipt_bytes -= receipt_bytes(&oldest);
            self.needs_compaction = true;
        }
    }
}
