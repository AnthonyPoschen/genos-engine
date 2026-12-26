//! The project worker lends its queue to the dock for native input and paint.
//! Recordings stay in one place and never enter a worker checkpoint.
use super::{controls::Act, AskAgents, Editor, Request, Subject, Surface, Value};
use genos_json::array;

/// Author requests and listener connections shared with an embedded editor.
#[derive(Default)]
pub struct AskInbox {
    /// Presence and claims belong to the transport that registered them.
    pub agents: AskAgents,
    requests: Vec<Request>,
    /// Last issued request id, including requests that have been removed.
    pub serial: i64,
}

impl AskInbox {
    /// Pending request ids in queue order.
    pub fn ids(&self) -> impl ExactSizeIterator<Item = i64> + '_ {
        self.requests.iter().map(|r| r.id)
    }

    /// Include metadata only. Read clips and timelines separately.
    pub fn messages(&self) -> impl Iterator<Item = (i64, Value)> + '_ {
        self.requests.iter().map(|r| {
            (
                r.id,
                r.json(self.agents.claimed_by(r.id).map(str::to_owned)),
            )
        })
    }

    /// Whether a replacement worker would lose a queued clip.
    #[must_use]
    pub fn has_audio(&self) -> bool {
        self.requests.iter().any(|r| r.audio.is_some())
    }

    /// Remove a request after the host has checked the caller's claim.
    pub fn remove(&mut self, id: i64) {
        self.requests.retain(|r| r.id != id);
        self.agents.forget(id);
    }

    /// Restore a validated text request from a project checkpoint.
    pub fn restore_text(
        &mut self,
        id: i64,
        text: String,
        scene: String,
        camera: Value,
        selection: Value,
        marked_cells: Value,
    ) {
        self.requests.push(Request {
            id,
            text,
            audio: None,
            subject: Subject {
                label: scene.clone(),
                scene,
                camera,
                selection,
                asset: Value::Null,
                recorded_pins: array(vec![]),
                timeline: None,
                marked_cells,
            },
        });
    }

    /// Read a page of events or one WAV chunk.
    ///
    /// # Errors
    /// The arguments conflict, the request is missing, or the audio read is invalid.
    pub fn request_context(&self, args: &Value) -> Result<Value, String> {
        read_attachment(&self.requests, args)
    }
}

pub(super) fn read_attachment(requests: &[Request], args: &Value) -> Result<Value, String> {
    let Value::Object(pairs) = args else {
        return Err("expected an object".into());
    };
    if let Some(item) = args.get("audio").or_else(|| args.get("events")) {
        if pairs.len() != 1 + usize::from(args.get("offset").is_some()) {
            return Err("audio or events takes only an optional offset".into());
        }
        let id = item.as_i64().ok_or("provide a request id")?;
        let offset = args.get("offset").map_or(Ok(0), |value| {
            value
                .as_u64()
                .and_then(|n| usize::try_from(n).ok())
                .ok_or("invalid offset")
        })?;
        let request = requests
            .iter()
            .find(|request| request.id == id)
            .ok_or("no pending request with that id")?;
        if args.get("events").is_some() {
            return request
                .subject
                .timeline
                .as_ref()
                .ok_or("no walkthrough with that id")?
                .page(id, offset);
        }
        return request
            .audio
            .as_ref()
            .ok_or("no audio with that id")?
            .chunk(id, offset);
    }
    Err("provide audio or events".into())
}

impl Editor {
    /// Lend the project queue to the window for a frame, including listener state.
    pub fn swap_inbox(&mut self, inbox: &mut AskInbox) {
        let w = &mut self.workspace;
        std::mem::swap(&mut w.agents, &mut inbox.agents);
        std::mem::swap(&mut w.serial, &mut inbox.serial);
        std::mem::swap(&mut w.requests, &mut inbox.requests);
    }

    /// Show or dismiss the original toolbar composer.
    ///
    /// # Errors
    /// An active preview can prevent a surface change.
    pub fn toggle_ask(&mut self) -> Result<(), String> {
        self.activate(Act::AskScene, 0., 0.)
    }

    /// The toolbar or a selected object owns an Ask draft.
    #[must_use]
    pub fn ask_open(&self) -> bool {
        self.workspace.scene_ask || self.workspace.surface == Surface::Ask
    }

    /// Keep Stop and Discard available while the microphone is live.
    #[must_use]
    pub fn recording_active(&self) -> bool {
        matches!(self.workspace.recording, super::audio::Recording::Active(_))
    }

    /// Discard private input when the native seat closes.
    pub fn close_ask(&mut self) {
        self.workspace.clear_draft();
        if self.workspace.surface == Surface::Ask {
            self.workspace.surface = Surface::Scene;
            self.workspace.ask_return = None;
        }
    }

    /// Number of messages on the native toolbar.
    #[must_use]
    pub fn ask_count(&self) -> usize {
        self.workspace.requests.len()
    }
}
