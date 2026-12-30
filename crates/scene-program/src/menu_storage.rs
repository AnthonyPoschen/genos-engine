use super::{MenuFold, State};
use std::path::{Path, PathBuf};

fn menu_fold_path(out: &Path) -> PathBuf {
    out.join("menu").join("collapsed.txt")
}

fn menu_tab_path(out: &Path) -> PathBuf {
    out.join("menu").join("tab.txt")
}

pub(super) fn load_menu_folds(out: &Path) -> Option<Vec<String>> {
    let text = std::fs::read_to_string(menu_fold_path(out)).ok()?;
    Some(
        text.lines()
            .map(str::trim)
            .filter(|line| !line.is_empty() && !line.starts_with('#'))
            .map(str::to_string)
            .collect(),
    )
}

pub(super) fn save_menu_folds(out: &Path, ui: &State, folds: &[MenuFold]) -> Result<(), String> {
    let names = folds
        .iter()
        .filter(|fold| ui.section_collapsed(fold.id))
        .map(|fold| fold.key.clone())
        .collect::<Vec<_>>();
    write_fold_names(out, &names)
}

pub(super) fn write_fold_names(out: &Path, names: &[String]) -> Result<(), String> {
    let path = menu_fold_path(out);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|err| err.to_string())?;
    }
    let mut body = String::from("# collapsed menu sections\n");
    for name in names {
        body.push_str(name);
        body.push('\n');
    }
    std::fs::write(path, body).map_err(|err| err.to_string())
}

pub(super) fn load_menu_tab(out: &Path) -> Option<String> {
    let text = std::fs::read_to_string(menu_tab_path(out)).ok()?;
    text.lines()
        .map(str::trim)
        .find(|line| !line.is_empty() && !line.starts_with('#'))
        .map(str::to_string)
}

pub(super) fn save_menu_tab(out: &Path, name: &str) -> Result<(), String> {
    let path = menu_tab_path(out);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|err| err.to_string())?;
    }
    std::fs::write(path, format!("# selected menu tab\n{name}\n")).map_err(|err| err.to_string())
}
