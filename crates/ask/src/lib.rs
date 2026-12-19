//! Shared Ask registrations, leases and request ownership.
use genos_json::{array, bool as flag, int, object, string, Value};
use std::hash::{BuildHasher, RandomState};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const TIMEOUT: Duration = Duration::from_secs(30);
const MAX_AGENTS: usize = 16;

#[derive(Default)]
pub struct AskAgents {
    clients: Vec<Client>,
}

pub enum AgentAction {
    Current,
    Registered(String),
    Claimed { id: i64, name: String },
    Acknowledge(i64),
}

pub struct Client {
    connection: Option<String>,
    token: String,
    pub name: String,
    pub listening: bool,
    expires: Instant,
    claims: Vec<i64>,
}

impl AskAgents {
    /// # Errors
    /// Reject an empty request without audio, a long message or a full queue.
    pub fn validate_request(text: &str, audio: bool, pending: usize) -> Result<&str, String> {
        let text = text.trim();
        if (text.is_empty() && !audio) || text.chars().count() > 500 {
            return Err("enter a request of 1 to 500 characters".into());
        }
        if pending >= 32 {
            return Err("agent queue full - review pending requests".into());
        }
        Ok(text)
    }

    pub fn active(&self) -> impl Iterator<Item = &Client> {
        let now = Instant::now();
        self.clients.iter().filter(move |a| a.expires > now)
    }

    pub fn expire(&mut self, now: Instant) {
        self.clients.retain(|a| a.expires > now);
    }

    fn owner(&self, id: i64) -> Option<&Client> {
        self.active().find(|client| client.claims.contains(&id))
    }

    pub fn forget(&mut self, id: i64) {
        for client in &mut self.clients {
            client.claims.retain(|&other| other != id);
        }
    }

    fn register(&mut self, client: Client) -> Result<(), String> {
        let name = client.name.as_str();
        if client.connection.is_some()
            && self
                .clients
                .iter()
                .any(|a| a.connection == client.connection)
        {
            return Err("already registered on this connection. Disconnect the agent first".into());
        }
        if client.token.is_empty() || self.clients.iter().any(|a| a.token == client.token) {
            return Err("invalid Ask agent id".into());
        }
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
        self.clients.push(client);
        Ok(())
    }
}

fn index(n: usize) -> Value {
    int(i64::try_from(n).unwrap_or(i64::MAX))
}

fn wall_ms() -> i64 {
    let elapsed = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    i64::try_from(elapsed.as_millis()).unwrap_or(i64::MAX)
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

impl AskAgents {
    /// Apply an Ask operation to the roster and its claims. The caller removes acknowledged requests.
    ///
    /// # Errors
    /// Reject an invalid operation, an unknown caller, or a request that belongs to another agent.
    pub fn apply(
        &mut self,
        connection: Option<&str>,
        args: &Value,
        ids: impl Iterator<Item = i64>,
    ) -> Result<AgentAction, String> {
        let Value::Object(pairs) = args else {
            return Err("editor.context needs an object".into());
        };
        self.expire(Instant::now());
        if let Some(name) = args.get("register") {
            let name = name.as_str().ok_or("register needs an agent name")?;
            let status = args.get("listening");
            if pairs.len() != 1 + usize::from(status.is_some()) {
                return Err("register takes only an optional listening flag".into());
            }
            let token = format!("{:016x}", RandomState::new().hash_one(name));
            self.register(Client {
                connection: connection.map(str::to_owned),
                token: token.clone(),
                name: name.to_owned(),
                listening: status.map_or(Ok(true), listening)?,
                expires: Instant::now() + TIMEOUT,
                claims: Vec::new(),
            })?;
            return Ok(AgentAction::Registered(token));
        }
        if let Some(token) = args.get("agent") {
            let token = token.as_str().ok_or("agent needs the id from register")?;
            let action = pairs.iter().find(|(key, _)| key != "agent");
            if pairs.len() != 1 + usize::from(action.is_some()) {
                return Err("provide one agent id and at most one operation".into());
            }
            return self.agent_poll(connection, token, action.map(|(k, v)| (k.as_str(), v)), ids);
        }
        if let Some(id) = args.get("ack") {
            if pairs.len() != 1 {
                return Err("ack takes a request id only".into());
            }
            let id = request_id("ack", id)?;
            if let Some(owner) = self.owner(id) {
                return Err(format!("only {} can acknowledge this claim", owner.name));
            }
            return Ok(AgentAction::Acknowledge(id));
        }
        if pairs.is_empty() {
            return Ok(AgentAction::Current);
        }
        Err("register first, then include the returned agent id".into())
    }

    fn agent_poll(
        &mut self,
        connection: Option<&str>,
        token: &str,
        action: Option<(&str, &Value)>,
        mut ids: impl Iterator<Item = i64>,
    ) -> Result<AgentAction, String> {
        let mut result = AgentAction::Current;
        let slot = self
            .clients
            .iter()
            .position(|a| a.token == token && a.connection.as_deref() == connection)
            .ok_or("unknown or expired agent. Register again")?;
        match action {
            None => (),
            Some(("listening", value)) => self.clients[slot].listening = listening(value)?,
            Some(("disconnect", Value::Bool(true))) => {
                self.clients.remove(slot);
                return Ok(result);
            }
            Some((key @ ("claim" | "release" | "ack"), value)) => {
                let id = request_id(key, value)?;
                if !ids.any(|request| request == id) {
                    return Err(format!("no pending request with id {id}"));
                }
                let owner = self.owner(id);
                if let Some(other) = owner.filter(|a| a.token != token) {
                    return Err(format!("request {id} is already claimed by {}", other.name));
                }
                if key == "claim" && owner.is_none() {
                    self.clients[slot].claims.push(id);
                    result = AgentAction::Claimed {
                        id,
                        name: self.clients[slot].name.clone(),
                    };
                } else if key == "release" {
                    if owner.is_none() {
                        return Err(format!("request {id} is not claimed"));
                    }
                    self.forget(id);
                } else if key == "ack" {
                    result = AgentAction::Acknowledge(id);
                }
            }
            Some(_) => return Err("use listening, claim, release, ack or disconnect=true".into()),
        }
        self.clients[slot].expires = Instant::now() + TIMEOUT;
        Ok(result)
    }

    #[must_use]
    pub fn claimed_by(&self, id: i64) -> Option<&str> {
        self.owner(id).map(|a| a.name.as_str())
    }

    #[must_use]
    pub fn listeners(&self) -> usize {
        self.active().filter(|a| a.listening).count()
    }

    pub fn detach(&mut self, connection: &str) {
        self.clients
            .retain(|c| c.connection.as_deref() != Some(connection));
    }

    /// Private worker checkpoint. Contains connection secrets and agent ids.
    #[must_use]
    pub fn snapshot(&self) -> Value {
        let wall = wall_ms();
        let now = Instant::now();
        array(
            self.active()
                .map(|client| {
                    let remaining = client.expires.saturating_duration_since(now).as_millis();
                    object([
                        (
                            "connection",
                            client.connection.as_ref().map_or(Value::Null, string),
                        ),
                        ("agent", string(&client.token)),
                        ("name", string(&client.name)),
                        ("listening", flag(client.listening)),
                        (
                            "expires_ms",
                            int(wall.saturating_add(i64::try_from(remaining).unwrap_or_default())),
                        ),
                        (
                            "claims",
                            array(client.claims.iter().copied().map(int).collect()),
                        ),
                    ])
                })
                .collect(),
        )
    }

    /// # Errors
    /// Reject an invalid registration, duplicate ownership or a claim for a missing request.
    pub fn restore(state: &Value, pending: &[i64]) -> Result<Self, String> {
        let mut agents = Self::default();
        let now = wall_ms();
        for row in state.as_array().ok_or("missing Ask registrations")? {
            let expires = row
                .get("expires_ms")
                .and_then(Value::as_i64)
                .ok_or("missing Ask expiry")?;
            if expires <= now {
                continue;
            }
            let text = |key| {
                row.get(key)
                    .and_then(Value::as_str)
                    .ok_or("invalid Ask registration")
            };
            let connection = match row.get("connection") {
                Some(Value::Null) => None,
                _ => Some(text("connection")?),
            };
            let mut claims = Vec::new();
            for value in row
                .get("claims")
                .and_then(Value::as_array)
                .ok_or("missing Ask claims")?
            {
                let id = request_id("claim", value)?;
                if !pending.contains(&id) || agents.owner(id).is_some() || claims.contains(&id) {
                    return Err("invalid Ask claim".into());
                }
                claims.push(id);
            }
            let status = row
                .get("listening")
                .and_then(Value::as_bool)
                .ok_or("invalid Ask listener")?;
            let remaining = u64::try_from(expires - now).map_err(|e| e.to_string())?;
            agents.register(Client {
                connection: connection.map(str::to_owned),
                token: text("agent")?.to_owned(),
                name: text("name")?.to_owned(),
                listening: status,
                expires: Instant::now() + Duration::from_millis(remaining).min(TIMEOUT),
                claims,
            })?;
        }
        Ok(agents)
    }

    #[must_use]
    pub fn roster(&self) -> Value {
        let mut waiting = 0;
        let clients: Vec<_> = self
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
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_expired_claim_is_invisible_before_the_next_poll_and_stays_expired_after_upgrade(
    ) -> Result<(), String> {
        let mut agents = AskAgents::default();
        agents.register(Client {
            connection: Some("first".into()),
            token: "gone".into(),
            name: "Ada".into(),
            listening: true,
            expires: Instant::now(),
            claims: vec![7],
        })?;
        assert_eq!(agents.listeners(), 0);
        assert_eq!(agents.claimed_by(7), None);
        let mut restored = AskAgents::restore(&agents.snapshot(), &[7])?;
        let stale = object([("agent", string("gone")), ("ack", int(7))]);
        assert!(restored
            .apply(Some("first"), &stale, [7].into_iter())
            .is_err());
        Ok(())
    }
}
