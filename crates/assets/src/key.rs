//! The asset key: a stable random id stored in an asset (ADR 0047).
//!
//! A JSON document this engine writes (a mesh document, a skeleton, a skin
//! clip, a clip set) holds the key in its top-level `"key"` field. Every other
//! file holds it in a sidecar beside it, `<file>.gkey`, and a folder asset
//! holds it in `<folder>/asset.gkey`. A sidecar is one line: `key <hex>`.

use std::fmt;
use std::path::{Path, PathBuf};

/// The extension of a key sidecar.
pub const SIDECAR: &str = "gkey";
/// The sidecar inside a folder asset.
pub const FOLDER_SIDECAR: &str = "asset.gkey";
/// Hex digits in a key.
pub const DIGITS: usize = 16;
const HEX: &[u8; 16] = b"0123456789abcdef";

/// 16 lowercase hex digits: 64 random bits.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Key(String);

impl Key {
    /// # Errors
    /// The text is not 16 lowercase hex digits.
    pub fn parse(text: &str) -> Result<Key, String> {
        if text.len() == DIGITS && text.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)) {
            Ok(Key(text.to_owned()))
        } else {
            Err(format!("{text:?} is not an asset key; a key is {DIGITS} lowercase hex digits"))
        }
    }

    /// A new key from the operating system's random source.
    ///
    /// # Errors
    /// The random source cannot be read.
    pub fn mint() -> Result<Key, String> {
        use std::io::Read;
        let mut bytes = [0_u8; DIGITS / 2];
        std::fs::File::open("/dev/urandom")
            .and_then(|mut file| file.read_exact(&mut bytes))
            .map_err(|err| format!("/dev/urandom: {err}"))?;
        let text: String = bytes.iter().flat_map(|b| [char::from(HEX[usize::from(b >> 4)]), char::from(HEX[usize::from(b & 15)])]).collect();
        Ok(Key(text))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Where an asset keeps its key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Holder {
    /// The top-level `"key"` of a JSON document.
    Json(PathBuf),
    /// A sidecar file.
    Sidecar(PathBuf),
}

/// Where the asset at `file` (a file or a folder asset) keeps its key.
#[must_use]
pub fn holder(file: &Path, json: bool) -> Holder {
    if json {
        Holder::Json(file.to_path_buf())
    } else if file.is_dir() {
        Holder::Sidecar(file.join(FOLDER_SIDECAR))
    } else {
        let mut name = file.as_os_str().to_owned();
        name.push(".");
        name.push(SIDECAR);
        Holder::Sidecar(PathBuf::from(name))
    }
}

/// The key a sidecar's text names.
///
/// # Errors
/// The text is not `key <hex>`.
pub fn parse_sidecar(text: &str) -> Result<Key, String> {
    let line = text.lines().map(str::trim).find(|l| !l.is_empty() && !l.starts_with('#')).unwrap_or("");
    match line.split_whitespace().collect::<Vec<_>>().as_slice() {
        ["key", hex] => Key::parse(hex),
        _ => Err(format!("a key sidecar is one line, key <{DIGITS} hex digits>; found {line:?}")),
    }
}

/// The sidecar text for `key`.
#[must_use]
pub fn sidecar_text(key: &Key) -> String {
    format!("key {key}\n")
}

/// Where a top-level field named `name` starts in a JSON document's text:
/// the byte offset of its opening quote. Nested objects and strings are skipped.
fn top_level_field(text: &str, name: &str) -> Option<usize> {
    let quoted = format!("\"{name}\"");
    let bytes = text.as_bytes();
    let (mut depth, mut in_string, mut escaped) = (0_usize, false, false);
    for (i, &b) in bytes.iter().enumerate() {
        if in_string {
            match (escaped, b) {
                (true, _) => escaped = false,
                (false, b'\\') => escaped = true,
                (false, b'"') => in_string = false,
                (false, _) => {}
            }
            continue;
        }
        match b {
            b'"' => {
                if depth == 1 && text[i..].starts_with(&quoted) && text[i + quoted.len()..].trim_start().starts_with(':') {
                    return Some(i);
                }
                in_string = true;
            }
            b'{' | b'[' => depth += 1,
            b'}' | b']' => depth = depth.saturating_sub(1),
            _ => {}
        }
    }
    None
}

/// The text value after the field that starts at `at`: its quotes' offsets.
fn text_value(text: &str, at: usize) -> Result<Option<(usize, usize)>, String> {
    let after = &text[at..];
    let colon = after.find(':').ok_or("the document key has no value")?;
    let value = after[colon + 1..].trim_start();
    if value.starts_with("null") {
        return Ok(None);
    }
    if !value.starts_with('"') {
        return Err("the document key is not text".into());
    }
    let open = at + colon + 1 + (after[colon + 1..].len() - value.len());
    let close = text[open + 1..].find('"').ok_or("the document key has no end")? + open + 1;
    Ok(Some((open, close)))
}

/// The key the top-level `"key"` field of a JSON document names, read from
/// the first bytes only so a large document is not parsed. The engine writes
/// `format`, `version` and `key` before the body.
///
/// # Errors
/// The field is present and is not a key.
pub fn json_head_key(head: &str) -> Result<Option<Key>, String> {
    let Some(at) = top_level_field(head, "key") else {
        return Ok(None);
    };
    match text_value(head, at)? {
        Some((open, close)) => Key::parse(&head[open + 1..close]).map(Some),
        None => Ok(None),
    }
}

/// Read the key `holder` holds. `None` when it holds none.
///
/// # Errors
/// The holder names a key that is not one, or cannot be read.
pub fn read(holder: &Holder) -> Result<Option<Key>, String> {
    match holder {
        Holder::Json(file) => json_head_key(&head_text(file)?),
        Holder::Sidecar(file) => match std::fs::read_to_string(file) {
            Ok(text) => parse_sidecar(&text).map(Some),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(err) => Err(format!("{}: {err}", file.display())),
        },
    }
}

/// The first bytes of a JSON document: the engine writes `format`, `version`
/// and `key` before the body.
///
/// # Errors
/// The file cannot be read.
pub fn head_text(file: &Path) -> Result<String, String> {
    use std::io::Read;
    let mut head = [0_u8; 512];
    let read = std::fs::File::open(file).and_then(|mut f| f.read(&mut head)).map_err(|err| format!("{}: {err}", file.display()))?;
    Ok(String::from_utf8_lossy(&head[..read]).into_owned())
}

/// Write `key` into a sidecar holder.
///
/// # Errors
/// The holder is a JSON document (its writer owns the key), or the file cannot be written.
pub fn write_sidecar(holder: &Holder, key: &Key) -> Result<(), String> {
    match holder {
        Holder::Sidecar(file) => std::fs::write(file, sidecar_text(key)).map_err(|err| format!("{}: {err}", file.display())),
        Holder::Json(file) => Err(format!("{}: a JSON document keeps its key in its own \"key\" field; its writer sets it", file.display())),
    }
}

/// Put `key` into a JSON document's text: replace its top-level `"key"`, or
/// add one after `"version"`.
///
/// # Errors
/// The text has no top-level `"version"` field to follow.
pub fn set_json_key(text: &str, key: &Key) -> Result<String, String> {
    if let Some(at) = top_level_field(text, "key") {
        let after_colon = at + text[at..].find(':').ok_or("the document key has no value")? + 1;
        if let Some((open, close)) = text_value(text, at)? {
            return Ok(format!("{}\"{key}\"{}", &text[..open], &text[close + 1..]));
        }
        let null_at = after_colon + text[after_colon..].find("null").ok_or("the document key has no value")?;
        return Ok(format!("{}\"{key}\"{}", &text[..null_at], &text[null_at + 4..]));
    }
    let at = top_level_field(text, "version").ok_or("the document has no version field to put the key after")?;
    let end = at + text[at..].find(',').ok_or("the document has nothing after its version")?;
    Ok(format!("{},\"key\":\"{key}\"{}", &text[..end], &text[end..]))
}
