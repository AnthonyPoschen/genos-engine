//! Anthony's interface rules. A menu label is short and has no sentence.
//! A tab stays one line. No command is reachable only by F1–F12.

use crate::pages::DebugPage;

/// Longest menu or command label, in characters.
pub const LABEL_LIMIT: usize = 24;

/// Bitmap cell the dock labels use, in pixels. Matches `genos-ui` text.
const CELL_W: f32 = 12.0;

/// One command a menu, a key, and the palette share.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Command {
    pub id: &'static str,
    pub label: &'static str,
    /// Empty when the command is palette-only.
    pub key: &'static str,
    /// Shown as a tooltip, never as menu text. Empty means no tooltip.
    pub tooltip: &'static str,
}

/// Commands the menu, the keys, and the palette share.
pub const COMMANDS: [Command; 14] = [
    Command {
        id: "open_demo",
        label: "Open demo",
        key: "Ctrl+O",
        tooltip: "",
    },
    Command {
        id: "frame_selection",
        label: "Frame selection",
        key: "Ctrl+Shift+A",
        tooltip: "",
    },
    Command {
        id: "focus_selection",
        label: "Focus selection",
        key: "F",
        tooltip: "",
    },
    Command {
        id: "select_sun",
        label: "Select sun",
        key: "",
        tooltip: "",
    },
    Command {
        id: "select_parent",
        label: "Select parent",
        key: "P",
        tooltip: "",
    },
    Command {
        id: "palette",
        label: "Command palette",
        key: "Ctrl+Shift+P",
        tooltip: "",
    },
    Command {
        id: "debug_next",
        label: "Next debug page",
        key: "Ctrl+Shift+D",
        tooltip: "",
    },
    Command {
        id: "restore",
        label: "Restore session",
        key: "Ctrl+Shift+R",
        tooltip: "",
    },
    Command {
        id: "undo",
        label: "Undo",
        key: "Ctrl+Z",
        tooltip: "",
    },
    Command {
        id: "undo_agent",
        label: "Undo agent change",
        key: "Ctrl+Alt+Z",
        tooltip: "",
    },
    Command {
        id: "hold",
        label: "Hold agent edits",
        key: "Ctrl+Shift+H",
        tooltip: "",
    },
    Command {
        id: "redo",
        label: "Redo",
        key: "Ctrl+Shift+Z",
        tooltip: "",
    },
    Command {
        id: "duplicate",
        label: "Duplicate",
        key: "Ctrl+D",
        tooltip: "",
    },
    Command {
        id: "delete",
        label: "Delete",
        key: "Ctrl+Shift+X",
        tooltip: "",
    },
];

/// Menu titles. Each entry is the menu's label, with no help sentence.
pub const MENUS: [&str; 3] = ["Scene", "Edit", "View"];

/// Fail when a label is a sentence or longer than [`LABEL_LIMIT`].
///
/// # Errors
///
/// The label has a full stop or is past the limit.
pub fn check_label(label: &str) -> Result<(), String> {
    if label.contains('.') {
        return Err(format!("menu label has a full stop: {label}"));
    }
    if label.chars().count() > LABEL_LIMIT {
        return Err(format!("menu label is longer than {LABEL_LIMIT}: {label}"));
    }
    Ok(())
}

/// True when `key` is F1–F12 with no modifier.
///
/// `F5` and the input name `key_f5` are the same key. A chord (`Ctrl+F5`)
/// is not only an F key.
#[must_use]
pub fn f_key_only(key: &str) -> bool {
    let key = key.trim();
    if key.is_empty() || key.contains('+') {
        return false;
    }
    let name = key.strip_prefix("key_").unwrap_or(key);
    let number = name
        .strip_prefix('F')
        .or_else(|| name.strip_prefix('f'))
        .unwrap_or("");
    matches!(
        number,
        "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "10" | "11" | "12"
    )
}

/// Fail when the only binding is an F key.
///
/// # Errors
///
/// `key` is F1–F12 and the command has no other binding.
pub fn check_key(key: &str) -> Result<(), String> {
    if f_key_only(key) {
        return Err(format!("command is bound only to {key}"));
    }
    Ok(())
}

/// Fit a tab title into `width` pixels. The result is one line.
///
/// A title that fits is unchanged. Otherwise whole words are dropped from the
/// end and the label ends in an ellipsis. A word is never cut in half.
#[must_use]
pub fn fit_tab(title: &str, width: f32) -> String {
    if fits(title, width) {
        return title.to_string();
    }
    let words: Vec<&str> = title.split(' ').filter(|word| !word.is_empty()).collect();
    let mut keep = words.len();
    while keep > 0 {
        let stem = words[..keep].join(" ");
        let fitted = format!("{stem}…");
        if fits(&fitted, width) {
            return fitted;
        }
        keep -= 1;
    }
    "…".to_string()
}

fn fits(text: &str, width: f32) -> bool {
    let mut used = 0.0_f32;
    for _ in text.chars() {
        used += CELL_W;
    }
    used <= width
}

/// The fitted label is the title, or an ellipsis after a whole-word prefix.
#[must_use]
pub fn tab_keeps_words(title: &str, fitted: &str) -> bool {
    if fitted.contains('\n') {
        return false;
    }
    if fitted == title {
        return true;
    }
    let Some(stem) = fitted.strip_suffix('…') else {
        return false;
    };
    if stem.is_empty() {
        return true;
    }
    let words: Vec<&str> = title.split(' ').filter(|word| !word.is_empty()).collect();
    (1..=words.len()).any(|count| words[..count].join(" ") == stem)
}

/// Check every command, menu, and debug-page title.
///
/// # Errors
///
/// A label or a key breaks a rule above.
pub fn check_commands(pages: &[DebugPage]) -> Result<(), String> {
    for menu in MENUS {
        check_label(menu)?;
    }
    for command in COMMANDS {
        check_label(command.label)?;
        check_key(command.key)?;
    }
    for page in pages {
        check_label(&page.title)?;
    }
    Ok(())
}

/// Leaf titles the stage-1 dock paints, in tree order.
pub const LEAF_TITLES: [&str; 4] = ["Assets", "Viewport", "Selection", "Debug"];
