use super::{Item, Page, Row};
use genos_mcp::{
    json::{int, object, Value},
    ProjectSession,
};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Limit {
    key: &'static str,
    pub label: &'static str,
    unit: &'static str,
    choices: &'static [usize],
}

const MINUTES: &[usize] = &[1, 5, 10, 15, 30, 60, 120, 360, 720, 1440];
static LIMITS: [Limit; 6] = [
    Limit {
        key: "undo_limit",
        label: "Undo steps per scene",
        unit: "",
        choices: &[1, 50, 100, 200, 500, 1000, 5000, 10000],
    },
    Limit {
        key: "history_mib",
        label: "History per scene",
        unit: " MiB",
        choices: &[1, 8, 16, 32, 64, 128, 256, 512],
    },
    Limit {
        key: "receipt_limit",
        label: "Receipts per scene",
        unit: "",
        choices: &[1, 256, 1024, 4096, 8192, 16384, 32768, 65536],
    },
    Limit {
        key: "activity_minutes",
        label: "Keep recent activity",
        unit: " min",
        choices: MINUTES,
    },
    Limit {
        key: "disconnected_minutes",
        label: "Keep after disconnect",
        unit: " min",
        choices: MINUTES,
    },
    Limit {
        key: "idle_minutes",
        label: "Unload idle saved scenes",
        unit: " min",
        choices: MINUTES,
    },
];

impl Limit {
    pub fn text(self, value: usize) -> String {
        format!("{value}{}", self.unit)
    }

    pub fn prompt(self) -> String {
        format!("Type 1 to {} or choose below", self.text(self.max()))
    }

    fn max(self) -> usize {
        self.choices.last().copied().unwrap_or(1)
    }

    pub fn options(self, rows: &mut Vec<Row>, query: &str, current: usize) {
        if query.is_empty() {
            let mut values = self.choices.to_vec();
            if let Err(index) = values.binary_search(&current) {
                values.insert(index, current);
            }
            rows.extend(
                values
                    .into_iter()
                    .map(|v| Row::new(self.text(v), Item::Pick(v))),
            );
        } else if let Some(v) = query
            .parse::<usize>()
            .ok()
            .filter(|v| (1..=self.max()).contains(v))
        {
            rows.push(Row::new(format!("Set to {}", self.text(v)), Item::Pick(v)));
        } else {
            rows.push(Row::new(
                format!("Enter 1 to {}", self.text(self.max())),
                Item::Heading,
            ));
        }
    }
}

pub(super) struct Record {
    pub title: String,
    pub meta: String,
    pub subtitle: String,
    pub detail: String,
}

#[derive(Default)]
pub(super) struct History {
    last: Option<Instant>,
    settings: Option<Value>,
    pub records: Vec<Record>,
    scenes: usize,
}

fn count(item: &Value, key: &str) -> u64 {
    item.get(key).and_then(Value::as_u64).unwrap_or_default()
}

fn text<'a>(item: &'a Value, key: &str) -> &'a str {
    item.get(key).and_then(Value::as_str).unwrap_or("?")
}

fn footprint(bytes: u64) -> String {
    let (scale, unit) = match bytes {
        0..1024 => return format!("{bytes} B"),
        1024..1_048_576 => (1024, "KiB"),
        _ => (1_048_576, "MiB"),
    };
    let tenths = (u128::from(bytes) * 10 + scale / 2) / scale;
    format!("{}.{} {unit}", tenths / 10, tenths % 10)
}

fn scene(item: &Value) -> Record {
    let name = text(item, "scene");
    let state = if item.get("dirty").and_then(Value::as_bool) == Some(true) {
        "Unsaved"
    } else {
        "Saved"
    };
    let meta = format!("r{}   {state}", count(item, "revision"));
    let steps = count(item, "undo_count");
    let bytes = count(item, "history_bytes");
    let receipts = count(item, "receipt_count");
    let receipt_bytes = count(item, "receipt_bytes");
    let oldest = item
        .get("oldest_revision")
        .and_then(Value::as_u64)
        .map_or_else(String::new, |r| format!("   Oldest r{r}"));
    Record {
        title: name.to_owned(),
        detail: format!(
            "{name}  {meta}   Undo {steps} ({bytes} bytes)   Receipts {receipts} ({receipt_bytes} bytes){oldest}   {}",
            text(item, "path")
        ),
        meta,
        subtitle: format!("Undo {steps}   {}   Receipts {receipts}", footprint(bytes)),
    }
}

fn activity(item: &Value) -> Record {
    let client = text(item, "client");
    let title = if client.len() == 32 && client.bytes().all(|c| c.is_ascii_hexdigit()) {
        format!("Agent {}", &client[..8])
    } else {
        client.to_owned()
    };
    let status = if item.get("connected").and_then(Value::as_bool) == Some(false) {
        "offline   "
    } else {
        ""
    };
    let seconds = count(item, "age_seconds");
    let age = if seconds < 60 {
        format!("{seconds}s")
    } else {
        format!("{}m", seconds / 60)
    };
    let meta = format!("r{}   {status}{age} ago", count(item, "revision"));
    let mut subtitle = format!(
        "{}   {}   {}",
        text(item, "scene"),
        text(item, "action"),
        text(item, "target")
    );
    if let Some(fields) = item.get("fields").and_then(Value::as_array) {
        let mut separator = "   ";
        for field in fields.iter().filter_map(Value::as_str) {
            subtitle.push_str(separator);
            subtitle.push_str(field);
            separator = ", ";
        }
    }
    Record {
        title,
        detail: format!("{client}   {meta}   {subtitle}"),
        meta,
        subtitle,
    }
}

impl History {
    pub fn stale(&self) -> bool {
        self.last
            .is_none_or(|last| last.elapsed() >= Duration::from_secs(1))
    }

    pub fn refresh(&mut self, status: &Value) {
        self.last = Some(Instant::now());
        self.settings = status.get("settings").cloned();
        let list = |key| {
            status
                .get(key)
                .and_then(Value::as_array)
                .unwrap_or_default()
        };
        self.records.clear();
        self.records.extend(list("documents").iter().map(scene));
        self.scenes = self.records.len();
        self.records.extend(list("activity").iter().map(activity));
    }

    pub fn value(&self, limit: &Limit) -> usize {
        self.settings
            .as_ref()
            .and_then(|s| s.get(limit.key))
            .and_then(Value::as_u64)
            .and_then(|v| usize::try_from(v).ok())
            .unwrap_or_default()
    }

    pub fn set(
        &mut self,
        limit: &Limit,
        value: usize,
        author: &ProjectSession,
    ) -> Result<(), String> {
        let n = i64::try_from(value).map_err(|e| e.to_string())?;
        let status = author.update_history(&object([(limit.key, int(n))]))?;
        self.refresh(&status);
        Ok(())
    }

    pub fn rows(&self, rows: &mut Vec<Row>) {
        rows.push(Row::new("Project limits", Item::Heading));
        rows.extend(LIMITS.iter().map(|limit| Row::link(Page::Limit(limit))));
        rows.push(Row::new("Open scenes", Item::Heading));
        for (index, entry) in self.records.iter().enumerate() {
            if index == self.scenes {
                rows.push(Row::new("Recent activity", Item::Heading));
            }
            rows.push(Row::new(&entry.detail, Item::Record(index)));
        }
        if self.records.len() == self.scenes {
            rows.push(Row::new("No recent activity", Item::Heading));
        }
    }
}
