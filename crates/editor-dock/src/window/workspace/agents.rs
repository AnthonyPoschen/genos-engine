use super::controls::Act;
use super::draw::{rect, Frame, BG, MINT, MUTED, SOFT, TEXT};
use super::{Editor, Rect};
use crate::ExposedObject;
use genos_ask::AgentAction;
use genos_json::{string, Value};

#[cfg(test)]
mod tests;

impl Editor {
    /// Read Ask, register a listener, or claim a pending request.
    ///
    /// # Errors
    /// The registration, request, or operation is invalid or the claim belongs to another agent.
    pub fn agent_context(&mut self, args: &Value) -> Result<Value, String> {
        self.agent_context_with_objects(args, [])
    }

    /// Include the game's current objects in this context reply only.
    /// Audio chunks and walkthrough pages keep their separate formats.
    ///
    /// # Errors
    /// An object id repeats, a kind is blank, or the context request is invalid.
    pub fn agent_context_with_objects(
        &mut self,
        args: &Value,
        objects: impl IntoIterator<Item = ExposedObject>,
    ) -> Result<Value, String> {
        if args.get("audio").is_some() || args.get("events").is_some() {
            return super::inbox::read_attachment(&self.workspace.requests, args);
        }
        let objects = ExposedObject::list(objects)?;
        let mut reply = self.context_reply(args)?;
        if let Value::Object(fields) = &mut reply {
            fields.push(("objects".into(), objects));
        }
        Ok(reply)
    }

    fn context_reply(&mut self, args: &Value) -> Result<Value, String> {
        let ids = self.workspace.requests.iter().map(|request| request.id);
        let action = self.workspace.agents.apply(None, args, ids)?;
        match action {
            AgentAction::Registered(token) => {
                let mut reply = self.workspace_json();
                if let Value::Object(fields) = &mut reply {
                    fields.push(("agent".into(), string(token)));
                }
                return Ok(reply);
            }
            AgentAction::Claimed { name, id } => {
                self.notify(&format!("{name} picked up request #{id}"));
            }
            AgentAction::Acknowledge(id) => self.acknowledge(id)?,
            AgentAction::Current => (),
        }
        Ok(self.workspace_json())
    }

    pub(super) fn agent_claim(&self, id: i64) -> Option<String> {
        self.workspace.agents.claimed_by(id).map(str::to_owned)
    }

    pub(super) fn roster_height(&self) -> f32 {
        if self.workspace.agents.active().next().is_some() {
            48.
        } else {
            26.
        }
    }

    pub(super) fn draw_agents(&self, ui: &mut Frame, row: Rect) {
        let mut waiting = 0;
        let names: Vec<_> = self
            .workspace
            .agents
            .active()
            .map(|agent| {
                if agent.listening {
                    waiting += 1;
                    agent.name.clone()
                } else {
                    format!("{} (idle)", agent.name)
                }
            })
            .collect();
        let color = if waiting > 0 { MINT } else { MUTED };
        let (status, names) = if names.is_empty() {
            ("No agents connected".to_owned(), String::new())
        } else {
            (
                format!("{} connected   /   {waiting} listening", names.len()),
                names.join(", "),
            )
        };
        ui.round(rect(row.x + 4.0, row.y + 7.0, 8.0, 8.0), 4.0, color);
        ui.text(
            rect(row.x + 20.0, row.y, row.w - 24.0, 22.0),
            &status,
            color,
            BG,
        );
        let mut line = rect(row.x + 4.0, row.y + 21.0, row.w - 8.0, 22.0);
        let mut shown = names.as_str();
        if ui.font.width(&names) > line.w {
            line.w = (line.w - 99.0).max(1.);
            let pages = ui.font.lines(&names, line.w);
            let page = self.workspace.agent_page % pages.len();
            shown = pages[page];
            ui.button(
                rect(row.x + row.w - 94., row.y + 19., 90., 26.),
                &format!("{} / {}  >", page + 1, pages.len()),
                Act::AgentPage((page + 1) % pages.len()),
                SOFT,
            );
        }
        ui.text(line, shown, if waiting > 0 { TEXT } else { MUTED }, BG);
    }
}
