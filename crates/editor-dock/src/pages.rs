//! Debug pages: the editor's Game and scene panel. The rows are
//! `crates/scene-program/editor_menu.txt`, in that file's order. The lighting
//! program's own table, `menu.txt`, is not read here.
//!
//! The panel model reads the same file with the same five fields. This copy of
//! the grammar keeps the editor crate off the frame loop. A test reads the
//! file from disk and requires the same setting list.

/// One setting row on a debug page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DebugRow {
    /// Fold title. Empty when the row sits on the page with no fold.
    pub section: String,
    /// Config key, the same token the drawer binds.
    pub setting: String,
}

/// One debug page, in first-seen tab order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DebugPage {
    pub title: String,
    pub rows: Vec<DebugRow>,
}

const MENU: &str = include_str!("../../../crates/scene-program/editor_menu.txt");

/// The pages compiled from the menu table.
#[must_use]
pub fn debug_pages() -> Vec<DebugPage> {
    parse_menu(MENU).unwrap_or_default()
}

/// Parse the menu table.
///
/// # Errors
///
/// A line is not five fields, a fold state is not open or closed, a field is
/// empty, or the table has no settings.
pub fn parse_menu(text: &str) -> Result<Vec<DebugPage>, String> {
    let mut pages: Vec<DebugPage> = Vec::new();
    let mut count = 0_u32;
    for (index, raw) in text.lines().enumerate() {
        let line = raw.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        let parts: Vec<&str> = line.split('|').map(str::trim).collect();
        if parts.len() != 5 {
            return Err(format!(
                "menu layout line {}: expected tab | section | title | open or closed | setting",
                index + 1
            ));
        }
        if parts[3] != "open" && parts[3] != "closed" {
            return Err(format!(
                "menu layout line {}: {} is not open or closed",
                index + 1,
                parts[3]
            ));
        }
        if parts[0].is_empty() || parts[1].is_empty() || parts[2].is_empty() || parts[4].is_empty()
        {
            return Err(format!("menu layout line {}: missing a field", index + 1));
        }
        let title = parts[0].to_string();
        let section = if parts[1] == "-" {
            String::new()
        } else {
            parts[2].to_string()
        };
        if pages.last().is_none_or(|page| page.title != title) {
            if let Some(existing) = pages.iter_mut().find(|page| page.title == title) {
                existing.rows.push(DebugRow {
                    section,
                    setting: parts[4].to_string(),
                });
            } else {
                pages.push(DebugPage {
                    title,
                    rows: vec![DebugRow {
                        section,
                        setting: parts[4].to_string(),
                    }],
                });
            }
        } else if let Some(page) = pages.last_mut() {
            page.rows.push(DebugRow {
                section,
                setting: parts[4].to_string(),
            });
        }
        count = count.saturating_add(1);
    }
    if count == 0 {
        return Err("menu layout is empty".into());
    }
    Ok(pages)
}

/// Setting keys in page order, then row order.
#[must_use]
pub fn setting_keys(pages: &[DebugPage]) -> Vec<String> {
    pages
        .iter()
        .flat_map(|page| page.rows.iter().map(|row| row.setting.clone()))
        .collect()
}
