//! Review summaries have their own lifetime. They never hold a scene snapshot,
//! a private view or an inverse edit alive.
use super::super::{document::Document, json, number, text, HistorySettings, Value};
use std::{collections::VecDeque, time::SystemTime};

pub(super) const MAX_EVENTS: usize = 1024;

pub(super) fn now() -> u64 {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

#[derive(Default)]
pub(in crate::project) struct Timeline(VecDeque<Event>);

struct Event {
    at: u64,
    left: Option<u64>,
    scene: String,
    client: String,
    revision: u64,
    action: String,
    target: String,
    fields: Vec<String>,
}

impl Event {
    fn value(&self, time: u64) -> Value {
        json::object([
            ("at", number(self.at)),
            ("disconnected_at", self.left.map_or(Value::Null, number)),
            ("age_seconds", number(time.saturating_sub(self.at))),
            ("connected", json::bool(self.left.is_none())),
            ("scene", json::string(&self.scene)),
            ("client", json::string(&self.client)),
            ("revision", number(self.revision)),
            ("action", json::string(&self.action)),
            ("target", json::string(&self.target)),
            (
                "fields",
                json::array(self.fields.iter().map(json::string).collect()),
            ),
        ])
    }
}

impl Timeline {
    pub(in crate::project) fn record(&mut self, doc: &Document, previous: u64) {
        if let Some((revision, client, target, action, fields)) =
            doc.last_edit().filter(|e| e.0 > previous)
        {
            self.0.truncate(MAX_EVENTS - 1);
            self.0.push_front(Event {
                at: now(),
                left: None,
                scene: doc.name().into(),
                client: client.into(),
                revision,
                action: action.into(),
                target: target.into(),
                fields: fields.to_vec(),
            });
        }
    }

    pub(super) fn connection(&mut self, client: &str, left: Option<u64>) {
        for event in &mut self.0 {
            if event.client == client {
                event.left = left;
            }
        }
    }

    pub(super) fn prune(&mut self, settings: HistorySettings, time: u64) {
        self.0.retain(|e| {
            time.saturating_sub(e.at) < settings.activity_minutes * 60
                && e.left.is_none_or(|left| {
                    time.saturating_sub(left) < settings.disconnected_minutes * 60
                })
        });
    }

    pub(super) fn len(&self) -> usize {
        self.0.len()
    }

    pub(super) fn value(&self, time: u64, offset: usize, limit: usize) -> Value {
        json::array(
            self.0
                .iter()
                .skip(offset)
                .take(limit)
                .map(|e| e.value(time))
                .collect(),
        )
    }

    pub(super) fn restore(snapshot: &Value, time: u64) -> Result<Self, String> {
        let mut events = VecDeque::new();
        for row in snapshot
            .as_array()
            .ok_or("invalid activity log")?
            .iter()
            .take(MAX_EVENTS)
        {
            let n = |key| {
                row.get(key)
                    .and_then(Value::as_u64)
                    .ok_or("invalid activity number")
            };
            events.push_back(Event {
                at: n("at")?.min(time),
                left: Some(
                    row.get("disconnected_at")
                        .and_then(Value::as_u64)
                        .unwrap_or(time)
                        .min(time),
                ),
                revision: n("revision")?,
                client: text(row, "client")?.into(),
                action: text(row, "action")?.into(),
                scene: text(row, "scene")?.into(),
                target: text(row, "target")?.into(),
                fields: row
                    .get("fields")
                    .and_then(Value::as_array)
                    .unwrap_or_default()
                    .iter()
                    .take(12)
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect(),
            });
        }
        Ok(Self(events))
    }
}
