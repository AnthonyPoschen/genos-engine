use super::controls::Act;
use super::draw::{rect, Frame, BG, MINT, MUTED, SOFT, TEXT};
use super::{index, Editor, Rect};
use crate::ExposedObject;
use genos_json::{array, bool as flag, int, object, string, Value};
use std::hash::{BuildHasher, RandomState};
use std::time::{Duration, Instant};

#[cfg(test)]
mod tests;

const TIMEOUT: Duration = Duration::from_secs(30);
const MAX_AGENTS: usize = 16;

#[derive(Default)]
pub(in crate::window) struct Agents {
    clients: Vec<Client>,
    pub(super) page: usize,
}

struct Client {
    token: String,
    name: String,
    listening: bool,
    expires: Instant,
    claims: Vec<i64>,
}

impl Agents {
    fn active(&self) -> impl Iterator<Item = &Client> {
        let now = Instant::now();
        self.clients.iter().filter(move |a| a.expires > now)
    }

    fn owner(&self, id: i64) -> Option<&Client> {
        self.active().find(|client| client.claims.contains(&id))
    }

    pub(super) fn forget(&mut self, id: i64) {
        for client in &mut self.clients {
            client.claims.retain(|&other| other != id);
        }
    }

    fn register(&mut self, name: &str, listening: bool) -> Result<String, String> {
        if name.is_empty()
            || name.len() > 32
            || name.trim() != name
            || !name.bytes().all(|ch| ch.is_ascii_graphic() || ch == b' ')
        {
            return Err("use 1 to 32 printable ASCII characters without outer spaces".into());
        }
        if self
            .clients
            .iter()
            .any(|a| a.name.eq_ignore_ascii_case(name))
        {
            return Err(format!(
                "{name} is already connected. Choose a distinct name"
            ));
        }
        if self.clients.len() >= MAX_AGENTS {
            return Err(format!(
                "already at the limit of {MAX_AGENTS} connected agents"
            ));
        }
        let token = format!("{:016x}", RandomState::new().hash_one(name));
        self.clients.push(Client {
            token: token.clone(),
            name: name.to_owned(),
            listening,
            expires: Instant::now() + TIMEOUT,
            claims: Vec::new(),
        });
        Ok(token)
    }
}

fn request_id(key: &str, value: &Value) -> Result<i64, String> {
    value
        .as_i64()
        .filter(|id| *id > 0)
        .ok_or_else(|| format!("{key} needs a positive request id"))
}

fn listening(value: &Value) -> Result<bool, String> {
    value
        .as_bool()
        .ok_or_else(|| "listening must be true or false".into())
}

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
            return self.context_reply(args);
        }
        let objects = ExposedObject::list(objects)?;
        let mut reply = self.context_reply(args)?;
        if let Value::Object(fields) = &mut reply {
            fields.push(("objects".into(), objects));
        }
        Ok(reply)
    }

    fn context_reply(&mut self, args: &Value) -> Result<Value, String> {
        let Value::Object(pairs) = args else {
            return Err("editor.context needs an object".into());
        };
        let now = Instant::now();
        self.workspace.agents.clients.retain(|a| a.expires > now);
        if let Some(name) = args.get("register") {
            let name = name.as_str().ok_or("register needs an agent name")?;
            let status = args.get("listening");
            if pairs.len() != 1 + usize::from(status.is_some()) {
                return Err("register takes only an optional listening flag".into());
            }
            let token = self
                .workspace
                .agents
                .register(name, status.map_or(Ok(true), listening)?)?;
            let mut reply = self.workspace_json();
            if let Value::Object(fields) = &mut reply {
                fields.push(("agent".into(), string(token)));
            }
            return Ok(reply);
        }
        if let Some(token) = args.get("agent") {
            let token = token.as_str().ok_or("agent needs the id from register")?;
            let action = pairs.iter().find(|(key, _)| key != "agent");
            if pairs.len() != 1 + usize::from(action.is_some()) {
                return Err("provide one agent id and at most one operation".into());
            }
            return self.agent_poll(token, action.map(|(k, v)| (k.as_str(), v)));
        }
        if let Some(id) = args.get("ack") {
            if let Some(owner) = self.workspace.agents.owner(request_id("ack", id)?) {
                return Err(format!("only {} can acknowledge this claim", owner.name));
            }
        }
        if pairs
            .iter()
            .any(|(key, _)| !matches!(key.as_str(), "audio" | "events" | "offset" | "ack"))
        {
            return Err("register first, then include the returned agent id".into());
        }
        self.request_context(args)
    }

    fn agent_poll(&mut self, token: &str, action: Option<(&str, &Value)>) -> Result<Value, String> {
        let agents = &mut self.workspace.agents;
        let slot = agents
            .clients
            .iter()
            .position(|a| a.token == token)
            .ok_or("unknown or expired agent. Register again")?;
        match action {
            None => (),
            Some(("listening", value)) => agents.clients[slot].listening = listening(value)?,
            Some(("disconnect", Value::Bool(true))) => {
                agents.clients.remove(slot);
                return Ok(self.workspace_json());
            }
            Some((key @ ("claim" | "release" | "ack"), value)) => {
                let id = request_id(key, value)?;
                if !self
                    .workspace
                    .requests
                    .iter()
                    .any(|request| request.id == id)
                {
                    return Err(format!("no pending request with id {id}"));
                }
                let owner = agents.owner(id);
                if let Some(other) = owner.filter(|a| a.token != token) {
                    return Err(format!("request {id} is already claimed by {}", other.name));
                }
                if key == "claim" && owner.is_none() {
                    agents.clients[slot].claims.push(id);
                    let name = &agents.clients[slot].name;
                    let message = format!("{name} picked up request #{id}");
                    self.notify(&message);
                } else if key == "release" {
                    if owner.is_none() {
                        return Err(format!("request {id} is not claimed"));
                    }
                    agents.forget(id);
                } else if key == "ack" {
                    self.acknowledge(id)?;
                }
            }
            Some(_) => return Err("use listening, claim, release, ack or disconnect=true".into()),
        }
        self.workspace.agents.clients[slot].expires = Instant::now() + TIMEOUT;
        Ok(self.workspace_json())
    }

    pub(super) fn agent_claim(&self, id: i64) -> Option<String> {
        self.workspace.agents.owner(id).map(|a| a.name.clone())
    }

    pub(super) fn agents_json(&self) -> Value {
        let mut waiting = 0;
        let clients: Vec<_> = self
            .workspace
            .agents
            .active()
            .map(|a| {
                waiting += usize::from(a.listening);
                object([("name", string(&a.name)), ("listening", flag(a.listening))])
            })
            .collect();
        object([
            ("connected", index(clients.len())),
            ("listening", index(waiting)),
            (
                "timeout_s",
                int(i64::try_from(TIMEOUT.as_secs()).unwrap_or_default()),
            ),
            ("poll_s", int(10)),
            ("clients", array(clients)),
        ])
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
            let page = self.workspace.agents.page % pages.len();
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
