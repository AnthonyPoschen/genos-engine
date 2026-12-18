//! The project's assets as logical assets: one entry per thing (a weapon, an
//! attachment, a material), with its companion files folded under it, its
//! role and one-line description, its family, and the mounts it provides or
//! accepts. One search, the relationship queries and the mount matching that
//! the CLI, the MCP tools and the editor's Assets panel share.
//!
//! A logical asset comes from a manifest item ([`crate::manifest`]), or, for
//! an asset nobody has described yet, from the file itself with a role read
//! from its kind and its folder. Companion files are found three ways: the
//! files a manifest lists, the maps and material legend named after a main
//! file (`m4_rifle_albedo.png` beside `m4_rifle.json`), and the `.weapon`
//! rig that names a mesh. The record is `docs/systems/asset-organization.md`.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use genos_json::{array, float, int, object, string, Value};

use crate::extract::Facts;
use crate::index::{Finding, Index, Severity};
use crate::key::Key;
use crate::manifest::{self, Item, Manifest, Slot};
use crate::mount::{self, Mount};
use crate::registry::{self, Entry, Registry};
use crate::Kind;

/// The file-name endings of a companion: `<main>_<suffix>.<ext>` beside the main file.
pub const COMPANION_SUFFIXES: [&str; 11] = ["albedo", "normal", "orm", "tint_mask", "roughness", "metallic", "ao", "height", "emissive", "id", "materials"];
/// Folder names that say what type a file is, not which thing it belongs to.
const TYPE_FOLDERS: [&str; 18] = ["assets", "meshes", "anims", "materials", "rigs", "weapons", "built", "source", "test", "templates", "tex", "textures", "references", "build", "review", "kit", "attachments", "magazines"];
/// Attachment categories, with the library folder each lives in.
pub const CATEGORIES: [(&str, &str); 7] = [("optic", "optics"), ("sight", "sights"), ("muzzle", "muzzle"), ("grip", "grips"), ("light", "lights"), ("laser", "lasers"), ("mount", "mounts")];
/// Search words and the words they also stand for.
const SYNONYMS: [(&str, &[&str]); 22] = [
    ("scope", &["optic"]),
    ("sight", &["optic", "iron"]),
    ("red", &["red_dot"]),
    ("gun", &["weapon"]),
    ("firearm", &["weapon"]),
    ("rifle", &["weapon", "carbine"]),
    ("handgun", &["pistol"]),
    ("mag", &["magazine"]),
    ("clip", &["magazine", "clip_set"]),
    ("silencer", &["suppressor"]),
    ("can", &["suppressor"]),
    ("torch", &["flashlight", "light"]),
    ("flashlight", &["light"]),
    ("grip", &["foregrip"]),
    ("clothes", &["clothing"]),
    ("outfit", &["clothing"]),
    ("uniform", &["clothing"]),
    ("gear", &["kit"]),
    ("anim", &["animation_set"]),
    ("animation", &["animation_set", "clips"]),
    ("skeleton", &["rig"]),
    ("person", &["character", "humanoid"]),
];
/// Roles that need no manifest: `asset_undescribed` does not name them.
const SELF_DESCRIBED: [&str; 4] = ["test_fixture", "source", "scene", "script"];

/// One logical asset.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Logical {
    /// Its main file, or its manifest when it has no file yet (a library
    /// item with no file is `manifest#name`).
    pub id: String,
    pub name: String,
    pub role: String,
    /// A manifest gives its role and description; otherwise they are read
    /// from the file's kind and folder.
    pub described: bool,
    pub description: String,
    pub tags: Vec<String>,
    pub category: Option<String>,
    pub family: Option<String>,
    pub main: Option<String>,
    pub manifest: Option<String>,
    /// Every other file that belongs to it: companions, the manifest, extra files.
    pub members: Vec<String>,
    pub provides: Vec<Mount>,
    pub slots: Vec<Slot>,
    /// Material names from its material legend.
    pub materials: Vec<String>,
    pub kind: Option<Kind>,
    pub key: Option<String>,
    /// A png or jpg to show for it.
    pub thumbnail: Option<String>,
}

impl Logical {
    fn mounts(&self) -> impl Iterator<Item = &Mount> {
        self.provides.iter().chain(self.slots.iter().flat_map(|s| s.accepts.iter()))
    }
}

/// What to keep in a search.
#[derive(Clone, Debug, Default)]
pub struct Filter {
    pub role: Option<String>,
    pub family: Option<String>,
    /// A mount standard the asset provides or accepts.
    pub mount: Option<String>,
    /// A slot name the asset has, or fits on some weapon.
    pub slot: Option<String>,
}

/// One search result.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hit {
    pub at: usize,
    pub score: i32,
}

/// Positions reserved on one host, with the end excluded.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Footprint {
    pub space: String,
    pub positions: std::ops::Range<u32>,
}

impl Footprint {
    fn on(space: &manifest::Space, mount: &Mount) -> Result<Self, String> {
        let width = mount.span()?;
        if width > space.length - space.start {
            return Err(format!("{} at {} needs {width} positions, length is {}", space.name, space.start, space.length));
        }
        Ok(Self { space: space.name.clone(), positions: space.start..space.start + width })
    }

    fn overlaps(&self, other: &Self) -> bool {
        self.space == other.space && self.positions.start < other.positions.end && other.positions.start < self.positions.end
    }
}

/// One slot and one item, judged.
#[derive(Clone, Debug, PartialEq)]
pub struct Fit {
    pub weapon: usize,
    pub slot: String,
    pub item: usize,
    pub fits: bool,
    pub footprint: Option<Footprint>,
    pub why: Vec<String>,
    /// The option of the weapon's mesh document that puts this item on this slot.
    pub option: Option<String>,
    /// The per-weapon placement correction, metres.
    pub offset: Option<[f64; 3]>,
}

/// A logical asset's neighbours.
#[derive(Clone, Debug, PartialEq)]
pub struct Related {
    pub at: usize,
    pub uses: Vec<usize>,
    pub used_by: Vec<usize>,
    /// The same family, not counting itself.
    pub family: Vec<usize>,
    pub fits: Vec<Fit>,
}

/// The logical assets of one project.
#[derive(Clone, Debug, Default)]
pub struct Catalogue {
    assets: Vec<Logical>,
    /// Every file that belongs to a logical asset, to its index.
    owner: BTreeMap<String, usize>,
    /// Weapon slot options from the mesh documents: (weapon, slot) to (option, item path).
    options: BTreeMap<(usize, String), Vec<(String, String)>>,
    /// Manifests that do not parse: they get no logical asset of their own.
    bad: Vec<(String, String)>,
}

fn stem(path: &str) -> &str {
    let name = path.rsplit('/').next().unwrap_or(path);
    let name = name.strip_suffix(".history.json").unwrap_or(name);
    name.rsplit_once('.').map_or(name, |(s, _)| s)
}

fn folder(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(d, _)| d)
}

/// `m4_rifle` from `assets/meshes/m4_rifle_albedo.png`.
fn companion_base(path: &str) -> Option<&str> {
    let s = stem(path);
    COMPANION_SUFFIXES.iter().find_map(|suffix| s.strip_suffix(suffix).and_then(|b| b.strip_suffix('_')).filter(|b| !b.is_empty()))
}

/// The thing a file's folders say it belongs to: the first folder that is not a type folder.
fn folder_family(path: &str) -> Option<String> {
    let parts: Vec<&str> = path.split('/').collect();
    parts[..parts.len().saturating_sub(1)].iter().find(|p| !TYPE_FOLDERS.contains(p) && !p.contains('.')).map(|p| (*p).to_owned())
}

/// The role of an asset nobody has described, from its folder and kind.
fn inferred_role(path: &str, kind: Kind) -> &'static str {
    if path.starts_with("assets/test/") {
        return "test_fixture";
    }
    if path.starts_with("assets/source/") {
        return "source";
    }
    if path.starts_with("assets/templates/") {
        return "template";
    }
    match kind {
        Kind::Model | Kind::Mesh => "mesh",
        Kind::Texture => "texture",
        Kind::Material | Kind::MaterialRecipe => "material",
        Kind::Source => "source",
        Kind::Scene => "scene",
        Kind::Terrain => "terrain",
        Kind::Sound => "sound",
        Kind::Script => "script",
        Kind::Skeleton => "rig",
        Kind::ClipSet => "animation_set",
        Kind::Animator => "animator",
        Kind::Weapon => "weapon",
        Kind::Manifest => "library",
    }
}

/// Lowercase words of a text, split at anything that is not a letter or a digit.
fn words(text: &str) -> Vec<String> {
    text.to_ascii_lowercase().split(|c: char| !c.is_ascii_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_owned).collect()
}

/// A name as `new` stores it: lowercase, `_` between words.
#[must_use]
pub fn normal_name(name: &str) -> String {
    words(name).join("_")
}

/// The words a query word also stands for, itself first.
fn variants(word: &str) -> Vec<String> {
    let mut out = vec![word.to_owned()];
    if let Some(single) = word.strip_suffix('s').filter(|s| s.len() >= 3) {
        out.push(single.to_owned());
    }
    for (from, to) in SYNONYMS {
        if from == word {
            out.extend(to.iter().map(|t| (*t).to_owned()));
        }
    }
    out
}

fn distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.chars().enumerate() {
        let mut prev = row[0];
        row[0] = i + 1;
        for (j, cb) in b.iter().enumerate() {
            let here = row[j + 1];
            row[j + 1] = (prev + usize::from(ca != *cb)).min(row[j] + 1).min(here + 1);
            prev = here;
        }
    }
    row[b.len()]
}

/// Material names from a `genos-material-legend` file beside a main file.
fn legend_names(file: &Path) -> Vec<String> {
    let Ok(text) = std::fs::read_to_string(file) else {
        return Vec::new();
    };
    let Ok(doc) = genos_json::parse(&text) else {
        return Vec::new();
    };
    doc.get("materials").and_then(Value::as_array).map_or(&[][..], |l| l).iter().filter_map(|m| m.get("name").and_then(Value::as_str)).filter(|n| *n != "default").map(str::to_owned).collect()
}

impl Catalogue {
    /// The logical assets of the indexed project.
    #[must_use]
    pub fn build(index: &Index) -> Catalogue {
        let mut cat = Catalogue::default();
        let paths: Vec<(String, Kind)> = index.assets().map(|a| (a.path.clone(), a.kind)).collect();
        let kinds: BTreeMap<&str, Kind> = paths.iter().map(|(p, k)| (p.as_str(), *k)).collect();
        // Manifest items first: they say what their files are.
        for (path, kind) in &paths {
            if *kind != Kind::Manifest {
                continue;
            }
            match index.facts_at(path) {
                Some(Facts::Manifest(m)) => cat.add_manifest(index, path, m),
                _ => cat.bad.push((path.clone(), "it does not parse".into())),
            }
        }
        // Then every file nobody owns that is not a companion.
        let companion_of = |path: &str, kind: Kind| -> Option<String> {
            if kind == Kind::Weapon {
                if let Some(Facts::Weapon(w)) = index.facts_at(path) {
                    return index.resolve(&w.mesh).0;
                }
            }
            let base = companion_base(path)?;
            let dir = folder(path);
            paths.iter().find(|(p, k)| folder(p) == dir && stem(p) == base && *k != Kind::Manifest && companion_base(p).is_none()).map(|(p, _)| p.clone())
        };
        let mut later = Vec::new();
        for (path, kind) in &paths {
            if cat.owner.contains_key(path) {
                continue;
            }
            if let Some(owner) = companion_of(path, *kind) {
                later.push((path.clone(), owner));
                continue;
            }
            // Maps with no main file: a texture set, its first map the main.
            if let Some(base) = companion_base(path) {
                let dir = folder(path);
                if let Some(at) = cat.assets.iter().position(|l| l.role == "texture_set" && l.main.as_deref().is_some_and(|m| folder(m) == dir && companion_base(m) == Some(base))) {
                    cat.assets[at].members.push(path.clone());
                    cat.owner.insert(path.clone(), at);
                    continue;
                }
                cat.push_file(index, path, *kind, "texture_set", Some(base.to_owned()));
                continue;
            }
            cat.push_file(index, path, *kind, inferred_role(path, *kind), None);
        }
        for (path, owner) in later {
            if let Some(&at) = cat.owner.get(&owner) {
                cat.assets[at].members.push(path.clone());
                cat.owner.insert(path, at);
            } else {
                cat.push_file(index, &path, kinds.get(path.as_str()).copied().unwrap_or(Kind::Texture), "texture", None);
            }
        }
        cat.finish(index);
        cat
    }

    fn push_file(&mut self, index: &Index, path: &str, kind: Kind, role: &str, name: Option<String>) {
        let at = self.assets.len();
        // A material recipe carries its own description: it needs no manifest.
        let own = (kind == Kind::MaterialRecipe)
            .then(|| std::fs::read_to_string(index.root().join(path)).ok())
            .flatten()
            .and_then(|t| genos_json::parse(&t).ok())
            .and_then(|d| d.get("description").and_then(Value::as_str).map(str::to_owned))
            .filter(|d| !d.trim().is_empty());
        self.assets.push(Logical {
            described: own.is_some(),
            description: own.unwrap_or_default(),
            id: path.to_owned(),
            name: name.unwrap_or_else(|| stem(path).to_owned()),
            role: role.to_owned(),
            family: folder_family(path),
            main: Some(path.to_owned()),
            kind: Some(kind),
            key: index.key(path).map(ToString::to_string),
            ..Logical::default()
        });
        self.owner.insert(path.to_owned(), at);
    }

    fn add_manifest(&mut self, index: &Index, path: &str, m: &Manifest) {
        if let Some(lib) = &m.library {
            let at = self.assets.len();
            self.assets.push(Logical {
                id: path.to_owned(),
                name: lib.clone(),
                role: "library".into(),
                described: true,
                description: format!("{} items", m.items.len()),
                family: Some(lib.clone()),
                manifest: Some(path.to_owned()),
                kind: Some(Kind::Manifest),
                key: m.key.as_ref().map(ToString::to_string),
                ..Logical::default()
            });
            self.owner.insert(path.to_owned(), at);
        }
        for item in &m.items {
            self.add_item(index, path, m, item);
        }
    }

    fn add_item(&mut self, index: &Index, manifest: &str, m: &Manifest, item: &Item) {
        let files: Vec<String> = item.files.iter().filter_map(|f| index.resolve(f).0).collect();
        let main = files.first().cloned();
        let id = main.clone().unwrap_or_else(|| if m.library.is_some() { format!("{manifest}#{}", item.name) } else { manifest.to_owned() });
        let mut members: Vec<String> = files.iter().skip(1).cloned().collect();
        if m.library.is_none() {
            members.push(manifest.to_owned());
        }
        let at = self.assets.len();
        self.assets.push(Logical {
            id,
            name: item.name.clone(),
            role: item.role.clone(),
            described: !item.role.is_empty() && !item.description.is_empty(),
            description: item.description.clone(),
            tags: item.tags.clone(),
            category: item.category.clone(),
            family: item.family.clone().or_else(|| Some(item.name.clone())),
            kind: main.as_deref().and_then(|p| index.kind(p)),
            key: main.as_deref().and_then(|p| index.key(p)).map(ToString::to_string).or_else(|| m.key.as_ref().map(ToString::to_string)),
            manifest: Some(manifest.to_owned()),
            main,
            members: Vec::new(),
            provides: item.provides.clone(),
            slots: item.slots.clone(),
            materials: Vec::new(),
            thumbnail: None,
        });
        for f in files.iter().chain(members.iter()) {
            self.owner.entry(f.clone()).or_insert(at);
        }
        members.retain(|f| self.owner.get(f) == Some(&at));
        self.assets[at].members = members;
    }

    /// Add the legend files on disk, the material names, the thumbnail and
    /// the weapon slot options.
    fn finish(&mut self, index: &Index) {
        for at in 0..self.assets.len() {
            let Some(main) = self.assets[at].main.clone() else {
                continue;
            };
            let legend = format!("{}/{}_materials.json", folder(&main), stem(&main));
            let file = index.root().join(&legend);
            if file.is_file() {
                self.assets[at].materials = legend_names(&file);
                if !self.assets[at].members.contains(&legend) {
                    self.assets[at].members.push(legend.clone());
                    self.owner.entry(legend).or_insert(at);
                }
            }
            let l = &self.assets[at];
            let pictures = std::iter::once(&main).chain(l.members.iter()).filter(|p| Path::new(p.as_str()).extension().and_then(|e| e.to_str()).is_some_and(|e| ["png", "jpg", "jpeg"].iter().any(|x| e.eq_ignore_ascii_case(x))));
            let thumb = pictures.clone().find(|p| stem(p).ends_with("_albedo")).or_else(|| pictures.clone().next()).cloned();
            self.assets[at].thumbnail = thumb;
            self.assets[at].members.sort();
            self.assets[at].members.dedup();
            let mut found: BTreeMap<String, Vec<(String, String)>> = BTreeMap::new();
            for link in index.links_from(&main) {
                let Some(rest) = link.field.strip_prefix("slots[") else {
                    continue;
                };
                let Some((slot, rest)) = rest.split_once("].options[") else {
                    continue;
                };
                let Some(option) = rest.strip_suffix("].mesh") else {
                    continue;
                };
                if let Some(target) = &link.resolved {
                    found.entry(slot.to_owned()).or_default().push((option.to_owned(), target.clone()));
                }
            }
            for (slot, list) in found {
                self.options.insert((at, slot), list);
            }
        }
    }

    /// Every logical asset.
    #[must_use]
    pub fn assets(&self) -> &[Logical] {
        &self.assets
    }

    /// The logical asset a file belongs to.
    #[must_use]
    pub fn owner_of(&self, path: &str) -> Option<&Logical> {
        self.owner.get(path).map(|&at| &self.assets[at])
    }

    /// Whether a file is folded under another file's logical asset.
    #[must_use]
    pub fn is_member(&self, path: &str) -> bool {
        self.owner_of(path).is_some_and(|l| l.main.as_deref() != Some(path) && l.id != path)
    }

    /// The logical asset a path, a key, an id or a name stands for.
    ///
    /// # Errors
    /// Nothing matches, or a name matches more than one; the error lists close names.
    pub fn find(&self, target: &str) -> Result<usize, String> {
        let target = target.trim().trim_end_matches('/');
        if let Some(&at) = self.owner.get(target) {
            return Ok(at);
        }
        if let Some(at) = self.assets.iter().position(|l| l.id == target || l.key.as_deref() == Some(target)) {
            return Ok(at);
        }
        let named: Vec<usize> = (0..self.assets.len()).filter(|&i| self.assets[i].name == normal_name(target)).collect();
        match named.as_slice() {
            [one] => Ok(*one),
            [] => Err(format!("no asset {target}; {}", self.suggestion_text(target))),
            many => {
                // A described asset wins over undescribed files of the same name.
                let described: Vec<usize> = many.iter().copied().filter(|&i| self.assets[i].described).collect();
                if let [one] = described.as_slice() {
                    return Ok(*one);
                }
                Err(format!("{target} names {} assets: {}; give a path", many.len(), many.iter().map(|&i| self.assets[i].id.as_str()).collect::<Vec<_>>().join(", ")))
            }
        }
    }

    fn suggestion_text(&self, query: &str) -> String {
        let s = self.suggest(query);
        if s.is_empty() {
            "genos-assets catalogue lists what exists".into()
        } else {
            format!("close words: {}", s.join(", "))
        }
    }

    /// Words close to the query's words (names, tags, roles, categories,
    /// families and the search synonyms), for a search that found nothing.
    #[must_use]
    pub fn suggest(&self, query: &str) -> Vec<String> {
        let mut vocabulary: BTreeSet<String> = SYNONYMS.iter().map(|(w, _)| (*w).to_owned()).collect();
        for l in &self.assets {
            vocabulary.insert(l.name.clone());
            vocabulary.extend(words(&l.name));
            vocabulary.extend(l.tags.iter().cloned());
            vocabulary.insert(l.role.clone());
            vocabulary.extend(l.category.iter().cloned());
            vocabulary.extend(l.family.iter().cloned());
        }
        let mut scored: Vec<(usize, String)> = Vec::new();
        for w in words(query) {
            for v in &vocabulary {
                let d = distance(&w, v);
                if d > 0 && d <= 2 && d * 2 <= w.len() && !scored.iter().any(|(_, n)| n == v) {
                    scored.push((d, v.clone()));
                }
            }
        }
        scored.sort();
        scored.into_iter().take(5).map(|(_, n)| n).collect()
    }

    /// The logical assets that match the query and the filter, best first.
    /// Every query word must match: a name, a tag, the role, the category,
    /// the family, a slot, a mount, the description, a material or the path.
    #[must_use]
    pub fn search(&self, query: &str, filter: &Filter) -> Vec<Hit> {
        let wanted = words(query);
        let mut hits: Vec<Hit> = Vec::new();
        for (at, l) in self.assets.iter().enumerate() {
            if !self.keeps(at, filter) {
                continue;
            }
            let mut total = 0;
            let mut all = true;
            for w in &wanted {
                let score = variants(w).iter().map(|v| score(l, v)).max().unwrap_or(0);
                if score == 0 {
                    all = false;
                    break;
                }
                total += score;
            }
            if all {
                // A described asset ranks over an undescribed file; fixtures and sources rank last.
                let rank = 2 * i32::from(l.described) - if matches!(l.role.as_str(), "test_fixture" | "source") { 4 } else { 0 };
                hits.push(Hit { at, score: total + rank });
            }
        }
        hits.sort_by(|a, b| b.score.cmp(&a.score).then_with(|| self.assets[a.at].name.cmp(&self.assets[b.at].name)));
        hits
    }

    fn keeps(&self, at: usize, filter: &Filter) -> bool {
        let l = &self.assets[at];
        let same = |a: &str, b: &str| normal_name(a) == normal_name(b) || variants(&normal_name(b)).iter().any(|v| v == a);
        filter.role.as_deref().is_none_or(|r| same(&l.role, r))
            && filter.family.as_deref().is_none_or(|f| l.family.as_deref().is_some_and(|mine| same(mine, f)))
            && filter.mount.as_deref().is_none_or(|m| l.mounts().any(|x| x.id == m))
            && filter.slot.as_deref().is_none_or(|s| l.slots.iter().any(|x| x.name == s) || self.fits_item(at).iter().any(|f| f.fits && f.slot == s))
    }

    /// The weapons (and bodies) with slots: every logical asset that declares one.
    fn holders(&self) -> impl Iterator<Item = usize> + '_ {
        (0..self.assets.len()).filter(|&i| !self.assets[i].slots.is_empty())
    }

    fn judge(&self, weapon: usize, slot: &Slot, item: usize) -> Fit {
        let (w, it) = (&self.assets[weapon], &self.assets[item]);
        let mut why = Vec::new();
        if slot.exclude.contains(&it.name) {
            why.push(format!("{} excludes it on {}", w.name, slot.name));
        }
        if !slot.categories.is_empty() && !it.category.as_ref().is_some_and(|c| slot.categories.contains(c)) {
            why.push(format!("category {}; the slot takes {}", it.category.as_deref().unwrap_or("none"), slot.categories.join(", ")));
        }
        let mut footprint = None;
        if it.provides.is_empty() {
            why.push("it provides no mount".into());
        } else if !slot.accepts.is_empty() {
            let mut reasons = Vec::new();
            let any = slot.accepts.iter().any(|a| {
                it.provides.iter().any(|p| {
                    if let Err(r) = mount::fits(a, p) {
                        reasons.extend(r);
                        return false;
                    }
                    if let Some(space) = &slot.space {
                        match Footprint::on(space, p) {
                            Ok(range) => footprint = Some(range),
                            Err(reason) => {
                                reasons.push(reason);
                                return false;
                            }
                        }
                    }
                    true
                })
            });
            if !any {
                why.extend(reasons);
            }
        }
        let option = self.options.get(&(weapon, slot.name.clone())).and_then(|list| list.iter().find(|(_, p)| self.owner.get(p) == Some(&item)).map(|(o, _)| o.clone()));
        let offset = slot.fit.iter().find(|(n, _)| n == &it.name).map(|(_, o)| *o);
        Fit { weapon, slot: slot.name.clone(), item, fits: why.is_empty(), footprint, why, option, offset }
    }

    /// Check the complete selection for one host instance. Repeat the same
    /// catalogue item at different slots to fit several copies. Omitting an
    /// assignment frees that space on the next check.
    ///
    /// # Errors
    /// An unknown host, slot or item, an incompatible fit or a conflict.
    pub fn check_layout(&self, host: usize, assignments: &[(&str, usize)]) -> Result<Vec<Fit>, String> {
        let owner = self.assets.get(host).ok_or_else(|| format!("unknown host {host}"))?;
        let mut placed: Vec<Fit> = Vec::new();
        for &(name, item) in assignments {
            let slot = owner.slots.iter().find(|s| s.name == name).ok_or_else(|| format!("{} has no slot {name}", owner.name))?;
            let asset = self.assets.get(item).ok_or_else(|| format!("{name}: unknown item {item}"))?;
            if item == host {
                return Err(format!("{} cannot mount on itself", owner.name));
            }
            let fit = self.judge(host, slot, item);
            if !fit.fits {
                return Err(format!("{name}={}: {}", asset.name, fit.why.join("; ")));
            }
            for prior in &placed {
                if prior.slot == name {
                    return Err(format!("{name} is already occupied by {}", self.assets[prior.item].name));
                }
                if let (Some(a), Some(b)) = (&prior.footprint, &fit.footprint) {
                    if a.overlaps(b) {
                        return Err(format!("{}={} {:?} and {name}={} {:?} overlap on {}", prior.slot, self.assets[prior.item].name, a.positions, asset.name, b.positions, a.space));
                    }
                }
            }
            placed.push(fit);
        }
        Ok(placed)
    }

    /// Every item that provides a mount, or is an option of the slot, judged
    /// against one slot of one weapon. Fitting items first.
    ///
    /// # Errors
    /// The weapon has no slot by that name.
    pub fn fits_slot(&self, weapon: usize, slot: &str) -> Result<Vec<Fit>, String> {
        let w = &self.assets[weapon];
        let s = w.slots.iter().find(|s| s.name == slot).ok_or_else(|| format!("{} has no described slot {slot}; its slots are {}", w.name, w.slots.iter().map(|s| s.name.as_str()).collect::<Vec<_>>().join(", ")))?;
        let options: BTreeSet<usize> = self.options.get(&(weapon, slot.to_owned())).map_or(&[][..], Vec::as_slice).iter().filter_map(|(_, p)| self.owner.get(p).copied()).collect();
        let mut out: Vec<Fit> = (0..self.assets.len()).filter(|&i| i != weapon && (!self.assets[i].provides.is_empty() || options.contains(&i))).map(|i| self.judge(weapon, s, i)).collect();
        out.sort_by(|a, b| b.fits.cmp(&a.fits).then_with(|| self.assets[a.item].name.cmp(&self.assets[b.item].name)));
        Ok(out)
    }

    /// Every weapon slot one item fits.
    #[must_use]
    pub fn fits_item(&self, item: usize) -> Vec<Fit> {
        if self.assets[item].provides.is_empty() {
            return Vec::new();
        }
        self.holders().filter(|&w| w != item).flat_map(|w| self.assets[w].slots.iter().map(move |s| self.judge(w, s, item))).filter(|f| f.fits || f.option.is_some()).collect()
    }

    /// A logical asset's neighbours in the reference graph, its family, and
    /// what fits it or what it fits.
    #[must_use]
    pub fn related(&self, index: &Index, at: usize) -> Related {
        let l = &self.assets[at];
        let files: Vec<&String> = l.main.iter().chain(l.members.iter()).collect();
        let mut uses = BTreeSet::new();
        let mut used_by = BTreeSet::new();
        for f in &files {
            for link in index.links_from(f) {
                if let Some(&o) = link.resolved.as_ref().and_then(|p| self.owner.get(p)) {
                    uses.insert(o);
                }
            }
            for link in index.links_to(f) {
                if let Some(&o) = self.owner.get(&link.from) {
                    used_by.insert(o);
                }
            }
        }
        uses.remove(&at);
        used_by.remove(&at);
        let family = l.family.as_ref().map_or_else(Vec::new, |f| (0..self.assets.len()).filter(|&i| i != at && self.assets[i].family.as_ref() == Some(f)).collect());
        let mut fits: Vec<Fit> = l.slots.iter().flat_map(|s| self.fits_slot(at, &s.name).unwrap_or_default()).filter(|f| f.fits || f.option.is_some()).collect();
        fits.extend(self.fits_item(at));
        Related { at, uses: uses.into_iter().collect(), used_by: used_by.into_iter().collect(), family, fits }
    }

    /// The checks on manifests, mounts and slots, and the undescribed assets.
    #[must_use]
    pub fn findings(&self) -> Vec<Finding> {
        let mut out = Vec::new();
        let mut push = |code: &'static str, severity: Severity, asset: &str, field: Option<String>, message: String| out.push(Finding { code, severity, asset: asset.to_owned(), field, message });
        for (path, why) in &self.bad {
            push("manifest_unreadable", Severity::Error, path, None, why.clone());
        }
        let provided: BTreeSet<&str> = self.assets.iter().flat_map(|l| l.provides.iter().map(|m| m.id.as_str())).collect();
        for (at, l) in self.assets.iter().enumerate() {
            let Some(manifest) = l.manifest.as_deref() else {
                if !l.described && l.kind != Some(Kind::Manifest) && !SELF_DESCRIBED.contains(&l.role.as_str()) {
                    push("asset_undescribed", Severity::Note, &l.id, None, format!("no manifest gives its role and description (read as {}); genos-assets new, or a manifest beside it, describes it", l.role));
                }
                continue;
            };
            if l.role == "library" {
                continue;
            }
            let field = |f: &str| Some(format!("{}.{f}", l.name));
            if l.role.is_empty() {
                push("manifest_no_role", Severity::Warning, manifest, field("role"), format!("{} has no role; the roles are {}", l.name, manifest::ROLES.iter().map(|(r, _)| *r).collect::<Vec<_>>().join(", ")));
            } else if !manifest::known_role(&l.role) {
                push("manifest_role_unknown", Severity::Warning, manifest, field("role"), format!("{} is not a role; the roles are {}", l.role, manifest::ROLES.iter().map(|(r, _)| *r).collect::<Vec<_>>().join(", ")));
            }
            if l.description.trim().is_empty() {
                push("manifest_no_description", Severity::Warning, manifest, field("description"), format!("{} has no description: one line saying what it is and what it is for", l.name));
            }
            if l.main.is_none() {
                push("manifest_no_files", Severity::Note, manifest, field("files"), format!("{} lists no file yet", l.name));
            }
            if matches!(l.role.as_str(), "attachment" | "magazine" | "clothing") && l.provides.is_empty() {
                push("attachment_no_mount", Severity::Warning, manifest, field("provides"), format!("{} is a {} and provides no mount; nothing can match it to a slot", l.name, l.role));
            }
            if l.role == "attachment" && l.category.is_none() {
                push("attachment_no_category", Severity::Warning, manifest, field("category"), format!("an attachment names its category: {}", CATEGORIES.iter().map(|(c, _)| *c).collect::<Vec<_>>().join(", ")));
            }
            for m in l.mounts() {
                for problem in m.problems() {
                    push("mount_unknown", Severity::Warning, manifest, field("mounts"), problem);
                }
            }
            let doc_slots: Option<Vec<String>> = l.main.as_deref().and_then(|_| self.document_slots(at));
            for s in &l.slots {
                for a in s.accepts.iter().filter(|a| !provided.contains(a.id.as_str())) {
                    push("slot_mount_unprovided", Severity::Note, manifest, Some(format!("{}.slots[{}]", l.name, s.name)), format!("accepts {}, and no item provides it yet", a.id));
                }
                if let Some(names) = &doc_slots {
                    if !names.contains(&s.name) {
                        push("slot_not_in_document", Severity::Warning, manifest, Some(format!("{}.slots[{}]", l.name, s.name)), format!("the mesh document has no slot {}; it has {}", s.name, names.join(", ")));
                    }
                }
                for fit in self.fits_slot(at, &s.name).unwrap_or_default().iter().filter(|f| f.option.is_some() && !f.fits && !self.assets[f.item].provides.is_empty()) {
                    push(
                        "slot_option_misfit",
                        Severity::Warning,
                        manifest,
                        Some(format!("{}.slots[{}].options[{}]", l.name, s.name, fit.option.as_deref().unwrap_or("?"))),
                        format!("{} is an option here and does not fit: {}", self.assets[fit.item].name, fit.why.join("; ")),
                    );
                }
            }
        }
        out
    }

    /// The slot names of a logical asset's main mesh document, when it is one.
    fn document_slots(&self, at: usize) -> Option<Vec<String>> {
        let options: Vec<String> = self.options.keys().filter(|(w, _)| *w == at).map(|(_, s)| s.clone()).collect();
        (!options.is_empty()).then_some(options)
    }

    /// Counts by role and by family: what exists, before anything is made.
    #[must_use]
    pub fn summary(&self) -> Summary {
        let mut roles: BTreeMap<String, (usize, usize)> = BTreeMap::new();
        let mut families: BTreeMap<String, usize> = BTreeMap::new();
        for l in &self.assets {
            let e = roles.entry(l.role.clone()).or_default();
            e.0 += 1;
            e.1 += usize::from(l.described);
            if let Some(f) = &l.family {
                *families.entry(f.clone()).or_default() += 1;
            }
        }
        Summary {
            assets: self.assets.len(),
            described: self.assets.iter().filter(|l| l.described).count(),
            files: self.owner.len(),
            roles: roles.into_iter().map(|(r, (n, d))| (r, n, d)).collect(),
            families: families.into_iter().collect(),
        }
    }
}

/// How well a logical asset matches one query word (0 is no match).
fn score(l: &Logical, word: &str) -> i32 {
    let in_list = |list: &[String], full: i32| -> i32 {
        list.iter()
            .map(|f| {
                if f == word {
                    full
                } else if word.len() >= 3 && f.starts_with(word) {
                    full - 2
                } else if word.len() >= 4 && f.contains(word) {
                    full / 2
                } else {
                    0
                }
            })
            .max()
            .unwrap_or(0)
    };
    let mut name = words(&l.name);
    name.push(l.name.clone());
    let mut tags: Vec<String> = l.tags.iter().flat_map(|t| words(t).into_iter().chain(std::iter::once(t.clone()))).collect();
    tags.push(l.role.clone());
    tags.extend(l.category.iter().cloned());
    let family: Vec<String> = l.family.iter().cloned().collect();
    let mounts: Vec<String> = l.mounts().map(|m| m.id.clone()).chain(l.slots.iter().map(|s| s.name.clone())).collect();
    let materials: Vec<String> = l.materials.iter().flat_map(|m| words(m).into_iter().chain(std::iter::once(m.clone()))).collect();
    [in_list(&name, 10), in_list(&tags, 6), in_list(&family, 5), in_list(&mounts, 4), in_list(&words(&l.description), 3), in_list(&materials, 3), in_list(&words(&l.id), 1)].into_iter().max().unwrap_or(0)
}

/// The catalogue in counts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Summary {
    pub assets: usize,
    pub described: usize,
    pub files: usize,
    /// (role, assets, described).
    pub roles: Vec<(String, usize, usize)>,
    pub families: Vec<(String, usize)>,
}

fn count(n: usize) -> Value {
    int(i64::try_from(n).unwrap_or(i64::MAX))
}

fn opt(text: Option<&str>) -> Value {
    text.map_or(Value::Null, string)
}

fn texts(list: &[String]) -> Value {
    array(list.iter().cloned().map(string).collect())
}

impl Catalogue {
    /// One logical asset in short: what a search row needs.
    #[must_use]
    pub fn brief_json(&self, at: usize) -> Value {
        let l = &self.assets[at];
        object([
            ("name", string(l.name.clone())),
            ("role", string(l.role.clone())),
            ("described", Value::Bool(l.described)),
            ("description", string(l.description.clone())),
            ("path", string(l.id.clone())),
            ("key", opt(l.key.as_deref())),
            ("family", opt(l.family.as_deref())),
            ("category", opt(l.category.as_deref())),
            ("thumbnail", opt(l.thumbnail.as_deref())),
            ("members", count(l.members.len())),
        ])
    }

    /// One logical asset in full.
    #[must_use]
    pub fn asset_json(&self, at: usize) -> Value {
        let l = &self.assets[at];
        let Value::Object(mut pairs) = self.brief_json(at) else {
            return Value::Null;
        };
        pairs.retain(|(k, _)| k != "members");
        pairs.extend([
            ("manifest".to_owned(), opt(l.manifest.as_deref())),
            ("kind".to_owned(), opt(l.kind.map(Kind::name))),
            ("tags".to_owned(), texts(&l.tags)),
            ("members".to_owned(), texts(&l.members)),
            ("materials".to_owned(), texts(&l.materials)),
            ("provides".to_owned(), array(l.provides.iter().map(Mount::to_json).collect())),
            (
                "slots".to_owned(),
                array(
                    l.slots
                        .iter()
                        .map(|s| {
                            object([
                                ("name", string(s.name.clone())),
                                ("accepts", array(s.accepts.iter().map(Mount::to_json).collect())),
                                ("categories", texts(&s.categories)),
                                ("space", s.space.as_ref().map_or(Value::Null, manifest::Space::to_json)),
                                ("exclude", texts(&s.exclude)),
                            ])
                        })
                        .collect(),
                ),
            ),
        ]);
        Value::Object(pairs)
    }

    #[must_use]
    pub fn fit_json(&self, f: &Fit) -> Value {
        object([
            ("weapon", string(self.assets[f.weapon].id.clone())),
            ("slot", string(f.slot.clone())),
            ("item", string(self.assets[f.item].name.clone())),
            ("path", string(self.assets[f.item].id.clone())),
            ("fits", Value::Bool(f.fits)),
            ("footprint", f.footprint.as_ref().map_or(Value::Null, |p| object([
                ("space", string(p.space.clone())), ("start", int(p.positions.start.into())), ("end", int(p.positions.end.into())),
            ]))),
            ("why", texts(&f.why)),
            ("option", opt(f.option.as_deref())),
            ("offset", f.offset.map_or(Value::Null, |o| array(o.iter().map(|v| float(*v)).collect()))),
        ])
    }

    /// One fit as a line: `ok  optic_acog (option acog)` or `no  rail_laser: rail_slots 16 ...`.
    #[must_use]
    pub fn fit_line(&self, f: &Fit, show_weapon: bool) -> String {
        let who = if show_weapon { format!("{} {}: {}", self.assets[f.weapon].name, f.slot, self.assets[f.item].name) } else { self.assets[f.item].name.clone() };
        let option = f.option.as_ref().map_or_else(String::new, |o| format!(" (option {o})"));
        if f.fits {
            format!("fits  {who}{option}")
        } else {
            format!("no    {who}{option}: {}", f.why.join("; "))
        }
    }

    #[must_use]
    pub fn summary_json(&self) -> Value {
        let s = self.summary();
        object([
            ("assets", count(s.assets)),
            ("described", count(s.described)),
            ("files", count(s.files)),
            ("roles", array(s.roles.iter().map(|(r, n, d)| object([("role", string(r.clone())), ("count", count(*n)), ("described", count(*d))])).collect())),
            ("families", array(s.families.iter().map(|(f, n)| object([("family", string(f.clone())), ("count", count(*n))])).collect())),
            ("mounts", array(mount::STANDARDS.iter().map(|m| object([("mount", string(m.id)), ("sort", string(m.sort)), ("description", string(m.description))])).collect())),
            ("known_roles", array(manifest::ROLES.iter().map(|(r, d)| object([("role", string(*r)), ("for", string(*d))])).collect())),
        ])
    }

    #[must_use]
    pub fn related_json(&self, r: &Related) -> Value {
        let list = |v: &[usize]| array(v.iter().map(|&i| self.brief_json(i)).collect());
        object([
            ("asset", self.asset_json(r.at)),
            ("uses", list(&r.uses)),
            ("used_by", list(&r.used_by)),
            ("family", list(&r.family)),
            ("fits", array(r.fits.iter().map(|f| self.fit_json(f)).collect())),
        ])
    }

    /// One line per hit: `weapon  m4  M4A1 carbine ...  assets/meshes/m4_rifle.json`.
    #[must_use]
    pub fn hit_line(&self, at: usize) -> String {
        let l = &self.assets[at];
        let description = if l.described { l.description.as_str() } else { "(undescribed)" };
        format!("{:<13} {:<22} {}  [{}]", l.role, l.name, description, l.id)
    }
}

/// What `genos-assets new` makes.
#[derive(Clone, Debug, Default)]
pub struct NewItem {
    /// character, weapon, attachment, magazine, clothing, kit, prop, material or `animation_set`.
    pub kind: String,
    pub name: String,
    pub role: Option<String>,
    pub description: String,
    pub tags: Vec<String>,
    pub category: Option<String>,
    pub provides: Vec<Mount>,
    pub slots: Vec<Slot>,
}

/// The kinds `new` makes, with the folder each goes in.
pub const NEW_KINDS: [(&str, &str); 9] = [
    ("character", "assets/characters"),
    ("weapon", "assets/weapons"),
    ("attachment", "assets/attachments"),
    ("magazine", "assets/magazines"),
    ("clothing", "assets/clothing"),
    ("kit", "assets/kit"),
    ("prop", "assets/props"),
    ("material", "assets/materials"),
    ("animation_set", "assets/anims"),
];

/// The folder a new item goes in, from the project root.
///
/// # Errors
/// The kind is not one `new` makes, or an attachment has no known category.
pub fn folder_for(kind: &str, name: &str, category: Option<&str>) -> Result<String, String> {
    let (_, base) = NEW_KINDS.iter().find(|(k, _)| *k == kind).ok_or_else(|| format!("new makes {}, not {kind}", NEW_KINDS.iter().map(|(k, _)| *k).collect::<Vec<_>>().join(", ")))?;
    if kind == "attachment" {
        let cats = || CATEGORIES.iter().map(|(c, _)| *c).collect::<Vec<_>>().join(", ");
        let category = category.ok_or_else(|| format!("an attachment needs --category: {}", cats()))?;
        let (_, lib) = CATEGORIES.iter().find(|(c, _)| *c == category).ok_or_else(|| format!("{category} is not a category; the categories are {}", cats()))?;
        return Ok(format!("{base}/{lib}/{name}"));
    }
    Ok(format!("{base}/{name}"))
}

impl Catalogue {
    /// Existing assets a new one may repeat: the same name, or the same role
    /// and a close name. `blocking` is true for those that stop `new`.
    #[must_use]
    pub fn similar(&self, name: &str, role: &str) -> Vec<(usize, bool)> {
        let name = normal_name(name);
        let mut out = Vec::new();
        for (at, l) in self.assets.iter().enumerate() {
            let theirs = normal_name(&l.name);
            let main_stem = l.main.as_deref().map_or_else(String::new, |m| normal_name(stem(m)));
            let same_name = theirs == name || main_stem == name;
            let close = l.role == role && (distance(&theirs, &name) <= 2 || (name.len() >= 3 && (theirs.contains(&name) || name.contains(&theirs))));
            let shared = l.role == role && words(&l.name).iter().any(|w| w.len() >= 3 && words(&name).contains(w));
            if same_name || close {
                out.push((at, true));
            } else if shared {
                out.push((at, false));
            }
        }
        out
    }
}

/// Make a new family or library item: its folder, its manifest, a credits
/// stub, and the manifest's registry line. Returns the files written.
///
/// # Errors
/// The name is not lowercase words, the folder or the manifest is there, or a file cannot be written.
pub fn scaffold(root: &Path, item: &NewItem, now: &str) -> Result<Vec<String>, String> {
    let name = normal_name(&item.name);
    if name.is_empty() || name != item.name {
        return Err(format!("a name is lowercase letters, digits and _ ({name} would do)"));
    }
    if item.description.trim().is_empty() {
        return Err("new needs --description: one line saying what it is and what it is for".into());
    }
    let dir = folder_for(&item.kind, &name, item.category.as_deref())?;
    let manifest = format!("{dir}/{name}.{}", manifest::EXTENSION);
    if root.join(&manifest).exists() {
        return Err(format!("{manifest} is already there"));
    }
    let role = item.role.clone().unwrap_or_else(|| item.kind.clone());
    if !manifest::known_role(&role) {
        return Err(format!("{role} is not a role; the roles are {}", manifest::ROLES.iter().map(|(r, _)| *r).collect::<Vec<_>>().join(", ")));
    }
    for m in item.provides.iter().chain(item.slots.iter().flat_map(|s| s.accepts.iter())) {
        if let Some(p) = m.problems().into_iter().next() {
            return Err(p);
        }
    }
    let key = Key::mint()?;
    let written = Item {
        name: name.clone(),
        role,
        description: item.description.trim().to_owned(),
        tags: item.tags.clone(),
        category: item.category.clone(),
        family: None,
        files: Vec::new(),
        provides: item.provides.clone(),
        slots: item.slots.clone(),
    };
    std::fs::create_dir_all(root.join(&dir)).map_err(|e| format!("{dir}: {e}"))?;
    std::fs::write(root.join(&manifest), Manifest::item_text(&key, &written)).map_err(|e| format!("{manifest}: {e}"))?;
    let mut out = vec![manifest.clone()];
    let credits = format!("{dir}/CREDITS.md");
    if !root.join(&credits).exists() {
        let text = format!("# {name}\n\nFor each file: the work, the author and the year, the URL the bytes came from, the sha256, and the licence. A file made in this project says so.\n\n| File | Source | Licence |\n|---|---|---|\n");
        std::fs::write(root.join(&credits), text).map_err(|e| format!("{credits}: {e}"))?;
        out.push(credits);
    }
    let mut reg = Registry::load(root)?;
    let (sha256, bytes) = registry::content_hash(&root.join(&manifest))?;
    reg.put(Entry { key, path: manifest, sha256, bytes, created: now.to_owned(), updated: now.to_owned() });
    reg.save(root)?;
    out.push(registry::FILE.to_owned());
    Ok(out)
}
