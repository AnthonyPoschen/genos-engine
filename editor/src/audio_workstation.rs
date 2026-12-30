//! Local replay transport for project audio panels. Only an explicit editor
//! launch opens the listener. A project supplies the panel and render commands.
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::time::Duration;

mod audition;
pub use audition::{audition, Audition};

type Handler = fn(&[u8]) -> Result<Vec<u8>, String>;

/// Serve one bounded command at a time so a second render cannot race a save.
///
/// # Errors
/// Returns a bind or listener error. A disconnected client only cancels its reply.
pub fn serve(port: u16, panel: &str, command: Handler) -> io::Result<()> {
    let server = TcpListener::bind(("127.0.0.1", port))?;
    let host = server.local_addr()?.to_string();
    println!("Audio workstation at http://{host}/");
    for client in server.incoming() {
        if let Err(err) = handle(&mut client?, &host, panel, command) {
            eprintln!("audio workstation: {err}");
        }
    }
    Ok(())
}

fn handle(socket: &mut TcpStream, host: &str, panel: &str, command: Handler) -> io::Result<()> {
    socket.set_read_timeout(Some(Duration::from_secs(3)))?;
    socket.set_write_timeout(Some(Duration::from_secs(5)))?;
    let mut reader = BufReader::new(socket.take(131_072));
    let mut header = String::new();
    while !header.ends_with("\r\n\r\n") {
        if reader.read_line(&mut header)? == 0 || header.len() > 8192 {
            return Ok(());
        }
    }
    let mut lines = header.lines();
    let request = lines.next().unwrap_or_default();
    let field = |name: &str| {
        lines
            .clone()
            .filter_map(|s| s.split_once(':'))
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.trim())
    };
    if field("Host") != Some(host) || field("Origin").is_some_and(|o| o != format!("http://{host}"))
    {
        return reply(socket, 403, "text/plain", b"Local editor only");
    }
    match request {
        "GET / HTTP/1.1" => reply(socket, 200, "text/html; charset=utf-8", panel.as_bytes()),
        "GET /listen HTTP/1.1" => reply(
            socket,
            200,
            "text/html; charset=utf-8",
            include_bytes!("audio_workstation/listen.html"),
        ),
        "POST /cmd HTTP/1.1" if field("Content-Type") == Some("application/json") => {
            let Some(n) = field("Content-Length")
                .and_then(|v| v.parse::<usize>().ok())
                .filter(|n| *n <= 65536)
            else {
                return reply(socket, 400, "text/plain", b"Invalid command length");
            };
            let mut body = vec![0; n];
            reader.read_exact(&mut body)?;
            match command(&body) {
                Ok(data) => reply(socket, 200, "application/octet-stream", &data),
                Err(e) => reply(socket, 400, "text/plain", e.as_bytes()),
            }
        }
        _ => reply(socket, 404, "text/plain", b"Missing resource"),
    }
}
fn reply(socket: &mut TcpStream, status: u16, kind: &str, body: &[u8]) -> io::Result<()> {
    write!(socket,"HTTP/1.1 {status} {}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nX-Frame-Options: DENY\r\nX-Content-Type-Options: nosniff\r\nConnection: close\r\n\r\n",if status==200{"OK"}else{"Error"},body.len())?;
    socket.write_all(body)
}
