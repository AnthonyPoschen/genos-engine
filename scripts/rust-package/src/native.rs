use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

pub fn stage(
    target: &str,
    name: &str,
    title: &str,
    root: &Path,
    binary: &Path,
    runtime_dir: Option<&Path>,
    dlaa_dir: Option<&Path>,
) -> Result<(), String> {
    if let Some(dir) = dlaa_dir {
        stage_dlaa(target, dir, root)?;
    }
    if target.contains("-windows-") {
        copy(binary, &root.join(format!("{name}.exe")))?;
        if let Some(dir) = runtime_dir {
            windows_dlls(dir, root)?;
        }
        return Ok(());
    }
    if target.ends_with("-apple-darwin") {
        return mac_app(target, name, title, root, binary, runtime_dir);
    }
    if target.contains("-linux-") {
        copy(binary, &root.join(name))?;
        return linux_libraries(binary, &root.join("lib"), runtime_dir);
    }
    Err(format!("unsupported desktop target {target}"))
}

fn copy(from: &Path, to: &Path) -> Result<(), String> {
    if to.exists() {
        return Err(format!(
            "project files overlap the executable or library {}",
            to.display()
        ));
    }
    fs::copy(from, to).map_err(|e| format!("copy {} to {}: {e}", from.display(), to.display()))?;
    Ok(())
}

fn stage_dlaa(target: &str, dir: &Path, root: &Path) -> Result<(), String> {
    let (adapter, runtime, digest) = match target {
        "x86_64-unknown-linux-gnu" => (
            "libgenos_dlaa.so",
            "libnvidia-ngx-dlss.so.310.9.16",
            "30982c937afed85c96b8d313323de9a650a2eec6de1bb0f714b21750f4ce98f6",
        ),
        "x86_64-pc-windows-msvc" | "x86_64-pc-windows-gnu" => (
            "genos_dlaa.dll",
            "nvngx_dlss.dll",
            "d00b5b0ab29c3ca101b70c3a5ecb3a01b7ef33766a3383a28a18623083e6123e",
        ),
        _ => return Ok(()),
    };
    for file in [adapter, runtime, "NVIDIA-RTX-SDKs-LICENSE.txt"] {
        copy(&dir.join(file), &root.join(file)).map_err(|e| {
            format!("DLAA for {target}: {e}. Prepare --dlaa-dir with tools/native-aa/dlaa.")
        })?;
    }
    let bytes = fs::read(root.join(runtime)).map_err(|e| e.to_string())?;
    if genos_load::hex(&genos_load::sha256(&bytes)) != digest {
        return Err(format!("expected the NVIDIA DLSS v310.9.16 release runtime for {target}"));
    }
    Ok(())
}

fn windows_dlls(dir: &Path, root: &Path) -> Result<(), String> {
    let mut found = false;
    for entry in fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))? {
        let file = entry.map_err(|e| e.to_string())?;
        let path = file.path();
        if path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("dll"))
            && path.is_file()
        {
            copy(&path, &root.join(file.file_name()))?;
            found = true;
        }
    }
    if !found {
        return Err(format!("no DLLs in {}", dir.display()));
    }
    Ok(())
}

fn run(command: &mut Command) -> Result<String, String> {
    let output = command.output().map_err(|e| format!("{command:?}: {e}"))?;
    let stdout = String::from_utf8(output.stdout).map_err(|e| format!("{command:?}: {e}"))?;
    if !output.status.success() {
        return Err(format!(
            "{command:?}: {stdout}{}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    Ok(stdout)
}

fn linux_libraries(binary: &Path, lib: &Path, runtime: Option<&Path>) -> Result<(), String> {
    let mut ldd = if runtime.is_some() {
        Command::new("ld.so")
    } else {
        Command::new("ldd")
    };
    if let Some(dir) = runtime {
        ldd.args(["--inhibit-rpath", "", "--library-path"])
            .arg(dir)
            .arg("--list");
        let notices = dir.join("licenses");
        if notices.is_dir() {
            let dest = lib.join("licenses");
            fs::create_dir_all(&dest).map_err(|e| e.to_string())?;
            for entry in fs::read_dir(notices).map_err(|e| e.to_string())? {
                let item = entry.map_err(|e| e.to_string())?;
                copy(&item.path(), &dest.join(item.file_name()))?;
            }
        }
    }
    let dependencies = run(ldd
        .arg(binary)
        .env("LC_ALL", "C")
        .env_remove("LD_PRELOAD")
        .env_remove("LD_AUDIT"))?;
    for line in dependencies.lines() {
        let Some((soname, resolved)) = line.trim().split_once(" => ") else {
            continue;
        };
        let Some((source, _)) = resolved.rsplit_once(" (0x") else {
            return Err(format!("unresolved dependency {}", line.trim()));
        };
        if soname
            .rsplit('/')
            .next()
            .is_some_and(|file| file.starts_with("ld-linux"))
        {
            continue;
        }
        if soname.contains('/') || !Path::new(source).is_absolute() {
            return Err(format!("cannot relocate {}", line.trim()));
        }
        if matches!(
            soname,
            "libc.so.6"
                | "libm.so.6"
                | "libpthread.so.0"
                | "libdl.so.2"
                | "librt.so.1"
                | "libresolv.so.2"
                | "libutil.so.1"
                | "libgcc_s.so.1"
                | "libvulkan.so.1"
        ) {
            continue;
        }
        // ALSA loads distro-specific PipeWire plugins linked to the host ALSA ABI.
        let dest = if soname == "libasound.so.2" {
            lib.join("fallback")
        } else {
            lib.to_owned()
        };
        fs::create_dir_all(&dest).map_err(|e| format!("{}: {e}", dest.display()))?;
        copy(Path::new(source), &dest.join(soname))?;
        if !runtime.is_some_and(|dir| Path::new(source).starts_with(dir)) {
            linux_notice(lib, soname)?;
        }
    }
    Ok(())
}

fn linux_notice(lib: &Path, soname: &str) -> Result<(), String> {
    let package = match soname.split('.').next() {
        Some("libwayland-client") => "wayland".to_owned(),
        Some("libasound") => "alsa-lib".to_owned(),
        Some(name) => name.to_ascii_lowercase(),
        None => return Err(format!("invalid library name {soname}")),
    };
    let dir = Path::new("/usr/share/licenses").join(&package);
    let mut notices = vec![dir.join("COPYING"), dir.join("LICENSE")];
    if package == "alsa-lib" {
        notices.push("/usr/share/licenses/spdx/LGPL-2.1-or-later.txt".into());
    }
    if let Some(source) = notices.into_iter().find(|file| file.is_file()) {
        let dest = lib.join("licenses");
        fs::create_dir_all(&dest).map_err(|e| e.to_string())?;
        copy(&source, &dest.join(format!("{soname}.txt")))?;
    } else {
        eprintln!("Review redistribution notices for {soname}: no installed license found");
    }
    Ok(())
}

fn molten_vk(dir: Option<&Path>) -> Result<PathBuf, String> {
    let library = "libMoltenVK.dylib";
    if let Some(dir) = dir {
        return Ok(dir.join(library));
    }
    #[expect(
        clippy::disallowed_methods,
        reason = "SDK discovery only when --runtime-dir is absent"
    )]
    std::env::var_os("VULKAN_SDK")
        .map(|sdk| PathBuf::from(sdk).join("lib"))
        .into_iter()
        .chain([
            PathBuf::from("/opt/homebrew/lib"),
            PathBuf::from("/usr/local/lib"),
        ])
        .map(|dir| dir.join(library))
        .find(|path| path.is_file())
        .ok_or_else(|| format!("missing {library}, pass --runtime-dir with its directory"))
}

fn mac_app(
    target: &str,
    name: &str,
    title: &str,
    root: &Path,
    binary: &Path,
    runtime_dir: Option<&Path>,
) -> Result<(), String> {
    let app = root.join(format!("{title}.app"));
    let contents = app.join("Contents");
    let library = molten_vk(runtime_dir)?;
    let arch = if target.starts_with("aarch64-") {
        "arm64"
    } else {
        "x86_64"
    };
    run(Command::new("lipo")
        .arg(&library)
        .args(["-verify_arch", arch]))?;
    for dir in ["MacOS", "Frameworks", "Resources"] {
        fs::create_dir_all(contents.join(dir))
            .map_err(|e| format!("{}: {e}", contents.display()))?;
    }
    copy(binary, &contents.join("MacOS").join(name))?;
    let bundled = contents.join("Frameworks/libMoltenVK.dylib");
    copy(&library, &bundled)?;
    let id = name.replace(['_', '.'], "-");
    let display = title
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    let plist = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleExecutable</key><string>{name}</string>
<key>CFBundleIdentifier</key><string>games.genos.{id}</string>
<key>CFBundleName</key><string>{display}</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleVersion</key><string>1</string>
<key>NSHighResolutionCapable</key><true/>
</dict></plist>
"#
    );
    fs::write(contents.join("Info.plist"), plist).map_err(|e| format!("Info.plist: {e}"))?;
    for item in [&bundled, &app] {
        run(Command::new("codesign")
            .args(["--force", "--sign", "-"])
            .arg(item))?;
    }
    Ok(())
}
