//! A command that outruns its caller's wait keeps running as a job, and its
//! reply is collected later instead of lost.

#![expect(clippy::expect_used, reason = "a test aborts when a fixture fails")]
#![expect(clippy::unwrap_used, reason = "a test aborts when a fixture fails")]

use std::time::Duration;

use genos_mcp::command::{self, CommandSpec, Job, Outcome};
use genos_mcp::json;

#[test]
fn a_slow_command_becomes_a_job_and_its_reply_is_kept() {
    command::register(vec![CommandSpec { name: "slow".into(), description: String::new(), schema: json::object([]) }]);
    // The host holds the command until the test lets it finish, so it is
    // running (taken, not replied) when the caller's wait ends.
    let (finish, release) = std::sync::mpsc::channel::<()>();
    let host = std::thread::spawn(move || {
        let pending = command::take_wait(Duration::from_secs(5)).expect("frame thread");
        let cmd = pending.into_iter().next().expect("woken with a command");
        release.recv().expect("released");
        command::reply(cmd.id, Ok(cmd.args));
    });
    let outcome = command::call_or_job("slow", json::int(9), Duration::from_millis(100));
    assert!(matches!(outcome, Outcome::Running(_)), "a command still running past the wait is a job: {outcome:?}");
    let Outcome::Running(job) = outcome else { return };
    assert_eq!(command::job_status(job), Job::Running);
    finish.send(()).unwrap();
    assert_eq!(command::job_wait(job, Duration::from_secs(5)), Job::Finished(Ok(json::int(9))));
    assert_eq!(command::job_status(job), Job::Unknown, "a reply is handed over once");
    host.join().unwrap();
}
