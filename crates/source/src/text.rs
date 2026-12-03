//! Canonical tokens. Floats re-parse to the same `f32` bits, and strings are quoted.

use crate::error::{bad, SourceError};

/// An identifier: a lower-case letter, then up to 31 letters, digits, `_` or `-`.
#[must_use]
pub fn is_id(text: &str) -> bool {
    let mut chars = text.chars();
    match chars.next() {
        Some(first) if first.is_ascii_lowercase() => {}
        _ => return false,
    }
    text.len() <= 32
        && text
            .chars()
            .all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '_' || ch == '-')
}

/// Trailing integer of an id, for a stable order (`m2` before `m10`).
#[must_use]
pub fn id_number(id: &str) -> u32 {
    let tail = id.trim_start_matches(|ch: char| !ch.is_ascii_digit());
    tail.parse().unwrap_or(0)
}

pub(crate) fn quote(text: &str) -> String {
    let mut out = String::from("\"");
    for ch in text.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            other => out.push(other),
        }
    }
    out.push('"');
    out
}

/// Split one line into tokens. A `#` outside quotes starts a comment.
///
/// # Errors
///
/// An unfinished quote or an unknown escape.
pub fn tokenize(line: &str) -> Result<Vec<String>, SourceError> {
    let mut out = Vec::new();
    let mut chars = line.chars().peekable();
    while let Some(ch) = chars.peek().copied() {
        if ch.is_whitespace() {
            chars.next();
            continue;
        }
        if ch == '#' {
            break;
        }
        if ch == '"' {
            chars.next();
            let mut text = String::new();
            loop {
                let Some(next) = chars.next() else {
                    return Err(bad("unterminated quote"));
                };
                match next {
                    '"' => break,
                    '\\' => {
                        let Some(escaped) = chars.next() else {
                            return Err(bad("bad escape"));
                        };
                        match escaped {
                            '\\' => text.push('\\'),
                            '"' => text.push('"'),
                            'n' => text.push('\n'),
                            'r' => text.push('\r'),
                            't' => text.push('\t'),
                            _ => return Err(bad("bad escape")),
                        }
                    }
                    other => text.push(other),
                }
            }
            out.push(text);
            continue;
        }
        let mut text = String::new();
        while let Some(next) = chars.peek().copied() {
            if next.is_whitespace() || next == '#' {
                break;
            }
            text.push(next);
            chars.next();
        }
        out.push(text);
    }
    Ok(out)
}

/// Non-blank, non-comment lines, tokenised.
///
/// # Errors
///
/// A line that [`tokenize`] refuses.
pub fn logical_lines(text: &str) -> Result<Vec<Vec<String>>, SourceError> {
    let mut lines = Vec::new();
    for (index, line) in text.lines().enumerate() {
        let words = tokenize(line)?;
        if words.is_empty() {
            continue;
        }
        if words.iter().any(|word| word.contains('\n')) {
            return Err(bad(format!("line {}: newline in a token", index + 1)));
        }
        lines.push(words);
    }
    Ok(lines)
}

pub(crate) fn join_line(words: &[impl AsRef<str>]) -> String {
    let mut line = String::new();
    for (index, word) in words.iter().enumerate() {
        if index > 0 {
            line.push(' ');
        }
        line.push_str(word.as_ref());
    }
    line.push('\n');
    line
}

/// Spell `value` so [`parse_f32`] returns the same bits.
///
/// Finite values use the shortest fixed decimal that round-trips, then the
/// shortest scientific form. `NaN` and the infinities use a fixed token.
#[must_use]
pub fn format_f32(value: f32) -> String {
    if value.is_nan() {
        return format!("bits:{:08x}", value.to_bits());
    }
    if value.is_infinite() {
        return if value.is_sign_positive() {
            "inf".to_owned()
        } else {
            "-inf".to_owned()
        };
    }
    if value.to_bits() == 0 {
        return "0".to_owned();
    }
    if value.to_bits() == 0x8000_0000 {
        return "-0".to_owned();
    }
    let mut best: Option<String> = None;
    for prec in 0..=9 {
        let raw = format!("{value:.prec$}");
        if let Some(trimmed) = trim_fixed(&raw, value) {
            best = Some(shorter(best, trimmed));
        }
    }
    for digits in 1..=9 {
        let raw = format!("{value:.digits$e}");
        if parses_same(&raw, value) {
            best = Some(shorter(best, raw));
        }
    }
    best.unwrap_or_else(|| format!("bits:{:08x}", value.to_bits()))
}

fn shorter(best: Option<String>, candidate: String) -> String {
    match best {
        Some(current) if current.len() <= candidate.len() => current,
        _ => candidate,
    }
}

fn trim_fixed(raw: &str, value: f32) -> Option<String> {
    if !parses_same(raw, value) {
        return None;
    }
    let Some((head, frac)) = raw.split_once('.') else {
        return parses_same(raw, value).then(|| raw.to_owned());
    };
    let mut body = frac.to_owned();
    while body.ends_with('0') {
        body.pop();
        let candidate = if body.is_empty() {
            head.to_owned()
        } else {
            format!("{head}.{body}")
        };
        if !parses_same(&candidate, value) {
            body.push('0');
            break;
        }
    }
    if body.is_empty() {
        parses_same(head, value).then(|| head.to_owned())
    } else {
        let candidate = format!("{head}.{body}");
        parses_same(&candidate, value).then_some(candidate)
    }
}

fn parses_same(text: &str, value: f32) -> bool {
    text.parse::<f32>()
        .is_ok_and(|back| back.to_bits() == value.to_bits())
}

/// Parse one float token.
///
/// # Errors
///
/// The token is not a finite decimal, `inf`, `-inf`, `-0`, or `bits:` plus 8 hex digits.
pub fn parse_f32(text: &str) -> Result<f32, SourceError> {
    if let Some(hex) = text.strip_prefix("bits:") {
        if hex.len() == 8 && hex.chars().all(|ch| ch.is_ascii_hexdigit()) {
            let bits = u32::from_str_radix(hex, 16).map_err(|_| bad("float bits"))?;
            return Ok(f32::from_bits(bits));
        }
        return Err(bad("float bits"));
    }
    if text == "-0" {
        return Ok(-0.0);
    }
    let value: f32 = text.parse().map_err(|_| bad(format!("float {text}")))?;
    if value.is_finite() || value.is_infinite() {
        Ok(value)
    } else {
        Err(bad("float"))
    }
}

pub(crate) fn format_f32s(values: &[f32]) -> String {
    values
        .iter()
        .map(|value| format_f32(*value))
        .collect::<Vec<_>>()
        .join(" ")
}

pub(crate) fn parse_f32s(words: &[String]) -> Result<Vec<f32>, SourceError> {
    words.iter().map(|word| parse_f32(word)).collect()
}

pub(crate) fn parse_u32(text: &str) -> Result<u32, SourceError> {
    if text.starts_with('+') || text.starts_with('-') {
        return Err(bad("integer"));
    }
    text.parse().map_err(|_| bad("integer"))
}

pub(crate) fn parse_i32(text: &str) -> Result<i32, SourceError> {
    text.parse().map_err(|_| bad("integer"))
}

pub(crate) fn parse_usize(text: &str) -> Result<usize, SourceError> {
    let value = parse_u32(text)?;
    usize::try_from(value).map_err(|_| bad("integer"))
}

/// Relative path with no `.` or `..` component and no backslash.
///
/// # Errors
///
/// The path leaves the asset directory.
pub fn relative_path(text: &str) -> Result<String, SourceError> {
    if text.is_empty()
        || text.starts_with('/')
        || text.contains('\\')
        || text
            .split('/')
            .any(|part| part.is_empty() || part == "." || part == "..")
    {
        return Err(bad(format!("path {text}")));
    }
    Ok(text.to_owned())
}

pub(crate) fn is_hash(text: &str) -> bool {
    text.len() == 64
        && text
            .chars()
            .all(|ch| ch.is_ascii_hexdigit() && !ch.is_ascii_uppercase())
}

#[cfg(test)]
mod tests {
    use super::{format_f32, parse_f32};

    #[test]
    #[expect(
        clippy::expect_used,
        reason = "a float that does not reparse is a test failure"
    )]
    fn floats_keep_their_bits() {
        let samples = [
            0u32,
            0x8000_0000,
            0x3f80_0000,
            0xbf80_0000,
            0x3f00_0000,
            0x3dcc_cccd,
            0x7f80_0000,
            0xff80_0000,
            0x7fc0_0000,
            0x0080_0000,
            0x7f7f_ffff,
            1,
            0x00ff_ffff,
        ];
        for bits in samples {
            let value = f32::from_bits(bits);
            let text = format_f32(value);
            let back = parse_f32(&text).expect("parse");
            assert_eq!(back.to_bits(), bits, "{text}");
        }
    }
}
