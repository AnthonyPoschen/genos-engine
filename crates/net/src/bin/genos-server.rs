use std::fs::{self, File};
use std::io::BufWriter;
use std::net::SocketAddr;
use std::num::NonZeroU64;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{Duration, Instant};

use genos_net::replay::ReplayReader;
use genos_net::server::{transport::Host, Server};
use genos_net::{NetBody, NetId, NetSettings, TickClock, SIM_HZ};

const HELP: &str = "genos-server runs a headless UDP session at 60 Hz.
Each peer owns one empty body. This host uses an all-zero content manifest
and discards game requests.

Usage
  genos-server [--bind IP:PORT] [--listen] [--ticks N] [--out DIR]
  genos-server --replay FILE

  --bind IP:PORT   Bind UDP to this address (default 127.0.0.1:7777).
                   Use port 0 to let the OS select a free port.
  --listen         Add a local client and use the listen server limits.
  --ticks N        Stop after N ticks (N > 0). Omit this to run until stopped.
  --out DIR        Create session.gnr in DIR (default ./genos-debug/server).
                   An existing file stops the command.
  --replay FILE    Verify each recorded frame and print a summary offline.
  -h, --help       Show this help.";

struct Options {
    bind: SocketAddr,
    listen: bool,
    ticks: Option<NonZeroU64>,
    out: PathBuf,
}

fn playback(path: &Path) -> Result<(), String> {
    let file = File::open(path).map_err(|e| format!("open {}: {e}", path.display()))?;
    let mut reader = ReplayReader::new(file)?;
    let mut frames = 0u64;
    let mut actions = 0usize;
    let mut last = None;
    while let Some(frame) = reader.next_frame()? {
        frames += 1;
        actions += frame.actions.len();
        last = Some((frame.tick, frame.world.len()));
    }
    let (tick, bodies) = last.ok_or("replay contains no frames")?;
    println!("verified_frames={frames} last_tick={tick} bodies={bodies} actions={actions}");
    Ok(())
}

fn serve(options: &Options) -> Result<(), String> {
    let settings = if options.listen {
        NetSettings::listen()
    } else {
        NetSettings::default()
    };
    fs::create_dir_all(&options.out)
        .map_err(|e| format!("create {}: {e}", options.out.display()))?;
    let path = options.out.join("session.gnr");
    let writer = File::create_new(&path).map_err(|e| format!("create {}: {e}", path.display()))?;
    let mut server = Server::new(settings, BufWriter::new(writer))?;
    let mut admitted = 0u32;
    let mut add_owner = |server: &mut Server<BufWriter<File>>| -> Result<NetId, String> {
        let index = admitted.checked_add(1).ok_or("owner IDs exhausted")?;
        let id = NetId {
            index,
            generation: 1,
        };
        server.insert(id, NetBody::default())?;
        admitted = index;
        Ok(id)
    };
    let local = options.listen.then(|| add_owner(&mut server)).transpose()?;
    let mut host = Host::bind(options.bind, server, [0; 32], local).inspect_err(|_| {
        let _ = fs::remove_file(&path);
    })?;
    println!(
        "bound={} listen={} hz={SIM_HZ} replay={}",
        host.addr()?,
        options.listen,
        path.display()
    );
    let mut clock = TickClock::new(4);
    let mut ticks = 0u64;
    let mut disconnected = 0u64;
    let mut requests = 0usize;
    let mut inputs = 0usize;
    let mut previous = Instant::now();
    loop {
        let now = Instant::now();
        let due = clock.advance(now.duration_since(previous));
        previous = now;
        if due == 0 {
            let remaining = Duration::from_secs_f64((1.0 - clock.alpha()) / f64::from(SIM_HZ));
            std::thread::park_timeout(remaining);
            continue;
        }
        for _ in 0..due {
            host.poll(None, |server, _| add_owner(server))?;
            for id in host.take_disconnected() {
                host.server.remove(id);
                disconnected += 1;
            }
            requests += host.server.take_requests().len();
            inputs += host.server.take_inputs().len();
            host.step()?;
            ticks += 1;
            let done = options.ticks.is_some_and(|limit| ticks == limit.get());
            if done || ticks.is_multiple_of(u64::from(SIM_HZ)) {
                let stats = host.server.stats;
                println!(
                    "ticks={ticks} dropped_ticks={} players={} snapshots={} full={} deferred={} bytes={} \
                     disconnected={disconnected} rejected={} discarded_requests={requests} discarded_inputs={inputs}",
                    clock.ticks_behind(), host.server.bodies().len(), stats.snapshots,
                    stats.full,stats.deferred,stats.bytes,host.rejected()
                );
            }
            if done {
                return host.server.flush();
            }
        }
    }
}

fn run() -> Result<(), String> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if let [flag, path] = args.as_slice() {
        if flag == "--replay" {
            return playback(Path::new(path));
        }
    }
    let mut options = Options {
        bind: SocketAddr::from(([127, 0, 0, 1], 7777)),
        listen: false,
        ticks: None,
        out: PathBuf::from("genos-debug/server"),
    };
    let mut args = args.into_iter();
    while let Some(flag) = args.next() {
        let mut value = || args.next().ok_or_else(|| format!("{flag} needs a value"));
        match flag.as_str() {
            "--bind" => options.bind = value()?.parse().map_err(|_| "--bind needs IP:PORT")?,
            "--listen" => options.listen = true,
            "--ticks" => {
                options.ticks = Some(
                    value()?
                        .parse()
                        .map_err(|_| "--ticks needs a positive integer")?,
                );
            }
            "--out" => options.out = value()?.into(),
            "--replay" => return Err("use --replay FILE alone".into()),
            "--help" | "-h" => {
                println!("{HELP}");
                return Ok(());
            }
            _ => return Err(format!("unknown argument {flag}. See --help")),
        }
    }
    serve(&options)
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("genos-server: {error}");
            ExitCode::FAILURE
        }
    }
}
