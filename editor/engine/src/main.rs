//! Native Codex entry point. The editor server is Linux-first, like the editor.
#[cfg(target_os = "linux")]
mod bridge;
#[cfg(target_os = "linux")]
mod project;
#[cfg(target_os = "linux")]
mod server;
#[cfg(target_os = "linux")]
mod wire;

#[cfg(not(target_os = "linux"))]
fn main() -> std::process::ExitCode {
    eprintln!("genos-engine mcp requires Linux");
    std::process::ExitCode::FAILURE
}

#[cfg(target_os = "linux")]
fn main() {
    match run() {
        Ok(()) => genos_window::exit(0),
        Err(error) => {
            eprintln!("genos-engine: {error}");
            genos_window::exit(1)
        }
    }
}

#[cfg(target_os = "linux")]
#[allow(
    clippy::disallowed_methods,
    reason = "read the per-user runtime directory once at process startup"
)]
fn run() -> Result<(), String> {
    use project::Project;
    use std::env;
    use std::path::PathBuf;
    let mut args = env::args().skip(1);
    let command = match args.next().as_deref() {
        None | Some("--help" | "-h") => {
            println!(
                "genos-engine mcp       Manage project servers and serve MCP over stdio
genos-engine editor    Open the configured editor or shared viewport"
            );
            return Ok(());
        }
        Some("mcp") => args.next().unwrap_or_default(),
        Some("editor") => "editor".to_owned(),
        Some(other) => return Err(format!("unknown command {other}; try genos-engine --help")),
    };
    let mut size = None;
    let mut close = false;
    let mut shared = false;
    let mut extra = Vec::new();
    let mut root = None;
    let mut idle = None;
    let mut json = false;
    let mut restart = "restart";
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--project" if root.is_none() => {
                root = Some(PathBuf::from(args.next().ok_or("missing --project ROOT")?));
            }
            "--idle-seconds" if command == "backend" && idle.is_none() => {
                let seconds = args
                    .next()
                    .and_then(|s| s.parse::<std::num::NonZeroU32>().ok())
                    .ok_or("--idle-seconds needs a positive integer")?;
                idle = Some(u64::from(seconds.get()));
            }
            "--size" if command == "editor" && size.is_none() && !close => {
                size = Some(args.next().ok_or("missing --size WxH")?);
            }
            "--shared" if command == "editor" => shared = true,
            "--" if command == "editor" => {
                extra.extend(args);
                break;
            }
            "--close" if command == "editor" && size.is_none() => close = true,
            "--help" | "-h" if command == "editor" => {
                println!("{EDITOR_HELP}");
                return Ok(());
            }
            "--json" if matches!(command.as_str(), "status" | "restart") => json = true,
            "--confirm" if command == "restart" && restart == "restart" => restart = "confirm",
            "--when-idle" if command == "restart" && restart == "restart" => restart = "queue",
            "--help" | "-h" => {
                println!("{HELP}");
                return Ok(());
            }
            _ if command == "editor" => return Err(format!("unexpected {arg}\n{EDITOR_HELP}")),
            _ => return Err(format!("unexpected {arg}\n{HELP}")),
        }
    }
    if matches!(command.as_str(), "" | "--help" | "-h" | "help") {
        println!("{HELP}");
        return Ok(());
    }
    let runtime = if let Some(dir) = env::var_os("XDG_RUNTIME_DIR") {
        PathBuf::from(dir)
    } else {
        use std::os::unix::fs::MetadataExt;
        let uid = std::fs::metadata("/proc/self")
            .map_err(|e| e.to_string())?
            .uid();
        PathBuf::from(format!("/run/user/{uid}"))
    };
    let cwd = env::current_dir().map_err(|e| e.to_string())?;
    let project = Project::discover(root.as_deref().unwrap_or(&cwd), root.is_some())?;
    match command.as_str() {
        "editor" => editor(&project, &runtime, size.as_deref(), close, shared, extra),
        "serve" => bridge::serve(project, &runtime),
        "status" | "stop" => server::inspect(&project, &runtime, &command, json),
        "restart" => server::inspect(&project, &runtime, restart, json),
        "worker" => server::worker::run(&project, &runtime),
        "backend" => server::run(
            project,
            &runtime,
            std::time::Duration::from_secs(idle.unwrap_or(300)),
        ),
        _ => Err(format!("unknown mcp command {command}\n{HELP}")),
    }
}

#[cfg(target_os = "linux")]
const HELP: &str = "genos-engine mcp <command> [--project ROOT]
  serve          Provide MCP on stdin/stdout and attach to or start the project server
  backend [--idle-seconds N]  Run the supervisor directly (default grace period 300 seconds)
  status [--json]  Inspect the server without starting it
  stop           Stop a server with no clients, unsaved edits or pending Ask requests
  restart [--json] [--confirm | --when-idle]
                   Replace the worker with this build, preserving unsaved edits
  --confirm        Allow restart with active clients
  --when-idle      Pin this build and restart after the last client disconnects
  --json           Report status or restart as JSON
  --project ROOT   Use this exact project root instead of searching from the current directory
  --help           Show this help";

#[cfg(target_os = "linux")]
fn editor(
    project: &project::Project,
    runtime: &std::path::Path,
    size: Option<&str>,
    close: bool,
    shared: bool,
    extra: Vec<String>,
) -> Result<(), String> {
    if !shared && !close {
        if let Some(mut launch) = project.editor_command()? {
            use std::os::unix::process::CommandExt;
            if let Some(size) = size {
                launch.args(["--size", size]);
            }
            return Err(format!(
                "cannot start cargo for the project editor: {}",
                launch.args(extra).exec()
            ));
        }
    }
    if !extra.is_empty() {
        return Err("editor arguments require .genos/launch.json and cannot be used with --shared or --close".into());
    }
    server::editor(project, runtime, size, close)
}

#[cfg(target_os = "linux")]
const EDITOR_HELP: &str = "genos-engine editor [--project ROOT] [--size WxH] [--shared | -- EDITOR_ARGS...]
  Open the Cargo editor from .genos/launch.json in a trusted checkout.
  --shared         Use the shared viewport (default without launch.json)
  -- EDITOR_ARGS   Forward options to the configured editor
  --project ROOT   Use this exact project root
  --size WxH       Initial window size (default 1280x720)
  --close          Close only the shared viewport
In the shared viewport, drag a solid to move and save it. Ctrl+Z undoes, Ctrl+S saves the shared scene.
Ask queues text for agents. Play runs the game executable in .genos/project.toml.";
