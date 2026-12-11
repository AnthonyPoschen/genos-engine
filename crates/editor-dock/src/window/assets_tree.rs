//! The Assets panel's folder tree and its fuzzy search. Pure functions of the
//! scanned list, the kind filter, the search text and the open folders, so a
//! test and the MCP reply see the same rows the panel paints.

use std::collections::{BTreeMap, BTreeSet};

use genos_assets::{Asset, Kind};

/// One painted line of the tree: a folder or an asset.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct TreeRow {
    /// Folders above this row. Zero is a top folder.
    pub depth: usize,
    /// What the row shows: a file name, or a folder name (`a/b` when a folder
    /// holds only one folder and no assets).
    pub label: String,
    /// The asset path, or the folder path from the project root.
    pub key: String,
    /// `None` for a folder.
    pub kind: Option<Kind>,
    /// A folder's assets that pass the kind filter and the search, at any depth.
    pub count: usize,
    /// A folder shows its rows. Always true for a file.
    pub open: bool,
    /// The search score. Zero with no search.
    pub score: i32,
}

impl TreeRow {
    pub(crate) const fn folder(&self) -> bool {
        self.kind.is_none()
    }
}

/// The rows the panel paints, and how many assets matched.
pub(crate) struct Tree {
    pub rows: Vec<TreeRow>,
    pub matches: usize,
}

#[derive(Default)]
struct Node {
    folders: BTreeMap<String, Node>,
    files: Vec<(String, String, Kind, i32)>,
    count: usize,
    best: i32,
}

/// Build the rows. With no search, `open` lists the open folders, folders
/// come first and names are in order. With a search, only folders that hold a
/// hit are shown, `open` lists the ones closed by hand (the rest are open),
/// and siblings are ranked by score.
pub(crate) fn build(entries: &[Asset], filter: Option<Kind>, query: &str, open: &BTreeSet<String>) -> Tree {
    build_with(entries, filter, query, open, &BTreeMap::new())
}

/// [`build`], where `hits` adds assets the catalogue search found (by
/// description, tags or a synonym) with their score, beside the fuzzy path match.
pub(crate) fn build_with(entries: &[Asset], filter: Option<Kind>, query: &str, open: &BTreeSet<String>, hits: &BTreeMap<String, i32>) -> Tree {
    let query = query.trim().to_ascii_lowercase();
    let searching = !query.is_empty();
    let mut root = Node::default();
    let mut matches = 0usize;
    for asset in entries.iter().filter(|asset| filter.is_none_or(|kind| asset.kind == kind)) {
        let score = if searching {
            match (fuzzy(&query, &asset.path), hits.get(&asset.path)) {
                (Some(a), Some(b)) => a.max(*b),
                (Some(score), None) | (None, Some(&score)) => score,
                (None, None) => continue,
            }
        } else {
            0
        };
        matches += 1;
        let mut parts: Vec<&str> = asset.path.split('/').filter(|part| !part.is_empty()).collect();
        let name = parts.pop().unwrap_or(asset.path.as_str()).to_owned();
        let mut node = &mut root;
        node.count += 1;
        node.best = node.best.max(score);
        for part in parts {
            node = node.folders.entry(part.to_owned()).or_insert_with(|| Node { best: i32::MIN, ..Node::default() });
            node.count += 1;
            node.best = node.best.max(score);
        }
        node.files.push((name, asset.path.clone(), asset.kind, score));
    }
    let mut rows = Vec::new();
    flatten(&root, "", 0, searching, open, &mut rows);
    Tree { rows, matches }
}

enum Child<'a> {
    Folder(&'a str, &'a Node),
    File(&'a (String, String, Kind, i32)),
}

impl Child<'_> {
    fn score(&self) -> i32 {
        match self {
            Child::Folder(_, node) => node.best,
            Child::File(file) => file.3,
        }
    }

    fn name(&self) -> &str {
        match self {
            Child::Folder(name, _) => name,
            Child::File(file) => &file.0,
        }
    }
}

fn flatten(node: &Node, prefix: &str, depth: usize, searching: bool, open: &BTreeSet<String>, rows: &mut Vec<TreeRow>) {
    let mut children: Vec<Child<'_>> = node.folders.iter().map(|(name, child)| Child::Folder(name, child)).collect();
    children.extend(node.files.iter().map(Child::File));
    if searching {
        children.sort_by(|a, b| b.score().cmp(&a.score()).then_with(|| a.name().cmp(b.name())));
    } else {
        children.sort_by(|a, b| {
            let folder = |child: &Child<'_>| matches!(child, Child::File(_));
            folder(a).cmp(&folder(b)).then_with(|| a.name().cmp(b.name()))
        });
    }
    for child in children {
        match child {
            Child::Folder(name, mut folder) => {
                let mut label = name.to_owned();
                let mut key = join(prefix, name);
                // A folder that holds only one folder shows as one row.
                while folder.files.is_empty() && folder.folders.len() == 1 {
                    let Some((next, inner)) = folder.folders.iter().next() else { break };
                    label = format!("{label}/{next}");
                    key = join(&key, next);
                    folder = inner;
                }
                let shown = searching != open.contains(&key);
                rows.push(TreeRow { depth, label, key: key.clone(), kind: None, count: folder.count, open: shown, score: if searching { folder.best } else { 0 } });
                if shown {
                    flatten(folder, &key, depth + 1, searching, open, rows);
                }
            }
            Child::File((name, path, kind, score)) => {
                rows.push(TreeRow { depth, label: name.clone(), key: path.clone(), kind: Some(*kind), count: 1, open: true, score: *score });
            }
        }
    }
}

fn join(prefix: &str, name: &str) -> String {
    if prefix.is_empty() {
        name.to_owned()
    } else {
        format!("{prefix}/{name}")
    }
}

/// Every folder key above `path`, outermost first, as `build` keys them
/// before compaction. Opening all of them shows the path's row.
pub(crate) fn parents(path: &str) -> Vec<String> {
    let parts: Vec<&str> = path.split('/').collect();
    (1..parts.len()).map(|n| parts[..n].join("/")).collect()
}

/// A match earns this, and more at a word start, after the last match, or in
/// the file name. Each skipped character costs one.
const HIT: i32 = 16;
const WORD_START: i32 = 24;
const RUN: i32 = 40;
const IN_NAME: i32 = 8;
/// The whole search inside the file name.
const NAME_HOLDS: i32 = 64;
/// No match at this place yet.
const NONE: i32 = i32::MIN / 4;

/// Score `query` (lower case) as a subsequence of `path`. `None` when a
/// character of the query is not in the path in order. Spaces in the query
/// are ignored. Higher is better: word starts, runs, and hits in the file
/// name score more; gaps and long paths score less.
pub(crate) fn fuzzy(query: &str, path: &str) -> Option<i32> {
    let needle: Vec<u8> = query.bytes().filter(|b| *b != b' ').map(|b| b.to_ascii_lowercase()).collect();
    if needle.is_empty() {
        return Some(0);
    }
    let hay: Vec<u8> = path.bytes().map(|b| b.to_ascii_lowercase()).collect();
    let name_at = path.rfind('/').map_or(0, |at| at + 1);
    let gain = |j: usize| -> i32 {
        let start = j == 0 || matches!(hay[j - 1], b'/' | b'_' | b'-' | b'.' | b' ');
        HIT + if start { WORD_START } else { 0 } + if j >= name_at { IN_NAME } else { 0 }
    };
    // best[j]: the best score with the current query character at path index j.
    let mut best: Vec<i32> = hay.iter().enumerate().map(|(j, b)| if *b == needle[0] { gain(j) - signed(j) / 4 } else { NONE }).collect();
    for &ch in &needle[1..] {
        let mut next = vec![NONE; hay.len()];
        // Running best of best[k] + k over k < j - 1, for the gap cost (j - k - 1).
        let mut far = NONE;
        for j in 1..hay.len() {
            if j >= 2 && best[j - 2] > NONE {
                far = far.max(best[j - 2] + signed(j - 2));
            }
            if hay[j] != ch {
                continue;
            }
            let run = if best[j - 1] > NONE { best[j - 1] + RUN } else { NONE };
            let gap = if far > NONE { far - signed(j - 1) } else { NONE };
            let from = run.max(gap);
            if from > NONE {
                next[j] = from + gain(j);
            }
        }
        best = next;
    }
    let top = best.into_iter().max().filter(|score| *score > NONE)?;
    let holds = hay[name_at..].windows(needle.len()).any(|w| w == needle.as_slice());
    Some(top + if holds { NAME_HOLDS } else { 0 } - signed(hay.len()) / 8)
}

fn signed(n: usize) -> i32 {
    i32::try_from(n).unwrap_or(i32::MAX / 2)
}

/// `path` on two lines of at most `max` characters: the first ends after the
/// last `/` that fits, and the second is the rest, cut in the middle if it
/// is still too long.
pub(crate) fn two_lines(path: &str, max: usize) -> (String, String) {
    if path.chars().count() <= max {
        return (path.to_owned(), String::new());
    }
    let head: String = path.chars().take(max).collect();
    let cut = head.rfind('/').map_or(head.len(), |at| at + 1);
    (path[..cut].to_owned(), ellipsize(&path[cut..], max))
}

/// `label` cut in the middle with `..` so it is at most `max` characters.
pub(crate) fn ellipsize(label: &str, max: usize) -> String {
    let count = label.chars().count();
    if count <= max {
        return label.to_owned();
    }
    if max <= 2 {
        return label.chars().take(max).collect();
    }
    let keep = max - 2;
    let tail = keep / 2;
    let head = keep - tail;
    let start: String = label.chars().take(head).collect();
    let end: String = label.chars().skip(count - tail).collect();
    format!("{start}..{end}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asset(path: &str, kind: Kind) -> Asset {
        Asset { path: path.to_owned(), kind, bytes: 1 }
    }

    fn library() -> Vec<Asset> {
        vec![
            asset("assets/meshes/m4/body.gmesh", Kind::Mesh),
            asset("assets/meshes/m4/body_albedo.png", Kind::Texture),
            asset("assets/meshes/soldier/soldier.gmesh", Kind::Mesh),
            asset("assets/meshes/soldier/helmet.png", Kind::Texture),
            asset("assets/meshes/pistol.json", Kind::Mesh),
            asset("assets/source/soldier/CREDITS.md", Kind::Source),
            asset("debug/scenes/room.scene", Kind::Scene),
        ]
    }

    fn lines(tree: &Tree) -> Vec<String> {
        tree.rows.iter().map(|row| format!("{}{}{} {}", "  ".repeat(row.depth), if row.folder() { if row.open { "v " } else { "> " } } else { "" }, row.label, row.count)).collect()
    }

    #[test]
    fn closed_folders_show_one_row_each_with_their_counts() {
        let tree = build(&library(), None, "", &BTreeSet::new());
        assert_eq!(lines(&tree), ["> assets 6", "> debug/scenes 1"]);
        assert_eq!(tree.matches, 7);
    }

    #[test]
    fn opening_a_folder_shows_folders_first_then_files_and_closing_hides_them_again() {
        let mut open: BTreeSet<String> = ["assets", "assets/meshes"].into_iter().map(String::from).collect();
        let tree = build(&library(), None, "", &open);
        assert_eq!(
            lines(&tree),
            ["v assets 6", "  v meshes 5", "    > m4 2", "    > soldier 2", "    pistol.json 1", "  > source/soldier 1", "> debug/scenes 1"]
        );
        open.remove("assets/meshes");
        let tree = build(&library(), None, "", &open);
        assert_eq!(lines(&tree), ["v assets 6", "  > meshes 5", "  > source/soldier 1", "> debug/scenes 1"]);
    }

    #[test]
    fn a_search_opens_every_folder_with_a_hit_and_ranks_the_name_match_first() {
        let tree = build(&library(), None, "soldier", &BTreeSet::new());
        assert_eq!(tree.matches, 3);
        assert_eq!(
            lines(&tree),
            ["v assets 3", "  v meshes/soldier 2", "    soldier.gmesh 1", "    helmet.png 1", "  v source/soldier 1", "    CREDITS.md 1"]
        );
        let closed: BTreeSet<String> = ["assets/meshes/soldier".to_owned()].into();
        let tree = build(&library(), None, "soldier", &closed);
        assert_eq!(lines(&tree), ["v assets 3", "  > meshes/soldier 2", "  v source/soldier 1", "    CREDITS.md 1"]);
    }

    #[test]
    fn the_kind_filter_and_the_search_both_narrow_the_rows() {
        let tree = build(&library(), Some(Kind::Mesh), "m4", &BTreeSet::new());
        assert_eq!(lines(&tree), ["v assets/meshes/m4 1", "  body.gmesh 1"]);
        let tree = build(&library(), Some(Kind::Scene), "m4", &BTreeSet::new());
        assert_eq!(tree.rows, []);
        assert_eq!(tree.matches, 0);
    }

    #[test]
    fn fuzzy_ranks_word_starts_and_runs_over_scattered_letters() {
        let tight = fuzzy("sold", "assets/meshes/soldier/soldier.gmesh").unwrap_or(i32::MIN);
        let scattered = fuzzy("sold", "assets/source/old_dummy.gmesh").unwrap_or(i32::MIN);
        assert!(tight > scattered, "{tight} vs {scattered}");
        let name = fuzzy("body", "assets/meshes/m4/body.gmesh").unwrap_or(i32::MIN);
        let deep = fuzzy("body", "assets/b/o/d/y/m4.gmesh").unwrap_or(i32::MIN);
        assert!(name > deep, "{name} vs {deep}");
        let run = fuzzy("m4", "assets/meshes/m4/optic.json").unwrap_or(i32::MIN);
        let apart = fuzzy("m4", "assets/meshes/mag/mag_40.json").unwrap_or(i32::MIN);
        assert!(run > apart, "{run} vs {apart}");
        assert_eq!(fuzzy("xyz", "assets/meshes/m4/body.gmesh"), None);
        assert_eq!(fuzzy("m 4", "assets/meshes/m4/body.gmesh"), fuzzy("m4", "assets/meshes/m4/body.gmesh"));
    }

    #[test]
    fn a_long_name_keeps_its_start_and_its_extension() {
        assert_eq!(ellipsize("soldier_v2_body_lod0_baked.gmesh", 16), "soldier..d.gmesh");
        assert_eq!(ellipsize("short.png", 16), "short.png");
        let (first, second) = two_lines("assets/meshes/m4/foregrip_angled_albedo.png", 30);
        assert_eq!((first.as_str(), second.as_str()), ("assets/meshes/m4/", "foregrip_angled_albedo.png"));
    }
}
