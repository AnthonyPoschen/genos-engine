use genos_mcp::json::{self, int, object, string, Value};
use std::io::{self, BufRead, Read, Write};

pub type Rpc = Result<Value, (i64, String)>;

pub fn read(reader: &mut impl BufRead) -> io::Result<Option<String>> {
    let mut line = String::new();
    let mut limited = reader.take(16 * 1024 * 1024);
    match limited.read_line(&mut line)? {
        0 => Ok(None),
        _ if limited.limit() == 0 => Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "oversize MCP message",
        )),
        _ => Ok(Some(line)),
    }
}

pub fn send(mut writer: impl Write, message: &Value) -> Result<(), String> {
    writeln!(writer, "{}", json::encode(message))
        .and_then(|()| writer.flush())
        .map_err(|e| e.to_string())
}

pub fn receive(reader: &mut impl BufRead) -> Result<Value, String> {
    let line = read(reader)
        .map_err(|e| e.to_string())?
        .ok_or("project server disconnected")?;
    json::parse(&line)
}

pub fn response(id: Value, result: Rpc) -> Value {
    let outcome = match result {
        Ok(value) => ("result", value),
        Err((code, message)) => (
            "error",
            object([("code", int(code)), ("message", string(message))]),
        ),
    };
    object([("jsonrpc", string("2.0")), ("id", id), outcome])
}

pub fn text(value: &Value, key: &str) -> Result<String, String> {
    value
        .get(key)
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| format!("missing {key}"))
}

pub fn fields(value: &mut Value) -> Result<&mut Vec<(String, Value)>, String> {
    if let Value::Object(entries) = value {
        Ok(entries)
    } else {
        Err("expected an object".into())
    }
}
