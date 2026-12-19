//! Hold is a temporary author action. Never redirect a delayed edit to the
//! scene an agent happens to be looking at when the author resumes.
use super::{object, string, Engine, Project, ProjectSession, Value};
use genos_mcp::json;

struct Edit {
    token: String,
    name: String,
    args: Value,
}

#[derive(Default)]
pub(super) struct Queue(Vec<Edit>);

impl Queue {
    pub fn len(&self) -> usize {
        self.0.len()
    }
    pub fn detach(&mut self, token: &str) {
        self.0.retain(|entry| entry.token != token);
    }

    pub fn enqueue(
        &mut self,
        project: &Project,
        session: &ProjectSession,
        token: &str,
        name: &str,
        params: &Value,
    ) -> Result<Value, String> {
        if name == "scene.save" {
            return Err("Agent edits are on hold. Retry saving after resume.".into());
        }
        if self.len() >= 64 {
            return Err("Agent edit queue is full".into());
        }
        let mut args = params.get("arguments").ok_or("missing arguments")?.clone();
        if args
            .get("expected_revision")
            .and_then(Value::as_u64)
            .is_none()
        {
            return Err("expected_revision is required".into());
        }
        if args.get("scene").is_none() {
            let path = session.active_path();
            let relative = path
                .strip_prefix(&project.root)
                .ok()
                .and_then(|s| s.to_str())
                .ok_or("invalid project scene")?;
            if let Value::Object(fields) = &mut args {
                fields.push(("scene".into(), string(relative)));
            }
        }
        if let Some(id) = args.get("request_id") {
            if self.0.iter().any(|entry| {
                entry.args.get("request_id") == Some(id)
                    && entry.args.get("scene") == args.get("scene")
            }) {
                return Err("request_id is already on hold".into());
            }
        }
        let reply = object([
            ("outcome", string("held")),
            ("applied", json::bool(false)),
            ("scene", args.get("scene").cloned().unwrap_or(Value::Null)),
        ]);
        self.0.push(Edit {
            token: token.into(),
            name: name.into(),
            args,
        });
        Ok(reply)
    }
}

impl Engine {
    pub(super) fn resume_edits(&mut self, project: &Project) {
        if self.held.len() == 0 || self.views.holding() {
            return;
        }
        let pending = std::mem::take(&mut self.held);
        self.views.held(0);
        if !self.views.open() {
            return;
        }
        let mut applied = 0;
        let mut rejected = 0;
        for edit in pending.0 {
            let Some((_, session)) = self.sessions.get(&edit.token) else {
                continue;
            };
            match project
                .verify()
                .and_then(|_| session.execute(&edit.name, &edit.args))
            {
                Ok(_) => applied += 1,
                Err(reason) => {
                    rejected += 1;
                    eprintln!("Rejected held edit: {reason}");
                }
            }
        }
        self.views.report(&format!(
            "Resumed agent edits. {applied} applied, {rejected} rejected."
        ));
    }
}
