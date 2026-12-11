//! The project's reference graph: each asset's key, the references it holds,
//! and the references that point at it (ADR 0047).
//!
//! [`Index::build`] reads every listed asset through its kind's reference
//! function. [`Index::resolve`] follows one reference: the path first, then
//! the key. [`Index::uses`] and [`Index::used_by`] walk the graph in either
//! direction. [`Index::check`] lists what is wrong. A large document is parsed
//! once per process while its size and modified time stay the same.

use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::SystemTime;

use crate::anim::{self, ResolvedAction, Source};
use crate::extract::{self, Extracted, Facts, MeshFacts};
use crate::key::{self, Key};
use crate::registry::{self, Entry, Registry};
use crate::reference::AssetRef;
use crate::{holds_own_key, Asset, Kind, Library};

/// A clip key may pass its bone's limit by this much (degrees: the Euler round trip).
const LIMIT_SLACK_DEG: f32 = 0.05;

/// How bad a finding is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Severity {
    /// The asset cannot be used as written. The lint fails on it.
    Error,
    /// The asset works, through a fallback a person should look at.
    Warning,
    /// Information only.
    Note,
}

impl Severity {
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Severity::Error => "error",
            Severity::Warning => "warning",
            Severity::Note => "note",
        }
    }
}

/// One thing a check found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Finding {
    pub code: &'static str,
    pub severity: Severity,
    /// The asset the finding is about.
    pub asset: String,
    /// The field in that asset, when the finding is about one reference.
    pub field: Option<String>,
    pub message: String,
}

/// How a reference found its target (the rows of ADR 0047 decision 5).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Resolution {
    /// The file at the path holds the reference's key.
    Same,
    /// A file is at the path, and the reference or the file has no key.
    NoKey,
    /// A file is at the path, and it holds a different key. `key_at` is where the key is now.
    KeyMismatch { key_at: Option<String> },
    /// No file at the path; the key found the asset at the resolved path.
    Moved,
    /// No file at the path; two or more assets hold the key.
    Ambiguous(Vec<String>),
    /// No file at the path, and the key finds nothing.
    Missing,
}

impl Resolution {
    /// The finding code of this row, or `ok`.
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Resolution::Same => "ok",
            Resolution::NoKey => "ref_no_key",
            Resolution::KeyMismatch { .. } => "ref_key_mismatch",
            Resolution::Moved => "ref_moved",
            Resolution::Ambiguous(_) => "ref_key_ambiguous",
            Resolution::Missing => "ref_missing",
        }
    }
}

/// One reference, followed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Link {
    /// The asset that holds the reference.
    pub from: String,
    pub field: String,
    /// The reference as written.
    pub target: AssetRef,
    /// Where it leads, when it leads anywhere.
    pub resolved: Option<String>,
    pub resolution: Resolution,
    pub weak: bool,
    /// The kinds the field takes; empty takes any file.
    pub expects: Vec<Kind>,
    /// Steps from the asset a walk started at; 1 is a direct reference.
    pub depth: usize,
}

/// One indexed asset.
#[derive(Clone, Debug)]
struct Node {
    asset: Asset,
    extracted: Extracted,
}

/// A cached extraction: the file's size and modified time.
type Stamp = (u64, Option<SystemTime>);

static CACHE: Mutex<Option<HashMap<PathBuf, (Stamp, Extracted)>>> = Mutex::new(None);

fn stamp(file: &Path) -> Option<Stamp> {
    let meta = file.metadata().ok()?;
    Some((meta.len(), meta.modified().ok()))
}

/// Whether the kind's references depend only on its own bytes (not on the
/// list of known paths), so a cached read stays right.
fn cacheable(kind: Kind) -> bool {
    matches!(kind, Kind::Mesh | Kind::Model | Kind::Skeleton | Kind::ClipSet | Kind::Animator | Kind::MaterialRecipe | Kind::Weapon | Kind::Manifest)
}

fn extract_cached(root: &Path, asset: &Asset, known: &BTreeSet<String>) -> Extracted {
    let file = root.join(&asset.path);
    if !cacheable(asset.kind) || !file.is_file() {
        return extract::extract(root, asset, known);
    }
    let Some(now) = stamp(&file) else {
        return extract::extract(root, asset, known);
    };
    let mut cache = CACHE.lock().unwrap_or_else(PoisonError::into_inner);
    let map = cache.get_or_insert_with(HashMap::new);
    if let Some((then, found)) = map.get(&file) {
        if *then == now {
            return found.clone();
        }
    }
    let found = extract::extract(root, asset, known);
    map.insert(file, (now, found.clone()));
    found
}

/// The project's reference graph.
#[derive(Clone, Debug)]
pub struct Index {
    root: PathBuf,
    nodes: BTreeMap<String, Node>,
    by_key: BTreeMap<Key, Vec<String>>,
    links: Vec<Link>,
    incoming: BTreeMap<String, Vec<usize>>,
    outgoing: BTreeMap<String, Vec<usize>>,
    registry: Registry,
    /// Why the registry file could not be read.
    registry_error: Option<String>,
    /// Registry lines whose file is gone, found again at a new path: old path to new.
    moved_lines: BTreeMap<String, String>,
    /// Registry lines whose file is gone and that nothing matched.
    lost: Vec<Entry>,
    /// Registered-folder assets with no registry line.
    unregistered: Vec<String>,
}

impl Index {
    /// Index the project at `root`.
    #[must_use]
    pub fn build(root: &Path) -> Index {
        Index::from_library(&Library::scan(root))
    }

    /// Index the assets `library` listed.
    #[must_use]
    pub fn from_library(library: &Library) -> Index {
        let root = library.root.clone();
        let known: BTreeSet<String> = library.assets().iter().map(|a| a.path.clone()).collect();
        let mut index = Index {
            nodes: BTreeMap::new(),
            by_key: BTreeMap::new(),
            links: Vec::new(),
            incoming: BTreeMap::new(),
            outgoing: BTreeMap::new(),
            registry: Registry::default(),
            registry_error: None,
            moved_lines: BTreeMap::new(),
            lost: Vec::new(),
            unregistered: Vec::new(),
            root,
        };
        match Registry::load(&index.root) {
            Ok(registry) => index.registry = registry,
            Err(err) => index.registry_error = Some(err),
        }
        for asset in library.assets() {
            let extracted = extract_cached(&index.root, asset, &known);
            if let Some(key) = &extracted.key {
                index.by_key.entry(key.clone()).or_default().push(asset.path.clone());
            }
            index.nodes.insert(asset.path.clone(), Node { asset: asset.clone(), extracted });
        }
        index.read_registry();
        let mut links = Vec::new();
        for (path, node) in &index.nodes {
            for edge in &node.extracted.edges {
                let (resolved, resolution) = index.resolve(&edge.target);
                links.push(Link { from: path.clone(), field: edge.field.clone(), target: edge.target.clone(), resolved, resolution, weak: edge.weak, expects: edge.expects.clone(), depth: 1 });
            }
        }
        for (i, link) in links.iter().enumerate() {
            index.outgoing.entry(link.from.clone()).or_default().push(i);
            if let Some(to) = &link.resolved {
                index.incoming.entry(to.clone()).or_default().push(i);
            }
        }
        index.links = links;
        index
    }

    /// Add the registry's keys, and find each line whose file is gone: by the
    /// key a document holds, then by content hash among the unregistered assets.
    fn read_registry(&mut self) {
        let mut gone = Vec::new();
        for entry in self.registry.entries() {
            if self.exists(&entry.path) {
                let doc_key = self.nodes.get(&entry.path).and_then(|n| n.extracted.key.as_ref());
                if doc_key.is_none() {
                    self.by_key.entry(entry.key.clone()).or_default().push(entry.path.clone());
                }
            } else {
                gone.push(entry.clone());
            }
        }
        let mut unregistered: Vec<String> = self.nodes.keys().filter(|p| registry::registered(p) && self.registry.by_path(p).is_none()).cloned().collect();
        let mut hashes: BTreeMap<String, String> = BTreeMap::new();
        for entry in gone {
            let by_key = unregistered.iter().find(|p| self.nodes.get(*p).and_then(|n| n.extracted.key.as_ref()) == Some(&entry.key)).cloned();
            let found = by_key.or_else(|| {
                for p in &unregistered {
                    if !hashes.contains_key(p) {
                        let hash = registry::content_hash(&self.root.join(p)).map_or_else(|_| String::new(), |(h, _)| h);
                        hashes.insert(p.clone(), hash);
                    }
                }
                let same: Vec<&String> = unregistered.iter().filter(|p| hashes.get(*p) == Some(&entry.sha256)).collect();
                match same.as_slice() {
                    [one] => Some((*one).clone()),
                    _ => None,
                }
            });
            match found {
                Some(to) => {
                    let holders = self.by_key.entry(entry.key.clone()).or_default();
                    if !holders.contains(&to) {
                        holders.push(to.clone());
                    }
                    unregistered.retain(|p| p != &to);
                    self.moved_lines.insert(entry.path.clone(), to);
                }
                None => self.lost.push(entry),
            }
        }
        self.unregistered = unregistered;
    }

    #[must_use]
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// The project's registry as read.
    #[must_use]
    pub fn registry(&self) -> &Registry {
        &self.registry
    }

    /// The kind of an indexed asset.
    #[must_use]
    pub fn kind(&self, path: &str) -> Option<Kind> {
        self.nodes.get(path).map(|n| n.asset.kind)
    }

    /// The key of an asset: the one its document holds, or its registry line's.
    #[must_use]
    pub fn key(&self, path: &str) -> Option<&Key> {
        self.nodes.get(path).and_then(|n| n.extracted.key.as_ref()).or_else(|| self.registry.by_path(path).map(|e| &e.key))
    }

    /// The indexed assets that hold `key`.
    #[must_use]
    pub fn paths_with_key(&self, key: &Key) -> &[String] {
        self.by_key.get(key).map_or(&[], Vec::as_slice)
    }

    fn exists(&self, path: &str) -> bool {
        self.nodes.contains_key(path) || self.root.join(path).exists()
    }

    /// Follow one reference: the path is primary, and the key is the fallback
    /// when the path finds no file.
    #[must_use]
    pub fn resolve(&self, reference: &AssetRef) -> (Option<String>, Resolution) {
        if self.exists(&reference.path) {
            let held = self.key(&reference.path);
            let resolution = match (&reference.key, held) {
                (Some(wanted), Some(held)) if wanted == held => Resolution::Same,
                (Some(wanted), Some(_)) => Resolution::KeyMismatch { key_at: match self.paths_with_key(wanted) {
                    [one] => Some(one.clone()),
                    _ => None,
                } },
                (Some(_), None) | (None, Some(_) | None) => Resolution::NoKey,
            };
            return (Some(reference.path.clone()), resolution);
        }
        let Some(wanted) = &reference.key else {
            return (None, Resolution::Missing);
        };
        match self.paths_with_key(wanted) {
            [] => (None, Resolution::Missing),
            [one] => (Some(one.clone()), Resolution::Moved),
            many => (None, Resolution::Ambiguous(many.to_vec())),
        }
    }

    /// Every indexed asset, by path.
    pub fn assets(&self) -> impl Iterator<Item = &Asset> {
        self.nodes.values().map(|n| &n.asset)
    }

    /// What the index read inside the asset at `path`.
    pub(crate) fn facts_at(&self, path: &str) -> Option<&Facts> {
        self.nodes.get(path).map(|n| &n.extracted.facts)
    }

    /// The direct, strong references held by the asset at `path`.
    pub(crate) fn links_from(&self, path: &str) -> impl Iterator<Item = &Link> {
        self.outgoing.get(path).map_or(&[][..], Vec::as_slice).iter().map(|&i| &self.links[i]).filter(|l| !l.weak)
    }

    /// The direct, strong references that lead to `path`.
    pub(crate) fn links_to(&self, path: &str) -> impl Iterator<Item = &Link> {
        self.incoming.get(path).map_or(&[][..], Vec::as_slice).iter().map(|&i| &self.links[i]).filter(|l| !l.weak)
    }

    fn known(&self, path: &str) -> Result<(), String> {
        if self.exists(path) {
            Ok(())
        } else {
            Err(format!("no asset {path}: give a path from the project root, as editor_asset_list lists it"))
        }
    }

    /// What `path` refers to, out to `depth` steps (at least 1). Weak
    /// references (paths in script strings) only when `weak`.
    ///
    /// # Errors
    /// There is no asset at `path`.
    pub fn uses(&self, path: &str, depth: usize, weak: bool) -> Result<Vec<Link>, String> {
        self.known(path)?;
        Ok(self.walk(path, depth, weak, |at| self.outgoing.get(at), |link| link.resolved.as_deref()))
    }

    /// What refers to `path`, out to `depth` steps (at least 1).
    ///
    /// # Errors
    /// There is no asset at `path`.
    pub fn used_by(&self, path: &str, depth: usize, weak: bool) -> Result<Vec<Link>, String> {
        self.known(path)?;
        Ok(self.walk(path, depth, weak, |at| self.incoming.get(at), |link| Some(link.from.as_str())))
    }

    fn walk<'a>(&'a self, start: &str, depth: usize, weak: bool, next: impl Fn(&str) -> Option<&'a Vec<usize>>, far: impl Fn(&'a Link) -> Option<&'a str>) -> Vec<Link> {
        let mut out = Vec::new();
        let mut seen: BTreeSet<String> = BTreeSet::from([start.to_owned()]);
        let mut queue = VecDeque::from([(start.to_owned(), 1_usize)]);
        while let Some((at, step)) = queue.pop_front() {
            for &i in next(&at).map_or(&[][..], Vec::as_slice) {
                let link = &self.links[i];
                if link.weak && !weak {
                    continue;
                }
                out.push(Link { depth: step, ..link.clone() });
                if let Some(other) = far(link) {
                    if step < depth.max(1) && seen.insert(other.to_owned()) {
                        queue.push_back((other.to_owned(), step + 1));
                    }
                }
            }
        }
        out
    }

    /// Every asset `path` reaches, by any number of strong references.
    ///
    /// # Errors
    /// There is no asset at `path`.
    pub fn reach(&self, path: &str) -> Result<BTreeSet<String>, String> {
        Ok(self.uses(path, usize::MAX, false)?.into_iter().filter_map(|l| l.resolved).collect())
    }

    /// The findings for one asset, or for the project when `path` is `None`.
    ///
    /// # Errors
    /// There is no asset at `path`.
    pub fn check(&self, path: Option<&str>) -> Result<Vec<Finding>, String> {
        if let Some(p) = path {
            self.known(p)?;
        }
        let wanted = |asset: &str| path.is_none_or(|p| p == asset);
        let mut out = Vec::new();
        for (asset, node) in self.nodes.iter().filter(|(p, _)| wanted(p)) {
            for err in &node.extracted.errors {
                out.push(finding("asset_unreadable", Severity::Error, asset, None, err.clone()));
            }
            if node.extracted.pointer {
                out.push(finding("asset_not_pulled", Severity::Note, asset, None, "a Git LFS pointer: its references are not read until git lfs pull fetches the bytes".into()));
            }
        }
        for link in self.links.iter().filter(|l| !l.weak && wanted(&l.from)) {
            out.extend(self.link_findings(link));
        }
        for (key, paths) in &self.by_key {
            if paths.len() > 1 && paths.iter().any(|p| wanted(p)) {
                for p in paths.iter().filter(|p| wanted(p)) {
                    out.push(finding("key_duplicate", Severity::Error, p, None, format!("key {key} is also held by {}; genos-assets check --fix gives a new key to each copy no reference names by path", paths.iter().filter(|q| q != &p).cloned().collect::<Vec<_>>().join(", "))));
                }
            }
        }
        if let Some(err) = &self.registry_error {
            out.push(finding("registry_unreadable", Severity::Error, registry::FILE, None, err.clone()));
        }
        for (old, new) in self.moved_lines.iter().filter(|(_, n)| wanted(n)) {
            out.push(finding("registry_moved", Severity::Warning, new, None, format!("the registry has this asset at {old}; genos-assets sync records the move")));
        }
        for entry in self.lost.iter().filter(|e| wanted(&e.path)) {
            out.push(finding(
                "asset_lost",
                Severity::Warning,
                &entry.path,
                None,
                format!(
                    "gone, and no asset holds key {} or has its content (sha256 {}, {} bytes, last changed {}); find where it went with git log --oneline --name-status -M -- {}, then move it back or run genos-assets sync once it is in place; genos-assets forget {} drops the line",
                    entry.key,
                    &entry.sha256[..entry.sha256.len().min(12)],
                    entry.bytes,
                    entry.updated,
                    entry.path,
                    entry.key
                ),
            ));
        }
        for asset in self.unregistered.iter().filter(|p| wanted(p)) {
            out.push(finding("asset_unregistered", Severity::Note, asset, None, "no registry line; genos-assets sync gives it a key".into()));
        }
        out.extend(self.cycles().into_iter().filter(|f| wanted(&f.asset)));
        out.extend(crate::Catalogue::build(self).findings().into_iter().filter(|f| wanted(&f.asset)));
        for (asset, node) in self.nodes.iter().filter(|(p, _)| wanted(p)) {
            self.facts_findings(asset, &node.extracted.facts, &mut out);
            let used = self.incoming.get(asset).is_some_and(|links| links.iter().any(|&i| !self.links[i].weak));
            if !used && !matches!(node.asset.kind, Kind::Scene | Kind::Script | Kind::Manifest) {
                out.push(finding("asset_unused", Severity::Note, asset, None, "no asset refers to this one".into()));
            }
        }
        out.sort_by(|a, b| (a.severity, &a.asset, &a.field, a.code).cmp(&(b.severity, &b.asset, &b.field, b.code)));
        Ok(out)
    }

    fn link_findings(&self, link: &Link) -> Vec<Finding> {
        let field = Some(link.field.clone());
        let mut out = Vec::new();
        let target = &link.target.path;
        match &link.resolution {
            Resolution::Same => {}
            Resolution::NoKey => out.push(finding("ref_no_key", Severity::Note, &link.from, field.clone(), format!("{target} is found by path only; with a key it is found after a move"))),
            Resolution::KeyMismatch { key_at } => out.push(finding(
                "ref_key_mismatch",
                Severity::Warning,
                &link.from,
                field.clone(),
                match key_at {
                    Some(at) => format!("the file at {target} holds another key; the key named here is now held by {at}"),
                    None => format!("the file at {target} holds another key; the path wins"),
                },
            )),
            Resolution::Moved => out.push(finding("ref_moved", Severity::Warning, &link.from, field.clone(), format!("{target} is gone; the key found it at {}; the next save, or genos-assets check --fix, writes the new path", link.resolved.as_deref().unwrap_or("?")))),
            Resolution::Ambiguous(at) => out.push(finding("ref_key_ambiguous", Severity::Error, &link.from, field.clone(), format!("{target} is gone and its key is held by {}", at.join(", ")))),
            Resolution::Missing => {
                let lost = link.target.key.as_ref().and_then(|k| self.lost.iter().find(|e| &e.key == k));
                let why = match lost {
                    Some(entry) => format!("{target} is gone and nothing matched its key or content; the registry last saw it at {} (see asset_lost)", entry.path),
                    None => format!("{target} is gone and no asset holds its key"),
                };
                out.push(finding("ref_missing", Severity::Error, &link.from, field.clone(), why));
            }
        }
        if let Some(to) = &link.resolved {
            if !link.expects.is_empty() {
                let kind = self.kind(to);
                if !kind.is_some_and(|k| link.expects.contains(&k)) {
                    let wanted: Vec<&str> = link.expects.iter().map(|k| k.name()).collect();
                    out.push(finding("ref_wrong_kind", Severity::Error, &link.from, field, format!("{to} is a {}; this field takes a {}", kind.map_or("file that is not a listed asset", Kind::name), wanted.join(" or "))));
                }
            }
        }
        out
    }

    /// A strong reference that leads back to where it started.
    fn cycles(&self) -> Vec<Finding> {
        let mut out = Vec::new();
        let mut done: BTreeSet<&str> = BTreeSet::new();
        for start in self.nodes.keys() {
            let mut path: Vec<&str> = Vec::new();
            self.cycle_from(start, &mut path, &mut done, &mut out);
        }
        out
    }

    fn cycle_from<'a>(&'a self, at: &'a str, path: &mut Vec<&'a str>, done: &mut BTreeSet<&'a str>, out: &mut Vec<Finding>) {
        if done.contains(at) {
            return;
        }
        if let Some(from) = path.iter().position(|p| *p == at) {
            let mut ring: Vec<&str> = path[from..].to_vec();
            ring.push(at);
            out.push(finding("ref_cycle", Severity::Error, at, None, format!("references lead back here: {}", ring.join(" -> "))));
            return;
        }
        path.push(at);
        for &i in self.outgoing.get(at).map_or(&[][..], Vec::as_slice) {
            let link = &self.links[i];
            if let (false, Some(to)) = (link.weak, link.resolved.as_deref()) {
                self.cycle_from(to, path, done, out);
            }
        }
        path.pop();
        done.insert(at);
    }

    fn resolved_path(&self, reference: &AssetRef) -> Option<String> {
        self.resolve(reference).0
    }

    fn facts(&self, reference: &AssetRef) -> Option<&Facts> {
        self.resolved_path(reference).and_then(|p| self.nodes.get(&p)).map(|n| &n.extracted.facts)
    }

    fn skeleton_of(&self, reference: &AssetRef) -> Option<&anim::Skeleton> {
        if let Some(Facts::Skeleton(s)) = self.facts(reference) {
            Some(s)
        } else {
            None
        }
    }

    fn facts_findings(&self, asset: &str, facts: &Facts, out: &mut Vec<Finding>) {
        match facts {
            Facts::Mesh(mesh) => self.mesh_findings(asset, mesh, out),
            Facts::ClipSet(set) => {
                if let Some(skeleton) = self.skeleton_of(&set.skeleton) {
                    for clip in &set.clips {
                        for bone in clip.bones.iter().filter(|b| !skeleton.has_bone(b)) {
                            out.push(finding("bone_not_in_skeleton", Severity::Error, asset, Some(format!("clips[{}]", clip.name)), format!("bone {bone} is not on {}", set.skeleton.path)));
                        }
                        // A key past its bone's range of motion: the worst key of each bone.
                        let mut worst: std::collections::BTreeMap<&str, (f32, f64)> = std::collections::BTreeMap::new();
                        for (bone, time, euler) in &clip.turns {
                            if let Some(excess) = skeleton.key_excess(bone, *euler).filter(|e| *e > LIMIT_SLACK_DEG) {
                                let w = worst.entry(bone.as_str()).or_insert((0.0, 0.0));
                                if excess > w.0 {
                                    *w = (excess, *time);
                                }
                            }
                        }
                        for (bone, (excess, time)) in worst {
                            out.push(finding("clip_past_limit", Severity::Error, asset, Some(format!("clips[{}]", clip.name)), format!("bone {bone} is {excess:.1} degrees past its limit on {} at {time:.3} s", set.skeleton.path)));
                        }
                    }
                }
                let skeleton = self.resolved_path(&set.skeleton);
                self.variant_findings(asset, &set.actions, &set.clip_names(), skeleton.as_deref(), out);
            }
            Facts::Skeleton(_) | Facts::Weapon(_) | Facts::Manifest(_) | Facts::None => {}
        }
    }

    fn mesh_findings(&self, asset: &str, mesh: &MeshFacts, out: &mut Vec<Finding>) {
        let skeleton_path = mesh.skeleton.as_ref().and_then(|s| self.resolved_path(s));
        let mut sets: Vec<(String, &AssetRef)> = mesh.clip_sets.iter().enumerate().map(|(i, s)| (format!("clip_sets[{i}]"), s)).collect();
        for (at, problem) in &mesh.bad_anchors {
            out.push(finding("socket_anchor_unknown", Severity::Error, asset, Some(at.clone()), problem.clone()));
        }
        for slot in &mesh.slots {
            for option in &slot.options {
                sets.extend(option.clip_sets.iter().enumerate().map(|(i, s)| (format!("slots[{}].options[{}].clip_sets[{i}]", slot.name, option.name), s)));
                for region in option.hides.iter().filter(|r| !mesh.parts.contains(r)) {
                    out.push(finding("slot_hide_unknown", Severity::Error, asset, Some(format!("slots[{}].options[{}].hides", slot.name, option.name)), format!("{region} is not a part of this mesh; a region a slot option hides is a part")));
                }
                for (shape, _) in option.shapes.iter().filter(|(s, _)| !mesh.slot_shapes.contains(s)) {
                    out.push(finding("slot_shape_unknown", Severity::Error, asset, Some(format!("slots[{}].options[{}].shapes", slot.name, option.name)), format!("{shape} is not a slot shape of this mesh (a corrective shape with driver slots)")));
                }
            }
            if let Some(default) = &slot.default {
                if !slot.options.iter().any(|o| &o.name == default) {
                    out.push(finding("slot_default_unknown", Severity::Error, asset, Some(format!("slots[{}].default", slot.name)), format!("{default} is not an option of slot {}", slot.name)));
                }
            } else if !slot.optional && !slot.options.is_empty() {
                out.push(finding("slot_no_default", Severity::Error, asset, Some(format!("slots[{}].default", slot.name)), format!("slot {} is not optional and names no default option", slot.name)));
            }
        }
        if mesh.skeleton.is_none() && !sets.is_empty() {
            out.push(finding("clip_sets_no_skeleton", Severity::Error, asset, Some("skeleton".into()), "this mesh opts in to clip sets and names no skeleton".into()));
        }
        for (field, set) in sets {
            if let Some(Facts::ClipSet(c)) = self.facts(set) {
                let theirs = self.resolved_path(&c.skeleton);
                if skeleton_path.is_some() && theirs != skeleton_path {
                    out.push(finding("skeleton_mismatch", Severity::Error, asset, Some(field), format!("{} is for {}; this mesh uses {}", set.path, theirs.as_deref().unwrap_or("?"), skeleton_path.as_deref().unwrap_or("?"))));
                }
            }
        }
        // A weapon's rig bones (a `.weapon` that names this mesh) are the
        // weapon's own, not the skeleton's.
        let rig: BTreeSet<&str> = self
            .nodes
            .values()
            .filter_map(|n| if let Facts::Weapon(w) = &n.extracted.facts { Some(w) } else { None })
            .filter(|w| self.resolved_path(&w.mesh).as_deref() == Some(asset))
            .flat_map(|w| w.bones.iter().map(String::as_str))
            .collect();
        if let Some(skeleton) = mesh.skeleton.as_ref().and_then(|s| self.skeleton_of(s)) {
            for bone in mesh.bones.iter().filter(|b| !skeleton.has_bone(b) && !rig.contains(b.as_str())) {
                out.push(finding("bone_not_in_skeleton", Severity::Error, asset, Some("bones".into()), format!("bone {bone} is not on the skeleton")));
            }
        }
        self.variant_findings(asset, &mesh.actions, &mesh.clips, skeleton_path.as_deref(), out);
    }

    /// Each variant names a clip that exists: in this document (`local`), or
    /// in the clip set `from` names, which must be on the same skeleton.
    fn variant_findings(&self, asset: &str, actions: &[anim::Action], local: &[String], skeleton: Option<&str>, out: &mut Vec<Finding>) {
        for action in actions {
            for variant in &action.variants {
                let field = Some(format!("actions[{}].variants[{}].clip", action.name, variant.name));
                match &variant.clip {
                    anim::ClipSource::Local(clip) => {
                        if !local.contains(clip) {
                            out.push(finding("clip_unknown", Severity::Error, asset, field, format!("this document has no clip named {clip}")));
                        }
                    }
                    anim::ClipSource::External { from, clip } => {
                        if let Some(Facts::ClipSet(set)) = self.facts(from) {
                            if !set.clips.iter().any(|c| &c.name == clip) {
                                out.push(finding("clip_unknown", Severity::Error, asset, field.clone(), format!("{} has no clip named {clip}", from.path)));
                            }
                            let theirs = self.resolved_path(&set.skeleton);
                            if skeleton.is_some() && theirs.as_deref() != skeleton {
                                out.push(finding("skeleton_mismatch", Severity::Error, asset, field, format!("{} is for {}; this document is for {}", from.path, theirs.as_deref().unwrap_or("?"), skeleton.unwrap_or("?"))));
                            }
                        }
                    }
                }
            }
        }
    }

    /// What each slot option of mesh `path` does to the wearer when it is
    /// equipped: the regions it hides and the slot shapes it drives. Only
    /// options with one or the other; empty for any other asset.
    #[must_use]
    pub fn slot_effects(&self, path: &str) -> Vec<SlotEffect> {
        let Some(Facts::Mesh(mesh)) = self.nodes.get(path).map(|n| &n.extracted.facts) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for slot in &mesh.slots {
            for option in slot.options.iter().filter(|o| !o.hides.is_empty() || !o.shapes.is_empty()) {
                out.push(SlotEffect { slot: slot.name.clone(), option: option.name.clone(), hides: option.hides.clone(), shapes: option.shapes.clone() });
            }
        }
        out
    }

    /// The actions mesh `path` can play with the slot options `choices`
    /// (slot name to option name; a slot left out uses its default; `none`
    /// clears an optional slot). Each variant names its source.
    ///
    /// # Errors
    /// The asset is not a mesh document, or a choice names an unknown slot or option.
    pub fn actions(&self, path: &str, choices: &BTreeMap<String, String>) -> Result<MeshActions, String> {
        let node = self.nodes.get(path).ok_or_else(|| format!("no asset {path}"))?;
        let Facts::Mesh(mesh) = &node.extracted.facts else {
            return Err(format!("{path} is a {}; actions belong to a mesh document", node.asset.kind.name()));
        };
        if let Some(unknown) = choices.keys().find(|slot| !mesh.slots.iter().any(|s| &s.name == *slot)) {
            return Err(format!("{path} has no slot {unknown}"));
        }
        let set_actions = |reference: &AssetRef| if let Some(Facts::ClipSet(c)) = self.facts(reference) { anim::clip_layer(&c.clip_names(), &c.actions) } else { Vec::new() };
        let mut layers: Vec<(Source, Vec<anim::Action>)> = Vec::new();
        for set in &mesh.clip_sets {
            layers.push((Source::ClipSet(self.resolved_path(set).unwrap_or_else(|| set.path.clone())), set_actions(set)));
        }
        let mut slots: Vec<_> = mesh.slots.iter().collect();
        slots.sort_by(|a, b| (a.order, &a.name).cmp(&(b.order, &b.name)));
        let mut active = Vec::new();
        for slot in slots {
            let chosen = match choices.get(&slot.name).map(String::as_str) {
                Some("none") if slot.optional => None,
                Some("none") => return Err(format!("slot {} is not optional; choose one of its options", slot.name)),
                Some(option) => Some(option.to_owned()),
                None => slot.default.clone(),
            };
            if let Some(name) = &chosen {
                let option = slot.options.iter().find(|o| &o.name == name).ok_or_else(|| format!("{name} is not an option of slot {}; the options are {}", slot.name, slot.options.iter().map(|o| o.name.as_str()).collect::<Vec<_>>().join(", ")))?;
                for set in &option.clip_sets {
                    let clip_set = self.resolved_path(set).unwrap_or_else(|| set.path.clone());
                    layers.push((Source::SlotOption { slot: slot.name.clone(), option: name.clone(), clip_set }, set_actions(set)));
                }
            }
            active.push((slot.name.clone(), chosen));
        }
        layers.push((Source::Own, anim::clip_layer(&mesh.clips, &mesh.actions)));
        Ok(MeshActions { actions: anim::resolve(&layers), active })
    }

    /// Give `path` a key when it has none, or a new one when `fresh`. Returns the key it holds after.
    ///
    /// # Errors
    /// There is no asset at `path`, or the file cannot be written.
    pub fn ensure_key(&self, path: &str, fresh: bool) -> Result<Key, String> {
        let node = self.nodes.get(path).ok_or_else(|| format!("no asset {path}"))?;
        let file = self.root.join(path);
        if holds_own_key(node.asset.kind, &file) {
            if let (Some(key), false) = (&node.extracted.key, fresh) {
                return Ok(key.clone());
            }
            let key = Key::mint()?;
            let text = std::fs::read_to_string(&file).map_err(|err| format!("{path}: {err}"))?;
            std::fs::write(&file, key::set_json_key(&text, &key)?).map_err(|err| format!("{path}: {err}"))?;
            return Ok(key);
        }
        if !registry::registered(path) {
            return Err(format!("{path} is outside {}; only those folders are registered", registry::ROOTS.join(" and ")));
        }
        let mut lines = Registry::load(&self.root)?;
        let old = lines.by_path(path).cloned();
        if let (Some(entry), false) = (&old, fresh) {
            return Ok(entry.key.clone());
        }
        let (sha256, bytes) = registry::content_hash(&file)?;
        let now = registry::now();
        let key = Key::mint()?;
        let created = old.map_or_else(|| now.clone(), |e| e.created);
        lines.put(Entry { key: key.clone(), path: path.to_owned(), sha256, bytes, created, updated: now });
        lines.save(&self.root)?;
        Ok(key)
    }

    /// Bring the registry up to date with the registered assets and write it
    /// when it changed. With `prune`, a lost line no reference names is dropped.
    ///
    /// # Errors
    /// The registry cannot be read or written, or an asset cannot be hashed.
    pub fn sync(&self, prune: bool, now: &str) -> Result<Vec<registry::Change>, String> {
        let mut lines = Registry::load(&self.root)?;
        let mut live = Vec::new();
        for (path, node) in self.nodes.iter().filter(|(p, _)| registry::registered(p)) {
            let (sha256, bytes) = registry::content_hash(&self.root.join(path))?;
            live.push(registry::Live { path: path.clone(), doc_key: node.extracted.key.clone(), sha256, bytes });
        }
        let named = |entry: &Entry| self.links.iter().any(|l| l.target.path == entry.path || l.target.key.as_ref() == Some(&entry.key));
        let changes = registry::sync(&mut lines, &live, now, &|entry| prune && !named(entry))?;
        if !changes.iter().all(|c| matches!(c, registry::Change::Lost { .. })) || !self.root.join(registry::FILE).exists() {
            lines.save(&self.root)?;
        }
        Ok(changes)
    }

    /// Drop the registry line for a path or a key.
    ///
    /// # Errors
    /// No line has that path or key, or the registry cannot be written.
    pub fn forget(&self, path_or_key: &str) -> Result<Entry, String> {
        let mut lines = Registry::load(&self.root)?;
        let gone = lines.forget(path_or_key).ok_or_else(|| format!("no registry line for {path_or_key}"))?;
        lines.save(&self.root)?;
        Ok(gone)
    }

    /// Repair what can be repaired without a person: write the new path into
    /// each JSON referrer of a moved asset, give a new key to each copy of a
    /// duplicated document key that no reference names by path, then sync the
    /// registry. Returns one line per change.
    ///
    /// # Errors
    /// A file cannot be read or written.
    pub fn fix(&self, now: &str) -> Result<Vec<String>, String> {
        let mut changes = Vec::new();
        let mut moves: BTreeMap<&str, Vec<(&str, &str)>> = BTreeMap::new();
        for link in self.links.iter().filter(|l| l.resolution == Resolution::Moved) {
            if let Some(to) = &link.resolved {
                moves.entry(link.from.as_str()).or_default().push((link.target.path.as_str(), to.as_str()));
            }
        }
        for (from, pairs) in moves {
            let file = self.root.join(from);
            let mut text = std::fs::read_to_string(&file).map_err(|err| format!("{from}: {err}"))?;
            for (old, new) in pairs {
                text = text.replace(&format!("\"{old}\""), &format!("\"{new}\""));
                changes.push(format!("{from}: {old} -> {new}"));
            }
            std::fs::write(&file, text).map_err(|err| format!("{from}: {err}"))?;
        }
        for (key, paths) in self.by_key.iter().filter(|(_, p)| p.len() > 1) {
            let named = |p: &String| self.incoming.get(p).is_some_and(|links| links.iter().any(|&i| self.links[i].target.path == *p));
            let keeper = paths.iter().find(|p| named(p)).unwrap_or(&paths[0]);
            for p in paths.iter().filter(|p| *p != keeper && !named(p)) {
                let fresh = self.ensure_key(p, true)?;
                changes.push(format!("{p}: key {key} -> {fresh} (kept by {keeper})"));
            }
        }
        let after = Index::build(&self.root);
        for change in after.sync(false, now)? {
            changes.push(format!("registry: {}", change.line()));
        }
        Ok(changes)
    }
}

/// What one slot option does to the wearer when it is equipped.
#[derive(Clone, Debug, PartialEq)]
pub struct SlotEffect {
    pub slot: String,
    pub option: String,
    /// The regions (parts) it hides.
    pub hides: Vec<String>,
    /// The slot shapes it drives, with their weights.
    pub shapes: Vec<(String, f64)>,
}

/// The actions a mesh resolves to, and the option active in each slot.
#[derive(Clone, Debug, PartialEq)]
pub struct MeshActions {
    pub actions: Vec<ResolvedAction>,
    /// Slot name and active option, by slot order.
    pub active: Vec<(String, Option<String>)>,
}

fn finding(code: &'static str, severity: Severity, asset: &str, field: Option<String>, message: String) -> Finding {
    Finding { code, severity, asset: asset.to_owned(), field, message }
}
