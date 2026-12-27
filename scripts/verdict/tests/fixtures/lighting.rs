use std::{
    env, fs,
    io::{BufRead, BufReader, Read, Write},
    net::TcpListener,
    path::Path,
};

fn main() -> std::io::Result<()> {
    let args: Vec<_> = env::args().collect();
    if args.iter().any(|s| s == "--help") {
        println!("--headless --scene --checkpoint --out --size --menu --mcp-port");
        return Ok(());
    }
    assert!(args.contains(&"--headless".to_string()));
    assert!(!args.iter().any(|s| s == "--ui" || s == "--display"));
    let vars: std::collections::HashMap<_, _> = env::vars().collect();
    assert_eq!(vars["WAYLAND_DISPLAY"], "wayland-test");
    assert!(!vars.contains_key("DISPLAY"));
    let value = |flag: &str| {
        args.windows(2)
            .find_map(|pair| (pair[0] == flag).then_some(&pair[1]))
            .expect("command option")
    };
    let dir = Path::new(value("--out"));
    assert!(dir.is_absolute());
    let server = TcpListener::bind(format!("127.0.0.1:{}", value("--mcp-port")))?;
    for stream in server.incoming() {
        let mut stream = stream?;
        let mut reader = BufReader::new(&stream);
        let mut req = String::new();
        reader.read_line(&mut req)?;
        let mut length = 0;
        loop {
            let mut line = String::new();
            reader.read_line(&mut line)?;
            if line.trim().is_empty() {
                break;
            }
            if let Some(n) = line.strip_prefix("Content-Length: ") {
                length = n.trim().parse().expect("byte count");
            }
        }
        let mut body = vec![0; length];
        reader.read_exact(&mut body)?;
        let reply = if req.contains("/wait_settled") {
            let limit = if dir.to_string_lossy().contains("run-") {
                600
            } else {
                180
            };
            assert!(String::from_utf8_lossy(&body).contains(&format!("\"timeout_frames\":{limit}")));
            r#"{"settled":true,"frames":12}"#
        } else if req.contains("/timing") {
            r#"{"frame_ms":16.0}"#
        } else if req.contains("/capture") {
            let body = String::from_utf8_lossy(&body);
            assert!(body.contains("\"ui\":false"));
            assert!(body.contains(&dir.join("pose.png").display().to_string()));
            fs::write(dir.join("pose.png"), b"P6\n2 1 255\nabcdef")?;
            "{}"
        } else {
            "{}"
        };
        write!(
            stream,
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reply}",
            reply.len()
        )?;
        if req.contains("/quit") {
            fs::write(dir.join("quit"), "ok")?;
            break;
        }
    }
    Ok(())
}
