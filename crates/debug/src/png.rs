#![expect(clippy::missing_errors_doc, reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md")]
#![expect(clippy::must_use_candidate, reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md")]

//! Minimal PNG writer for readback pictures: stored deflate blocks, no compression.

/// PNG of the renderer's BGRA readback.
pub fn encode_png(width: u32, height: u32, bgra: &[u8]) -> Vec<u8> {
    encode_rgb(
        width,
        height,
        &crate::Image::from_bgra(width, height, bgra).rgb,
    )
}

pub use genos_load::encode_rgb;

pub fn write_png(
    path: &std::path::Path,
    width: u32,
    height: u32,
    bgra: &[u8],
) -> Result<(), String> {
    std::fs::write(path, encode_png(width, height, bgra)).map_err(|err| err.to_string())
}
