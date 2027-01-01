mod files;
mod native;

use serde_json::Value;
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::{Command, ExitCode, Stdio},
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const HELP: &str = "genos-package --bin NAME [options]
  --manifest-path FILE  Game manifest (Cargo.toml)
  --name NAME           Executable and archive prefix (binary name)
  --title TITLE         macOS display name (executable name)
  --features LIST       Cargo features
  --target TRIPLE       Rust desktop target (host), repeat for multiple builds
  --include PATH        Project file or tree (assets), repeatable
  --exclude PATH        Skip a subtree during traversal, repeatable
  --require-gcook       Require matching cooked geometry for packaged GLB and glTF files
  --cook-geometry       Update selected model sidecars before building any targets
  --cooked-only         With --cook-geometry, ship sidecars without source models or buffers
  --cook-only           Prepare geometry and stop before compiling the game
  --dlaa-dir DIR        Include the prepared NVIDIA DLAA adapter and runtime on x64 Linux and Windows
  --runtime-dir DIR     Linux libraries, Windows DLLs or libMoltenVK.dylib
  --out DIR             Release directory (genos-debug/packages)
  --steam APP DEPOT     Write a SteamPipe build script for one target (numeric IDs)
  --help                Show these options";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Geometry {
    Verify,
    Cook,
    CookedOnly,
}

#[derive(Default)]
struct Options {
    bin: String,
    name: String,
    title: String,
    manifest: PathBuf,
    features: Option<String>,
    targets: Vec<String>,
    include: Vec<PathBuf>,
    exclude: Vec<PathBuf>,
    geometry: Option<Geometry>,
    cook_only: bool,
    runtime: Option<PathBuf>,
    dlaa: Option<PathBuf>,
    out: PathBuf,
    steam: Option<(std::num::NonZeroU32, std::num::NonZeroU32)>,
}

fn slug(s: &str) -> Result<()> {
    if !s.starts_with(|c: char| c.is_ascii_alphanumeric())
        || !s
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
    {
        return Err(format!("invalid name or target {s:?}").into());
    }
    Ok(())
}

impl Options {
    fn parse() -> Result<Self> {
        let mut opts = Self {
            manifest: "Cargo.toml".into(),
            out: "genos-debug/packages".into(),
            ..Self::default()
        };
        let mut cook = false;
        let mut cooked_only = false;
        let mut args = env::args().skip(1);
        while let Some(arg) = args.next() {
            let mut value = || {
                args.next()
                    .ok_or_else(|| format!("missing value for {arg}"))
            };
            match arg.as_str() {
                "--bin" => opts.bin = value()?,
                "--name" => opts.name = value()?,
                "--title" => opts.title = value()?,
                "--features" => opts.features = Some(value()?),
                "--manifest-path" => opts.manifest = value()?.into(),
                "--target" => opts.targets.push(value()?),
                "--out" => opts.out = value()?.into(),
                "--include" => opts.include.push(value()?.into()),
                "--exclude" => opts.exclude.push(value()?.into()),
                "--require-gcook" => opts.geometry = Some(Geometry::Verify),
                "--cook-geometry" => cook = true,
                "--cooked-only" => cooked_only = true,
                "--cook-only" => opts.cook_only = true,
                "--dlaa-dir" => opts.dlaa = Some(value()?.into()),
                "--runtime-dir" => opts.runtime = Some(value()?.into()),
                "--steam" => opts.steam = Some((value()?.parse()?, value()?.parse()?)),
                _ => return Err(format!("unknown option {arg}\n{HELP}").into()),
            }
        }
        if opts.bin.is_empty() {
            return Err(HELP.into());
        }
        if cooked_only && !cook {
            return Err("--cooked-only requires --cook-geometry".into());
        }
        if cook || opts.cook_only {
            opts.geometry = Some(if cooked_only { Geometry::CookedOnly } else { Geometry::Cook });
        }
        if opts.name.is_empty() {
            opts.name.clone_from(&opts.bin);
        }
        if opts.title.is_empty() {
            opts.title.clone_from(&opts.name);
        }
        slug(&opts.bin)?;
        slug(&opts.name)?;
        if opts.title.contains(['/', '\\', ':']) || opts.title.chars().any(char::is_control) {
            return Err("invalid app title".into());
        }
        opts.manifest = opts.manifest.canonicalize()?;
        if let Some(dir) = &mut opts.runtime {
            *dir = dir.canonicalize()?;
        }
        if opts.include.is_empty() {
            opts.include.push("assets".into());
        }
        if opts.targets.is_empty() {
            #[expect(
                clippy::disallowed_methods,
                reason = "use Cargo’s configured compiler for host detection"
            )]
            let rustc = env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
            let version = Command::new(rustc).arg("-vV").output()?;
            let text = String::from_utf8(version.stdout)?;
            opts.targets.push(
                text.lines()
                    .find_map(|l| l.strip_prefix("host: "))
                    .ok_or("rustc did not report a host")?
                    .into(),
            );
        }
        if opts.steam.is_some() && opts.targets.len() != 1 {
            return Err("use --steam with a single target and its matching depot".into());
        }
        for target in &opts.targets {
            slug(target)?;
        }
        Ok(opts)
    }

    fn build(&self, root: &Path, target: &str) -> Result<PathBuf> {
        let mut cmd = Command::new("cargo");
        cmd.current_dir(root)
            .args(["rustc", "--locked", "--release", "--manifest-path"])
            .arg(&self.manifest)
            .args([
                "--bin",
                &self.bin,
                "--target",
                target,
                "--message-format=json-render-diagnostics",
            ])
            .stderr(Stdio::inherit());
        if let Some(features) = &self.features {
            cmd.args(["--features", features]);
        }
        if target.contains("-linux-") {
            let arch = target
                .split('-')
                .next()
                .ok_or("missing target architecture")?;
            let search = format!(
                "$ORIGIN/lib:/usr/lib/{arch}-linux-gnu:/usr/lib64:/usr/lib:$ORIGIN/lib/fallback"
            );
            cmd.args(["--", "-C"])
                .arg(format!("link-arg=-Wl,--disable-new-dtags,-rpath,{search}"));
            if let Some(runtime) = &self.runtime {
                cmd.arg("-L").arg(runtime);
            }
        }
        let result = cmd.output()?;
        if !result.status.success() {
            return Err(format!("Cargo build failed for {target}").into());
        }
        for line in result
            .stdout
            .split(|&c| c == b'\n')
            .filter(|s| !s.is_empty())
        {
            let event: Value = serde_json::from_slice(line)?;
            if event["reason"] == "compiler-artifact"
                && event["target"]["name"] == self.bin
                && event["target"]["kind"][0] == "bin"
            {
                if let Some(path) = event["executable"].as_str() {
                    return Ok(path.into());
                }
            }
        }
        Err(format!("Cargo did not report the executable for {}", self.bin).into())
    }

    fn package(
        &self,
        target: &str,
        files: &std::collections::BTreeSet<PathBuf>,
        models: &[PathBuf],
    ) -> Result<()> {
        let root = self.manifest.parent().ok_or("missing project root")?;
        let label = format!("{}-{target}", self.name);
        let dest = self.out.join(&label);
        if dest.exists()
            && (dest.is_symlink()
                || fs::read_to_string(dest.join(".genos-release"))
                    .as_deref()
                    .ok()
                    != Some(label.as_str()))
        {
            return Err(format!("refusing to replace unmanaged {}", dest.display()).into());
        }
        let binary = self.build(root, target)?;
        let scratch = tempfile::tempdir_in(&self.out)?;
        let stage = scratch.path().join("new");
        let content = stage.join("content");
        let resources = if target.ends_with("-apple-darwin") {
            content.join(format!("{}.app/Contents/Resources", self.title))
        } else {
            content.clone()
        };
        for file in files {
            let to = resources.join(file);
            fs::create_dir_all(to.parent().ok_or("missing parent")?)?;
            fs::copy(root.join(file), to)?;
        }
        let project = (self.geometry == Some(Geometry::CookedOnly)).then_some(root);
        files::verify_staged(&resources, models, project)?;
        fs::create_dir_all(&resources)?;
        fs::write(
            resources.join("LiberationSans-OFL.txt"),
            include_bytes!("../../../crates/ui/fonts/OFL.txt"),
        )?;
        native::stage(
            target,
            &self.name,
            &self.title,
            &content,
            &binary,
            self.runtime.as_deref(),
            self.dlaa.as_deref(),
        )?;
        let archive = format!("{label}.zip");
        files::archive(&content, &self.name, &stage.join(&archive))?;
        let (script, app, depot) = match self.steam {
            Some((app, depot)) => ("app_build.vdf", app.to_string(), depot.to_string()),
            None => (
                "app_build.vdf.in",
                "APP_ID".to_owned(),
                "DEPOT_ID".to_owned(),
            ),
        };
        fs::write(
            stage.join(script),
            format!(
                r#""AppBuild"
{{
    "AppID" "{app}"
    "Desc" "{label}"
    "BuildOutput" "../steam-cache/{label}"
    "ContentRoot" "content"
    "Depots"
    {{
        "{depot}"
        {{
            "FileMapping"
            {{
                "LocalPath" "*"
                "DepotPath" "."
                "Recursive" "1"
            }}
        }}
    }}
}}
"#
            ),
        )?;
        fs::write(stage.join(".genos-release"), &label)?;
        let previous = scratch.path().join("previous");
        if dest.exists() {
            fs::rename(&dest, &previous)?;
        }
        if let Err(err) = fs::rename(&stage, &dest) {
            if previous.exists() && fs::rename(&previous, &dest).is_err() {
                return Err(format!(
                    "{err}. Previous release retained in {}",
                    scratch.keep().display()
                )
                .into());
            }
            return Err(err.into());
        }
        println!(
            "Steam content  {}\nSteamPipe  {}\nZIP  {}",
            dest.join("content").display(),
            dest.join(script).display(),
            dest.join(archive).display()
        );
        Ok(())
    }
}

fn run() -> Result<()> {
    if env::args().any(|s| s == "--help" || s == "-h") {
        println!("{HELP}");
        return Ok(());
    }
    let mut opts = Options::parse()?;
    fs::create_dir_all(&opts.out)?;
    opts.out = opts.out.canonicalize()?;
    let root = opts.manifest.parent().ok_or("missing project root")?;
    let mut files = files::select(root, &opts.include, &opts.exclude, &opts.out)?;
    let models = if let Some(mode) = opts.geometry {
        files::prepare_geometry(root, &mut files, &opts.exclude, mode)?
    } else {
        Vec::new()
    };
    if opts.cook_only {
        return Ok(());
    }
    for target in &opts.targets {
        opts.package(target, &files, &models)?;
    }
    Ok(())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("genos-package: {e}");
            ExitCode::FAILURE
        }
    }
}
