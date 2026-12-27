#![cfg(unix)]
use genos_tools::{root, Result};
use std::{
    fs,
    os::unix::fs::{symlink, PermissionsExt},
    path::Path,
    process::{Command, Output},
};
// Serialize fork/exec with writes of temporary executables. A concurrent fork
// can inherit a writable descriptor until exec and cause Linux ETXTBSY.
static HOOK_TEST: std::sync::Mutex<()> = std::sync::Mutex::new(());
const HOOK: &str = "scripts/hooks/pre-push";
const LINT: &str = "scripts/lint.sh";
const INSTALL: &str = "scripts/install-git-hooks.sh";
const MARK: &str = "# genos-engine: pre-push lint";
const PRE: &str = ".git/hooks/pre-push";
fn write(path: &Path, text: &str) -> Result<()> {
    fs::write(path, text)?;
    fs::set_permissions(path, fs::Permissions::from_mode(0o755))?;
    Ok(())
}
fn run(d: &Path, cmd: &str, args: &[&str]) -> Result<Output> {
    Ok(Command::new(cmd)
        .current_dir(d)
        .args(args)
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .output()?)
}
fn ok(d: &Path, cmd: &str, args: &[&str]) -> Result<()> {
    let out = run(d, cmd, args)?;
    assert!(out.status.success(), "{out:?}");
    Ok(())
}
fn repo() -> Result<tempfile::TempDir> {
    let temp = tempfile::tempdir()?;
    let d = temp.path();
    ok(d, "git", &["init", "-q"])?;
    fs::create_dir_all(d.join("scripts/hooks"))?;
    for file in [INSTALL, HOOK] {
        fs::copy(root().join(file), d.join(file))?;
    }
    write(&d.join(LINT), "#!/bin/sh\necho LINT\n")?;
    Ok(temp)
}
#[test]
fn real_hook_propagates_failure() -> Result<()> {
    let _lock = HOOK_TEST.lock().map_err(|_| "hook test panicked")?;
    let tmp = repo()?;
    let d = tmp.path();
    let code = fs::read_to_string(d.join(HOOK))?;
    assert!(code.contains(LINT) && code.contains("CI remains the authority"));
    fs::remove_file(d.join(LINT))?;
    let missing = run(d, HOOK, &[])?;
    assert_eq!(missing.status.code(), Some(1));
    assert!(String::from_utf8(missing.stderr)?.contains("missing"));
    fs::copy(root().join(LINT), d.join(LINT))?;
    assert!(fs::read_to_string(d.join(LINT))?.contains("cargo deny check"));
    let direct = run(d, LINT, &[])?;
    assert!(!direct.status.success());
    let via = run(d, HOOK, &[])?;
    assert_eq!(direct.status, via.status);
    assert!(String::from_utf8(via.stderr)?.contains("Cargo.toml"));
    Ok(())
}
#[test]
fn install_twice_preserves_hooks_and_stops_on_failure() -> Result<()> {
    let _lock = HOOK_TEST.lock().map_err(|_| "hook test panicked")?;
    for existing in [false, true] {
        let tmp = repo()?;
        let d = tmp.path();
        let path = d.join(PRE);
        let neighbor = d.join(".git/hooks/commit-msg");
        fs::write(&neighbor, "leave")?;
        let sample = d.join(".git/hooks/pre-push.sample");
        let before = fs::read(&sample).ok();
        if existing {
            write(&path, "#!/bin/sh\necho USER_HOOK\n")?;
        }
        ok(d, INSTALL, &[])?;
        let text = fs::read_to_string(&path)?;
        assert_eq!(text.matches(MARK).count(), 1);
        assert!(text.contains("show-toplevel") && !text.contains(&*d.to_string_lossy()));
        ok(d, INSTALL, &[])?;
        assert_eq!(fs::read_to_string(&path)?, text);
        assert_eq!(fs::read_to_string(neighbor)?, "leave");
        assert_eq!(fs::read(sample).ok(), before);
        let out = run(d, PRE, &[])?;
        assert!(out.status.success());
        assert_eq!(
            String::from_utf8(out.stdout)?,
            if existing {
                "LINT\nUSER_HOOK\n"
            } else {
                "LINT\n"
            }
        );
        write(&d.join(LINT), "#!/bin/sh\necho LINT\nexit 4\n")?;
        let failed = run(d, PRE, &[])?;
        assert_eq!(failed.status.code(), Some(4));
        assert_eq!(failed.stdout, b"LINT\n");
    }
    Ok(())
}
#[test]
fn custom_hooks_and_self_install() -> Result<()> {
    let _lock = HOOK_TEST.lock().map_err(|_| "hook test panicked")?;
    for dir in ["scripts/hooks", "custom"] {
        let tmp = repo()?;
        let d = tmp.path();
        ok(d, "git", &["config", "core.hooksPath", dir])?;
        fs::create_dir_all(d.join(dir))?;
        let neighbor = d.join(dir).join("commit-msg");
        fs::write(&neighbor, "leave")?;
        for _ in 0..2 {
            ok(d, INSTALL, &[])?;
        }
        assert!(!d.join(PRE).exists());
        assert_eq!(fs::read_to_string(neighbor)?, "leave");
        assert_eq!(fs::read(d.join(HOOK))?, fs::read(root().join(HOOK))?);
        if dir == "custom" {
            assert_eq!(
                fs::read_to_string(d.join("custom/pre-push"))?
                    .matches(MARK)
                    .count(),
                1
            );
        }
    }
    Ok(())
}
#[test]
fn binary_original_and_dispatch_links() -> Result<()> {
    let _lock = HOOK_TEST.lock().map_err(|_| "hook test panicked")?;
    for (dispatch, existing, binary) in [
        (false, false, true),
        (true, false, true),
        (true, false, false),
        (true, true, false),
    ] {
        let tmp = repo()?;
        let d = tmp.path();
        let h = d.join("cursor-hooks");
        let dest = h.join("pre-push");
        let dispatcher = h.join(".dispatcher");
        let script = "#!/bin/sh\nexec .git/hooks/pre-push\n";
        if dispatch {
            ok(d, "git", &["config", "core.hooksPath", "cursor-hooks"])?;
            fs::create_dir(&h)?;
            fs::write(
                h.join(".cursor-original-hooks-path"),
                d.join(".git/hooks").as_os_str().as_encoded_bytes(),
            )?;
            write(&dispatcher, script)?;
            symlink(".dispatcher", h.join("commit-msg"))?;
            if existing {
                symlink(".dispatcher", &dest)?;
            }
        }
        if binary {
            let bytes = b"#!/bin/sh\n\0echo leave\n";
            fs::write(d.join(PRE), bytes)?;
            let out = run(d, INSTALL, &[])?;
            assert!(!out.status.success());
            assert!(String::from_utf8(out.stderr)?.contains("not a text hook"));
            assert_eq!(fs::read(d.join(PRE))?, bytes);
            assert!(!dest.is_symlink());
        } else {
            write(&d.join(LINT), "#!/bin/sh\necho LINT\nexit 9\n")?;
            for _ in 0..2 {
                ok(d, INSTALL, &[])?;
            }
            assert_eq!(fs::read_to_string(dispatcher)?, script);
            for name in ["commit-msg", "pre-push"] {
                assert_eq!(fs::read_link(h.join(name))?, Path::new(".dispatcher"));
            }
            assert_eq!(fs::read_to_string(d.join(PRE))?.matches(MARK).count(), 1);
            let out = run(d, "cursor-hooks/pre-push", &[])?;
            assert_eq!(out.status.code(), Some(9));
            assert_eq!(out.stdout, b"LINT\n");
        }
    }
    Ok(())
}
