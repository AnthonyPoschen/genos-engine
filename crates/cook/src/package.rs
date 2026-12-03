//! The package manifest (docs/systems/assets/plan.md step 13): the content hashes
//! a platform ships. One line per source asset, sorted, so two cooks of the
//! same bytes write the same manifest and one changed input changes one line.
//! There is no archive format; the game ships the manifest and the objects.

use std::path::Path;

use genos_load::{hex, sha256};

use crate::{encode, CookError, Cooked};

/// Line `genos-package 1`, then `<asset> cook=<record sha256> inputs=<sha256>,...`,
/// ` gtex=<sha256>` when the asset has a cooked texture record,
/// ` mat=<sha256>` when it has a `.gmat`, and ` skin=<sha256>` when it has a
/// `.gskin`. `mat=` follows `gtex=` and precedes `skin=` when those tokens exist.
/// A line without `mat=` is a package from before that record.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Manifest {
    pub lines: Vec<String>,
}

const HEADER: &str = "genos-package 1";

/// Build the manifest for a set of cooked records with no textures.
#[must_use]
pub fn manifest(cooked: &[Cooked]) -> Manifest {
    let entries: Vec<(&Cooked, Option<[u8; 32]>)> = cooked.iter().map(|c| (c, None)).collect();
    package(&entries)
}

/// One cooked asset on a manifest line.
pub struct PackageFile<'a> {
    pub cooked: &'a Cooked,
    pub gtex: Option<[u8; 32]>,
    pub mat: Option<[u8; 32]>,
    pub skin: Option<[u8; 32]>,
}

/// Build the manifest for cooked records, each with the SHA-256 of its `.gtex`
/// file when it has one. A line built here has no `mat=` or `skin=` token.
#[must_use]
pub fn package(entries: &[(&Cooked, Option<[u8; 32]>)]) -> Manifest {
    let files: Vec<PackageFile<'_>> = entries
        .iter()
        .map(|(cooked, gtex)| PackageFile {
            cooked,
            gtex: *gtex,
            mat: None,
            skin: None,
        })
        .collect();
    package_files(&files)
}

/// [`package`] plus optional `.gmat` and `.gskin` hashes.
#[must_use]
pub fn package_files(entries: &[PackageFile<'_>]) -> Manifest {
    let mut lines: Vec<String> = entries
        .iter()
        .map(|entry| {
            let inputs: Vec<String> = entry.cooked.inputs.iter().map(|i| hex(&i.hash)).collect();
            let mut line = format!(
                "{} cook={} inputs={}",
                hex(&entry.cooked.asset_id),
                hex(&sha256(&encode(entry.cooked))),
                inputs.join(",")
            );
            if let Some(g) = entry.gtex {
                line.push_str(" gtex=");
                line.push_str(&hex(&g));
            }
            if let Some(m) = entry.mat {
                line.push_str(" mat=");
                line.push_str(&hex(&m));
            }
            if let Some(s) = entry.skin {
                line.push_str(" skin=");
                line.push_str(&hex(&s));
            }
            line
        })
        .collect();
    lines.sort();
    lines.dedup();
    Manifest { lines }
}

impl Manifest {
    #[must_use]
    pub fn text(&self) -> String {
        let mut s = format!("{HEADER}\n");
        for line in &self.lines {
            s.push_str(line);
            s.push('\n');
        }
        s
    }

    ///
    /// # Errors
    ///
    /// A missing header is `CookError::Corrupt`.
    pub fn parse(text: &str) -> Result<Manifest, CookError> {
        let mut lines = text.lines();
        if lines.next() != Some(HEADER) {
            return Err(CookError::Corrupt("manifest header"));
        }
        Ok(Manifest {
            lines: lines
                .filter(|l| !l.is_empty())
                .map(str::to_string)
                .collect(),
        })
    }

    /// The load-time check. Delegates to [`genos_load::Package::verify`], which
    /// hashes every record the line names and decodes a `.gmat` when `mat=` is
    /// present. A line without `mat=` does not look for one.
    ///
    /// # Errors
    ///
    /// A missing file is `CookError::Io`. A hash, trailer, or asset id that
    /// differs is `CookError::Corrupt`.
    pub fn verify(&self, out: &Path) -> Result<usize, CookError> {
        let package = genos_load::Package::parse(&self.text()).map_err(from_cooked)?;
        package.verify(out).map_err(from_cooked)
    }
}

fn from_cooked(err: genos_load::CookedError) -> CookError {
    match err {
        genos_load::CookedError::Corrupt(why) => CookError::Corrupt(why),
        genos_load::CookedError::Io(err) => CookError::Io(err),
    }
}
