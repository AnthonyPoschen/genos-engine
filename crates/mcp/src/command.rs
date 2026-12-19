#![cfg_attr(
    test,
    expect(clippy::expect_used, reason = "a test aborts when a fixture fails")
)]
#![expect(
    clippy::missing_errors_doc,
    reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md"
)]
#![expect(
    clippy::must_use_candidate,
    reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md"
)]
#![expect(
    clippy::redundant_closure_for_method_calls,
    reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md"
)]
#![cfg_attr(
    test,
    expect(clippy::unwrap_used, reason = "a test aborts when a fixture fails")
)]

//! Named commands a client sends and the frame thread runs.
//!
//! A client (an MCP tool call, `POST /cmd/<name>`, or a script thread) queues a
//! command and blocks. The frame thread takes the queue at a fixed point in its
//! frame, runs each command, and replies, at once or after some frames (a wait,
//! a capture). The catalogue of commands is registered by whoever runs them, so
//! this crate stays free of engine types.

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};

use crate::json::Value;

macro_rules! object_labels {
    ($array:literal) => {
        concat!(
            r#""groups":{"type":"#, $array, r#","minItems":1,"maxItems":64,"uniqueItems":true,"items":{"type":"string","minLength":1,"maxLength":128}},
            "tags":{"type":"#, $array, r#","minItems":1,"maxItems":64,"uniqueItems":true,"items":{"type":"string","minLength":1,"maxLength":128}},
            "components":{"type":"#, $array, r#","minItems":1,"maxItems":64,"uniqueItems":true,"items":{"type":"string","minLength":1,"maxLength":128}}"#
        )
    };
}

macro_rules! slider_items {
    () => {
        r#""minItems":1,"maxItems":4,"items":{
            "type":"object","additionalProperties":false,"required":["label","field","min","max"],
            "properties":{
                "label":{"type":"string","minLength":1,"maxLength":40,"description":"Unique slider label without leading or trailing spaces."},
                "field":{"type":"string","minLength":1,"description":"Use x, y, z, height, base, size, half_x, half_z or absorption. Include every target's current value in the range. Lights also support brightness (0 to 4, include 1) and warmth (0 to 1, include 0.5)."},
                "min":{"type":"number"},
                "max":{"type":"number","description":"Must exceed min."}
            }
        }"#
    };
}

/// Workspace layouts and binding calls shared by the live and project editors.
pub const EDITOR_UI_SCHEMA: &str = concat!(
    r#"{
    "type":"object","additionalProperties":false,
    "properties":{
        "action":{"enum":["describe","bindings","read","write","validate","apply","save","reload"],"description":"Default describe returns configuration, sources and examples. Query bindings first."},
        "binding":{"type":"string","description":"Probe a binding by ID or target a read/write."},
        "value":{"description":"Typed value for write. Omit for a button."},
        "scope":{"enum":["session","system","project"],"description":"Default session. save requires system or project."},
        "patch":{"type":"object","description":"Merge theme, panels or components by ID. inspectors replaces an ordered row array per object kind. Null removes an override from this layer.",
            "properties":{
                "tools":{"type":["object","null"],"description":"Key by tool name. Set enabled alone to toggle a preset. Set any field or entry to null to remove its override.",
                    "additionalProperties":{"type":["object","null"],"additionalProperties":false,"properties":{
                        "enabled":{"type":["boolean","null"]},
                        "when":{"type":["object","null"],"description":"Merge selector fields with the inherited editor.tool selector.",
                            "additionalProperties":false,"properties":{
                                "scene":{"type":["string","null"]},
                                "kind":{"type":["string","null"]},
                                "objects":{"type":["array","null"],"items":{"type":"string"}},"#,
    object_labels!(r#"["array","null"]"#),
    r#"
                        }},
                        "sliders":{"type":["array","null"],"#,
    slider_items!(),
    r#"}
                    }}},
                "objects":{"type":["object","null"],"description":"Key by scene name, then by object handle such as solid:1.",
                    "additionalProperties":{"type":["object","null"],"additionalProperties":{
                        "type":["object","null"],"additionalProperties":false,"properties":{"#,
    object_labels!(r#"["array","null"]"#),
    r#"
                    }}}}
            }
        }
    }
}"#
);

/// Targeted slider offers accepted by the native inspector.
pub const EDITOR_TOOL_SCHEMA: &str = concat!(
    r#"{
    "type":"object","additionalProperties":false,"required":["name","sliders"],
    "oneOf":[{"required":["targets"]},{"required":["when"]}],
    "properties":{
        "name":{"type":"string","minLength":1,"maxLength":40,"description":"Unique tool name without leading or trailing spaces."},
        "scene":{"type":"string","description":"Reject the tool if the author now views a different scene."},
        "scope":{"enum":["session","project","system"],"default":"session"},
        "enabled":{"type":"boolean","default":true},
        "targets":{"description":"Identify each object by handle, unique name or kind and id. Omit scope and enabled for a temporary offer.","type":"array","minItems":1,"maxItems":64,"uniqueItems":true,"items":{"oneOf":[
            {"type":"object","additionalProperties":false,"required":["handle"],
             "properties":{"handle":{"type":"string","description":"Stable object handle such as solid:1."}}},
            {"type":"object","additionalProperties":false,"required":["name"],
             "properties":{"name":{"type":"string","minLength":1}}},
            {"type":"object","additionalProperties":false,"required":["kind","id"],
             "properties":{
                "kind":{"type":"string","minLength":1},
                "id":{"type":"string","minLength":1,"description":"Scene handle (index:generation)."}
             }}
        ]}},
        "when":{"type":"object","additionalProperties":false,
            "description":"Match all conditions. Match any listed object and any listed group. Require every listed tag and component.",
            "anyOf":[{"required":["kind"]},{"required":["objects"]},{"required":["groups"]},{"required":["tags"]},{"required":["components"]}],
            "dependentRequired":{"objects":["scene"]},
            "properties":{
                "scene":{"type":"string","minLength":1,"maxLength":128},
                "kind":{"type":"string","enum":["solid","wall","floor","light","model"]},
                "objects":{"type":"array","minItems":1,"maxItems":64,"uniqueItems":true,
                    "items":{"type":"string","description":"Stable handle such as solid:1. Include when.scene."}},"#,
    object_labels!(r#""array""#),
    r#"
        }},
        "sliders":{"type":"array","#,
    slider_items!(),
    r#"}
    }
}"#
);

/// One command the frame thread can run, as `tools/list` describes it.
#[derive(Clone, Debug)]
pub struct CommandSpec {
    pub name: String,
    pub description: String,
    /// JSON schema of the arguments object.
    pub schema: Value,
}

/// A queued command. Reply with [`reply`] and its id.
#[derive(Clone, Debug)]
pub struct Pending {
    pub id: u64,
    /// MCP session that issued the command. Local callers have no session.
    pub client: Option<String>,
    pub name: String,
    pub args: Value,
}

struct Queue {
    next: u64,
    waiting: Vec<Pending>,
    done: Vec<(u64, Result<Value, String>)>,
    specs: Vec<CommandSpec>,
    reserved: &'static [&'static str],
    /// (public name, registered name) for a command that is published under
    /// another name. The registered name stays as a deprecated alias.
    public: Vec<(String, String)>,
    /// Deprecated names already warned about.
    warned: Vec<String>,
    /// A frame thread has taken the queue at least once.
    served: bool,
    /// Commands that outran their caller's wait while running: their
    /// replies are kept for [`job_status`] instead of dropped.
    jobs: Vec<u64>,
    /// Replies of jobs, kept until collected.
    finished: Vec<(u64, Result<Value, String>)>,
}

static QUEUE: Mutex<Queue> = Mutex::new(Queue {
    next: 1,
    waiting: Vec::new(),
    done: Vec::new(),
    specs: Vec::new(),
    reserved: &[],
    public: Vec::new(),
    warned: Vec::new(),
    served: false,
    jobs: Vec::new(),
    finished: Vec::new(),
});
static WAKE: Condvar = Condvar::new();

fn lock() -> std::sync::MutexGuard<'static, Queue> {
    QUEUE.lock().unwrap_or_else(|err| err.into_inner())
}

/// Publish the commands this process runs. MCP lists them as tools.
pub fn register(specs: Vec<CommandSpec>) {
    let mut queue = lock();
    queue.specs = specs;
    queue.reserved = &[];
}

/// Leave these registered names for [`take_named`] until the next [`register`].
/// A call can arrive after the editor checks its commands but before the debug frame drains the queue.
pub fn reserve(names: &'static [&'static str]) {
    lock().reserved = names;
}

pub(crate) fn is_reserved(name: &str) -> bool {
    lock().reserved.contains(&name)
}

/// The registered commands.
pub fn specs() -> Vec<CommandSpec> {
    lock().specs.clone()
}

/// Publish registered commands under other names: `(public, registered)`.
/// A client lists and calls the public name. The registered name still runs
/// the command; a client that sends it gets one warning ([`resolve`]). Code
/// in this process, and scripts (a Rhai name has no dot), keep the
/// registered names.
pub fn publish(names: Vec<(String, String)>) {
    lock().public = names;
}

/// The registered commands under the names a client sees.
pub fn published() -> Vec<CommandSpec> {
    let queue = lock();
    queue
        .specs
        .iter()
        .cloned()
        .map(|mut spec| {
            if let Some((public, _)) = queue.public.iter().find(|(_, registered)| *registered == spec.name) {
                spec.name.clone_from(public);
            }
            spec
        })
        .collect()
}

/// The registered name for a name a client sent, public or registered.
/// A registered name that has a public one is deprecated: the first use of
/// each logs a warning that gives the public name.
pub fn resolve(name: &str) -> Option<String> {
    let mut queue = lock();
    if let Some((_, registered)) = queue.public.iter().find(|(public, _)| public == name) {
        return Some(registered.clone());
    }
    if !queue.specs.iter().any(|spec| spec.name == name) {
        return None;
    }
    let public = queue.public.iter().find(|(_, registered)| registered == name).map(|(public, _)| public.clone());
    if let Some(public) = public {
        if !queue.warned.iter().any(|seen| seen == name) {
            queue.warned.push(name.to_string());
            eprintln!("genos-mcp: the command name {name} is deprecated; use {public}");
        }
    }
    Some(name.to_string())
}

/// True when `name` is a command, by its public or its registered name.
pub fn known(name: &str) -> bool {
    let queue = lock();
    queue.specs.iter().any(|spec| spec.name == name) || queue.public.iter().any(|(public, _)| public == name)
}

/// How a call ended: its reply, or still running as a job past the wait.
#[derive(Debug)]
pub enum Outcome {
    Done(Result<Value, String>),
    /// The frame thread took the command and is still running it; collect
    /// the reply with [`job_status`] or [`job_wait`] under this id.
    Running(u64),
}

/// A job's state.
#[derive(Debug, PartialEq)]
pub enum Job {
    Running,
    Finished(Result<Value, String>),
    Unknown,
}

/// Queue a command and wait for its reply. A command that waits on frames needs a
/// `timeout` that covers them. One that is still running when the wait ends
/// is reported as an error naming its job id; [`call_or_job`] returns the id.
pub fn call(name: &str, args: Value, timeout: Duration) -> Result<Value, String> {
    match call_or_job(name, args, timeout) {
        Outcome::Done(result) => result,
        Outcome::Running(job) => Err(format!(
            "{name} did not finish in {:.1} s; it is still running as job {job} (job_status collects its reply)",
            timeout.as_secs_f32()
        )),
    }
}

/// Like [`call`], but a command the frame thread is still running when
/// `timeout` passes keeps running as a job: its reply is kept for
/// [`job_status`] rather than lost.
pub fn call_or_job(name: &str, args: Value, timeout: Duration) -> Outcome {
    call_for(None, name, args, timeout)
}

pub(crate) fn call_for(client: Option<&str>, name: &str, args: Value, timeout: Duration) -> Outcome {
    let id = {
        let mut queue = lock();
        if !queue.reserved.contains(&name) && !queue.specs.iter().any(|spec| spec.name == name) {
            return Outcome::Done(Err(format!("unknown command {name}")));
        }
        let id = queue.next;
        queue.next += 1;
        queue.waiting.push(Pending {
            id,
            client: client.map(str::to_owned),
            name: name.to_string(),
            args,
        });
        // Wake a host blocked in `take_wait`.
        WAKE.notify_all();
        id
    };
    let deadline = Instant::now() + timeout;
    let mut queue = lock();
    loop {
        if let Some(at) = queue.done.iter().position(|(done, _)| *done == id) {
            return Outcome::Done(queue.done.swap_remove(at).1);
        }
        let now = Instant::now();
        if now >= deadline {
            let queued = queue.waiting.iter().any(|pending| pending.id == id);
            if !queued && queue.served {
                queue.jobs.push(id);
                return Outcome::Running(id);
            }
            queue.waiting.retain(|pending| pending.id != id);
            return Outcome::Done(Err(if queue.served {
                format!("{name} did not start in {:.1} s", timeout.as_secs_f32())
            } else {
                "no frame is running commands".to_string()
            }));
        }
        let (guard, _) = WAKE
            .wait_timeout(queue, deadline.saturating_duration_since(now))
            .unwrap_or_else(|err| err.into_inner());
        queue = guard;
    }
}

static QUEUE_VIOLATIONS: AtomicU32 = AtomicU32::new(0);

/// Times a `genos-job-*` thread called [`take`] or [`take_wait`].
#[must_use]
pub fn queue_violations() -> u32 {
    QUEUE_VIOLATIONS.load(Ordering::Relaxed)
}

fn reject_job_thread() -> Result<(), &'static str> {
    let job = std::thread::current()
        .name()
        .is_some_and(|name| name.starts_with("genos-job-"));
    if job {
        QUEUE_VIOLATIONS.fetch_add(1, Ordering::Relaxed);
        Err("jobs.queue_violation")
    } else {
        Ok(())
    }
}

/// Take waiting commands whose registered names are in `names`, leaving the rest.
pub fn take_named(names: &[&str]) -> Vec<Pending> {
    let mut queue = lock();
    queue.served = true;
    queue
        .waiting
        .extract_if(.., |cmd| names.contains(&cmd.name.as_str()))
        .collect()
}

impl Queue {
    fn take_unreserved(&mut self) -> Vec<Pending> {
        if self.reserved.is_empty() {
            return std::mem::take(&mut self.waiting);
        }
        self.waiting
            .extract_if(.., |cmd| !self.reserved.contains(&cmd.name.as_str()))
            .collect()
    }
}

/// Unreserved commands queued since the last take, oldest first.
///
/// A `genos-job-*` thread is refused. The frame thread drains the queue, and
/// a job that waited here would stall that thread.
///
/// # Errors
///
/// `jobs.queue_violation` when the caller is a `genos-job-*` thread.
pub fn take() -> Result<Vec<Pending>, &'static str> {
    reject_job_thread()?;
    let mut queue = lock();
    queue.served = true;
    Ok(queue.take_unreserved())
}

/// Like [`take`], but a host with no frame loop (a headless debug binary)
/// blocks here until an unreserved command arrives or `timeout` passes.
pub fn take_wait(timeout: Duration) -> Result<Vec<Pending>, &'static str> {
    reject_job_thread()?;
    let deadline = Instant::now() + timeout;
    let mut queue = lock();
    queue.served = true;
    loop {
        let now = Instant::now();
        let pending = queue.take_unreserved();
        if !pending.is_empty() || now >= deadline {
            return Ok(pending);
        }
        let (guard, _) = WAKE
            .wait_timeout(queue, deadline.saturating_duration_since(now))
            .unwrap_or_else(|err| err.into_inner());
        queue = guard;
    }
}

/// A job's state; a finished job's reply is handed over once.
pub fn job_status(id: u64) -> Job {
    job_wait(id, Duration::ZERO)
}

/// Wait up to `timeout` for job `id` to finish.
pub fn job_wait(id: u64, timeout: Duration) -> Job {
    let deadline = Instant::now() + timeout;
    let mut queue = lock();
    loop {
        if let Some(at) = queue.finished.iter().position(|(done, _)| *done == id) {
            return Job::Finished(queue.finished.swap_remove(at).1);
        }
        if !queue.jobs.contains(&id) {
            return Job::Unknown;
        }
        let now = Instant::now();
        if now >= deadline {
            return Job::Running;
        }
        let (guard, _) = WAKE
            .wait_timeout(queue, deadline.saturating_duration_since(now))
            .unwrap_or_else(|err| err.into_inner());
        queue = guard;
    }
}

/// Answer command `id`. A caller that gave up is ignored; a job's reply is
/// kept for [`job_status`].
pub fn reply(id: u64, result: Result<Value, String>) {
    let mut queue = lock();
    if let Some(at) = queue.jobs.iter().position(|job| *job == id) {
        queue.jobs.swap_remove(at);
        queue.finished.push((id, result));
        if queue.finished.len() > 64 {
            drop(queue.finished.remove(0));
        }
        WAKE.notify_all();
        return;
    }
    queue.done.push((id, result));
    // Answers nobody collects (the caller timed out) must not pile up.
    if queue.done.len() > 256 {
        drop(queue.done.remove(0));
    }
    WAKE.notify_all();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::json;

    #[test]
    #[allow(
        clippy::disallowed_methods,
        reason = "a test waits for a fixture. docs/LINT_RULES.md"
    )]
    fn a_command_waits_for_the_frame_reply() {
        register(vec![CommandSpec {
            name: "echo".into(),
            description: String::new(),
            schema: json::object([]),
        }]);
        let frame = std::thread::spawn(|| loop {
            let pending = take().expect("frame thread");
            if let Some(cmd) = pending.into_iter().next() {
                reply(cmd.id, Ok(cmd.args));
                break;
            }
            std::thread::sleep(Duration::from_millis(1));
        });
        let out = call("echo", json::int(7), Duration::from_secs(5)).expect("reply");
        assert_eq!(out, json::int(7));
        frame.join().unwrap();
        assert!(call("nope", json::int(1), Duration::from_millis(10)).is_err());

        // A host with no frame loop blocks in `take_wait` instead of polling.
        assert!(take_wait(Duration::from_millis(1))
            .expect("frame thread")
            .is_empty());
        let host = std::thread::spawn(|| {
            let pending = take_wait(Duration::from_secs(5)).expect("frame thread");
            let cmd = pending.into_iter().next().expect("woken with a command");
            reply(cmd.id, Ok(cmd.args));
        });
        let out = call("echo", json::int(8), Duration::from_secs(5)).expect("reply");
        assert_eq!(out, json::int(8));
        host.join().unwrap();
    }
}
