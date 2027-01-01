use crate::wire;
use genos_ask::{AgentAction, AskAgents};
use genos_editor_dock::AskInbox;
use genos_mcp::{
    camera_value,
    json::{array, int, object, string, Value},
    ProjectPicture,
};
use std::collections::BTreeMap;

#[derive(Default)]
pub(super) struct Ask {
    pub inbox: AskInbox,
    // Stable project handles and revisions do not belong to the standalone dock.
    targets: BTreeMap<i64, Target>,
}

struct Target {
    path: String,
    revision: i64,
    camera: Value,
    selection: Option<String>,
}

impl Ask {
    pub(super) fn new() -> Self {
        Self::default()
    }

    /// Capture the project view once when the author sends, and drop cancelled targets.
    pub(super) fn reconcile(&mut self, picture: &ProjectPicture) {
        self.targets
            .retain(|id, _| self.inbox.ids().any(|pending| pending == *id));
        for id in self.inbox.ids() {
            self.targets.entry(id).or_insert_with(|| Target {
                path: picture.path.display().to_string(),
                revision: i64::try_from(picture.revision).unwrap_or(i64::MAX),
                camera: camera_value(&picture.camera),
                selection: picture.selection.clone(),
            });
        }
    }

    fn requests(&self) -> Value {
        array(
            self.inbox
                .messages()
                .map(|(id, mut row)| {
                    let target = &self.targets[&id];
                    let walkthrough = row.get("timeline").is_some();
                    if let Value::Object(fields) = &mut row {
                        // Keep the project API's stable selection id and camera. Also
                        // expose the full dock selection and original recording pose.
                        for (key, _) in fields.iter_mut() {
                            match key.as_str() {
                                "selection" => *key = "subjects".into(),
                                "camera" => *key = "subject_camera".into(),
                                _ => (),
                            }
                        }
                        fields.extend([
                            ("path".into(), string(&target.path)),
                            ("revision".into(), int(target.revision)),
                            ("camera".into(), target.camera.clone()),
                            (
                                "selection".into(),
                                if walkthrough {
                                    Value::Null
                                } else {
                                    target.selection.as_ref().map_or(Value::Null, string)
                                },
                            ),
                        ]);
                    }
                    row
                })
                .collect(),
        )
    }

    pub(super) fn context(&mut self, token: &str, args: &Value) -> Result<Value, String> {
        let action = self
            .inbox
            .agents
            .apply(Some(token), args, self.targets.keys().copied())?;
        if let AgentAction::Acknowledge(id) = action {
            self.targets
                .remove(&id)
                .ok_or_else(|| format!("no pending request with id {id}"))?;
            self.inbox.remove(id);
        }
        let mut result = object([
            ("agents", self.inbox.agents.roster()),
            ("requests", self.requests()),
        ]);
        if let AgentAction::Registered(agent) = action {
            wire::fields(&mut result)?.push(("agent".into(), string(agent)));
        }
        Ok(result)
    }

    pub(super) fn detach(&mut self, token: &str) {
        self.inbox.agents.detach(token);
    }

    pub(super) fn summary(&self) -> (usize, usize) {
        (self.inbox.ids().len(), self.inbox.agents.listeners())
    }

    pub(super) fn snapshot(&self) -> Value {
        object([
            ("serial", int(self.inbox.serial)),
            ("agents", self.inbox.agents.snapshot()),
            ("requests", self.requests()),
        ])
    }

    pub(super) fn restore(&mut self, state: &Value) -> Result<(), String> {
        let serial = state
            .get("serial")
            .and_then(Value::as_i64)
            .filter(|id| *id >= 0)
            .ok_or("invalid Ask serial")?;
        let requests = state
            .get("requests")
            .and_then(Value::as_array)
            .ok_or("missing Ask requests")?;
        let mut ids = Vec::new();
        let mut targets = BTreeMap::new();
        let mut inbox = AskInbox::default();
        inbox.serial = serial;
        for row in requests {
            let id = row
                .get("id")
                .and_then(Value::as_i64)
                .filter(|id| *id > ids.last().copied().unwrap_or(0) && *id <= serial)
                .ok_or("invalid Ask request id")?;
            let text = wire::text(row, "text")?;
            AskAgents::validate_request(&text, false, targets.len())?;
            let selection = match row.get("selection") {
                Some(Value::Null) => None,
                _ => Some(wire::text(row, "selection")?),
            };
            let camera = row.get("camera").ok_or("missing Ask camera")?.clone();
            inbox.restore_text(
                id,
                text,
                wire::text(row, "scene")?,
                row.get("subject_camera").unwrap_or(&camera).clone(),
                row.get("subjects")
                    .cloned()
                    .unwrap_or_else(|| array(vec![])),
                row.get("marked_cells").cloned().unwrap_or(Value::Null),
            );
            targets.insert(
                id,
                Target {
                    path: wire::text(row, "path")?,
                    revision: row
                        .get("revision")
                        .and_then(Value::as_i64)
                        .filter(|revision| *revision >= 0)
                        .ok_or("invalid Ask revision")?,
                    camera,
                    selection,
                },
            );
            ids.push(id);
        }
        inbox.agents = AskAgents::restore(state.get("agents").ok_or("missing Ask agents")?, &ids)?;
        *self = Self { inbox, targets };
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use genos_mcp::json;
    use genos_scene::{Camera, Floor, Scene, Vec3};

    impl Ask {
        fn submit(&mut self, picture: &ProjectPicture, text: &str) -> Result<(), String> {
            let mut editor = genos_editor_dock::Editor::embedded();
            editor.set_scene_name(&picture.name);
            editor.swap_inbox(&mut self.inbox);
            editor.drive(&json::encode(&object([
                ("do", string("ask")),
                ("text", string(text)),
            ])))?;
            editor.swap_inbox(&mut self.inbox);
            self.reconcile(picture);
            Ok(())
        }
    }

    fn picture() -> ProjectPicture {
        ProjectPicture {
            terrain: None,
            name: "workshop".into(),
            path: "/studio/workshop.scene".into(),
            revision: 5,
            dirty: false,
            preview: false,
            selection: None,
            overrides: std::sync::Arc::default(),
            solid_ids: [].into(),
            scene: Scene::empty(Floor {
                position: Vec3::new(0., 0., 0.),
                half_x: 1.,
                half_z: 1.,
                color: [1.; 3],
            })
            .into(),
            camera: Camera::new(2., 3., 0.),
        }
    }

    fn first(reply: &Value) -> Result<&Value, String> {
        reply
            .get("requests")
            .and_then(Value::as_array)
            .and_then(|rows| rows.first())
            .ok_or("missing queued request".into())
    }

    #[test]
    fn live_upgrade_keeps_the_authors_target_and_the_connection_that_claimed_it(
    ) -> Result<(), String> {
        let mut queue = Ask::new();
        let mut author = picture();
        author.selection = Some("solid:1".into());
        queue.submit(&author, "  Move this shelf  ")?;
        author.selection = None;
        author.name = "garden".into();
        author.camera = Camera::new(9., 0., 0.);
        let registration = queue.context("first", &object([("register", string("Ada"))]))?;
        let agent = registration.get("agent").ok_or("no agent id")?.clone();
        let id = first(&registration)?
            .get("id")
            .ok_or("no request id")?
            .clone();
        queue.context(
            "first",
            &object([("agent", agent.clone()), ("claim", id.clone())]),
        )?;
        let mut restored = Ask::new();
        restored.restore(&json::parse(&json::encode(&queue.snapshot()))?)?;
        let ack = object([("agent", agent), ("ack", id.clone())]);
        assert!(restored.context("other", &ack).is_err());
        let context = restored.context("other", &object([]))?;
        assert!(context.get("agent").is_none());
        let item = first(&context)?;
        assert_eq!(item.get("claimed_by"), Some(&string("Ada")));
        assert_eq!(item.get("text"), Some(&string("Move this shelf")));
        assert_eq!(item.get("scene"), Some(&string("workshop")));
        assert_eq!(item.get("selection"), Some(&string("solid:1")));
        assert_eq!(item.get("revision"), Some(&int(5)));
        assert_eq!(
            item.get("camera")
                .and_then(|v| v.get("position"))
                .and_then(Value::as_array)
                .and_then(|a| a.first())
                .and_then(Value::as_f64),
            Some(2.)
        );
        restored.context("first", &ack)?;
        assert_eq!(restored.summary(), (0, 1));
        restored.submit(&author, "Plant trees")?;
        assert_ne!(
            first(&restored.context("other", &object([]))?)?.get("id"),
            Some(&id)
        );
        Ok(())
    }

    #[test]
    fn closing_stdio_releases_its_claim_and_registration() -> Result<(), String> {
        let mut queue = Ask::new();
        queue.submit(&picture(), "Keep this")?;
        let registration = queue.context("first", &object([("register", string("Ada"))]))?;
        let agent = registration.get("agent").ok_or("no agent id")?.clone();
        let claim = object([("agent", agent), ("claim", int(1))]);
        queue.context("first", &claim)?;
        queue.detach("first");
        assert_eq!(queue.summary(), (1, 0));
        assert!(queue.context("first", &claim).is_err());
        let context = queue.context("other", &object([("register", string("Ada"))]))?;
        assert_eq!(first(&context)?.get("claimed_by"), Some(&Value::Null));
        Ok(())
    }
}
