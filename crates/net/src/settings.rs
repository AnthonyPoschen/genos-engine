//! `NetSettings`: the public value for every networking knob.
//!
//! `genos-scene` implements `EngineSettings` for it, the MCP catalogue reads
//! and writes it (`get_net_settings`, `set_net_settings`), and the debug menu
//! edits it through [`NetSettings::set_key`].

use crate::{INTERP_TICKS, MAX_PLAYERS_DEDICATED, SNAPSHOT_EVERY};

/// Every networking knob. The text form is `key=value` lines.
#[derive(Clone, Debug, PartialEq)]
pub struct NetSettings {
    /// Ticks between snapshots. 2 is 30 Hz.
    pub snapshot_every: u32,
    /// Remote bodies are drawn this many ticks behind the newest snapshot.
    pub interp_ticks: u32,
    /// Byte cap of one snapshot payload. 0 removes the cap.
    pub snapshot_bytes: u32,
    /// `InputFrame`s in each client packet (new and redundant).
    pub input_redundancy: u32,
    /// Delta against the acknowledged baseline. `false` writes every record
    /// in the full form (a debug comparison only).
    pub delta: bool,
    /// Interest radius in metres (used when the world cell index lands, N8).
    pub interest_radius_m: f64,
    /// Server simulation radius around each view body in metres (N13).
    pub sim_radius_m: f64,
    /// Ticks an entity stays in interest after it leaves (N8).
    pub relevancy_hold_ticks: u32,
    /// Debug link: one-way latency in milliseconds.
    pub link_latency_ms: f64,
    /// Debug link: jitter in milliseconds (uniform, plus or minus).
    pub link_jitter_ms: f64,
    /// Debug link: datagram loss in percent.
    pub link_loss_pct: f64,
    /// Debug link: seed of the loss and jitter sequence.
    pub link_seed: u64,
    /// Player cap.
    pub max_players: u32,
    /// Entity cap of one connection's interest.
    pub max_relevant: u32,
    /// Relay address. Empty is none (N15).
    pub relay: String,
    /// Session token for the relay. Empty is none (N15).
    pub session_token: String,
}

impl Default for NetSettings {
    fn default() -> Self {
        Self {
            snapshot_every: SNAPSHOT_EVERY,
            interp_ticks: INTERP_TICKS,
            snapshot_bytes: 3600,
            input_redundancy: 4,
            delta: true,
            interest_radius_m: 1000.0,
            sim_radius_m: 500.0,
            relevancy_hold_ticks: 60,
            link_latency_ms: 0.0,
            link_jitter_ms: 0.0,
            link_loss_pct: 0.0,
            link_seed: 1,
            max_players: MAX_PLAYERS_DEDICATED,
            max_relevant: 1024,
            relay: String::new(),
            session_token: String::new(),
        }
    }
}

const KEYS: [&str; 16] = [
    "snapshot_every",
    "interp_ticks",
    "snapshot_bytes",
    "input_redundancy",
    "delta",
    "interest_radius_m",
    "sim_radius_m",
    "relevancy_hold_ticks",
    "link_latency_ms",
    "link_jitter_ms",
    "link_loss_pct",
    "link_seed",
    "max_players",
    "max_relevant",
    "relay",
    "session_token",
];

fn int<T: std::str::FromStr>(key: &str, value: &str) -> Result<T, String> {
    value
        .trim()
        .parse()
        .map_err(|_| format!("{key} needs an integer, got {value}"))
}

fn ranged(key: &str, value: &str, min: u32, max: u32) -> Result<u32, String> {
    let n: u32 = int(key, value)?;
    if n < min || n > max {
        return Err(format!("{key} is {min} to {max}, got {n}"));
    }
    Ok(n)
}

fn metres(key: &str, value: &str, max: f64) -> Result<f64, String> {
    let n: f64 = value
        .trim()
        .parse()
        .map_err(|_| format!("{key} needs a number, got {value}"))?;
    if !n.is_finite() || n < 0.0 || n > max {
        return Err(format!("{key} is 0 to {max}, got {value}"));
    }
    Ok(n)
}

fn on_off(key: &str, value: &str) -> Result<bool, String> {
    match value.trim() {
        "on" | "true" | "1" => Ok(true),
        "off" | "false" | "0" => Ok(false),
        _ => Err(format!("{key} is on or off, got {value}")),
    }
}

impl NetSettings {
    /// The listen-server defaults: a lower player cap and snapshot budget.
    #[must_use]
    pub fn listen() -> Self {
        Self {
            max_players: crate::MAX_PLAYERS_LISTEN,
            snapshot_bytes: 2400,
            ..Self::default()
        }
    }

    /// Every key, in text order.
    #[must_use]
    pub const fn keys() -> &'static [&'static str] {
        &KEYS
    }

    /// The whole value as `key=value` lines, in [`Self::keys`] order.
    #[must_use]
    pub fn to_text(&self) -> String {
        let flag = |b: bool| if b { "on" } else { "off" };
        format!(
            "snapshot_every={}\ninterp_ticks={}\nsnapshot_bytes={}\ninput_redundancy={}\n\
             delta={}\ninterest_radius_m={}\nsim_radius_m={}\nrelevancy_hold_ticks={}\n\
             link_latency_ms={}\nlink_jitter_ms={}\nlink_loss_pct={}\nlink_seed={}\n\
             max_players={}\nmax_relevant={}\nrelay={}\nsession_token={}\n",
            self.snapshot_every,
            self.interp_ticks,
            self.snapshot_bytes,
            self.input_redundancy,
            flag(self.delta),
            self.interest_radius_m,
            self.sim_radius_m,
            self.relevancy_hold_ticks,
            self.link_latency_ms,
            self.link_jitter_ms,
            self.link_loss_pct,
            self.link_seed,
            self.max_players,
            self.max_relevant,
            self.relay,
            self.session_token,
        )
    }

    /// Inverse of [`Self::to_text`]. Every key is required once.
    ///
    /// # Errors
    ///
    /// A missing, duplicate, or unknown key, or a value out of range.
    pub fn parse(text: &str) -> Result<Self, String> {
        let mut settings = Self::default();
        let mut seen = [false; KEYS.len()];
        for line in text.lines() {
            if line.trim().is_empty() {
                continue;
            }
            let Some((key, value)) = line.split_once('=') else {
                return Err(format!("expected key=value, got {line}"));
            };
            let key = key.trim();
            let index = KEYS
                .iter()
                .position(|k| *k == key)
                .ok_or_else(|| format!("unknown net key {key}"))?;
            if let Some(flag) = seen.get_mut(index) {
                if *flag {
                    return Err(format!("duplicate key {key}"));
                }
                *flag = true;
            }
            settings.set_key(key, value)?;
        }
        if let Some(missing) = KEYS.iter().zip(seen).find(|(_, s)| !s) {
            return Err(format!("net key {} is missing", missing.0));
        }
        Ok(settings)
    }

    /// Overlay one knob. A `net.` prefix is accepted.
    ///
    /// # Errors
    ///
    /// An unknown key or a value out of range. The value is unchanged then.
    pub fn set_key(&mut self, key: &str, value: &str) -> Result<(), String> {
        let key = key.trim();
        let key = key.strip_prefix("net.").unwrap_or(key);
        match key {
            "snapshot_every" => self.snapshot_every = ranged(key, value, 1, 6)?,
            "interp_ticks" => self.interp_ticks = ranged(key, value, 0, 60)?,
            "snapshot_bytes" => self.snapshot_bytes = ranged(key, value, 0, 1 << 20)?,
            "input_redundancy" => self.input_redundancy = ranged(key, value, 1, 8)?,
            "delta" => self.delta = on_off(key, value)?,
            "interest_radius_m" => self.interest_radius_m = metres(key, value, 16_000.0)?,
            "sim_radius_m" => self.sim_radius_m = metres(key, value, 16_000.0)?,
            "relevancy_hold_ticks" => self.relevancy_hold_ticks = ranged(key, value, 0, 600)?,
            "link_latency_ms" => self.link_latency_ms = metres(key, value, 2000.0)?,
            "link_jitter_ms" => self.link_jitter_ms = metres(key, value, 500.0)?,
            "link_loss_pct" => self.link_loss_pct = metres(key, value, 100.0)?,
            "link_seed" => self.link_seed = int(key, value)?,
            "max_players" => self.max_players = ranged(key, value, 1, 1024)?,
            "max_relevant" => self.max_relevant = ranged(key, value, 1, 65_535)?,
            "relay" => self.relay = value.trim().to_string(),
            "session_token" => self.session_token = value.trim().to_string(),
            _ => return Err(format!("unknown net key {key}")),
        }
        Ok(())
    }
}
