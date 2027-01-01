use super::{additions, owner, LABEL};
use crate::{output, tests::Temp, ROOT};
use std::{
    fs,
    io::{BufRead, BufReader, Write},
    net::TcpListener,
    path::Path,
    process::Command,
};

const FILE: &str = "lint/lossy-cast-baseline.txt";
const OWNED: &str = "# owner: Ada Lovelace — counted GPU size\na.rs 2\n";

fn git(dir: &Path, args: &[&str]) -> String {
    output(
        Command::new("git")
            .current_dir(dir)
            .args([
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@example.com",
                "-c",
                "commit.gpgsign=false",
                "-c",
                "core.hooksPath=/dev/null",
            ])
            .args(args),
    )
    .unwrap()
    .trim()
    .into()
}

fn commit(dir: &Path, files: &[(&str, &str)]) -> String {
    for (name, text) in files {
        let path = dir.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    git(dir, &["add", "-A"]);
    git(dir, &["commit", "-qm", "sample"]);
    git(dir, &["rev-parse", "HEAD"])
}

fn repo() -> (Temp, String) {
    let dir = Temp::new();
    git(&dir.0, &["init", "-q", "-b", "main"]);
    let base = commit(&dir.0, &[(FILE, "a.rs 1\n")]);
    (dir, base)
}

fn gate(dir: &Path, base: &str, head: &str) -> Command {
    let mut command = Command::new(env!("CI_BIN"));
    command
        .arg("baseline-growth")
        .arg("--cwd")
        .arg(dir)
        .args(["--base-sha", base, "--head-sha", head])
        .env_remove("GITHUB_TOKEN")
        .env_remove("GH_TOKEN")
        .env_remove("GENOS_BASELINE_GROWTH_LABEL");
    command
}

fn check(cmd: &mut Command, code: i32) -> String {
    let out = cmd.output().unwrap();
    assert_eq!(out.status.code(), Some(code), "{out:?}");
    String::from_utf8(if code == 0 { out.stdout } else { out.stderr }).unwrap()
}

#[test]
fn owner_applies_to_the_next_entry_only() {
    for invalid in [
        "",
        "# header",
        "# owner: — reason",
        "# owner: Ada —   ",
        "# Owner: Ada — note",
        "# owner: Ada - reason",
        "# owner: Ada – reason",
    ] {
        assert!(!owner(invalid));
    }
    let raises = additions(FILE, "", &format!("{OWNED}b 1\n# owner: Ada — note\n\nc 3")).unwrap();
    assert_eq!(
        raises.iter().map(|r| r.owned).collect::<Vec<_>>(),
        [true, false, false]
    );
    assert!(additions(FILE, "", "a 1 # reason").is_err());
}

#[test]
fn last_count_wins_including_reorders_deletions_renames_and_zero() {
    for file in [
        FILE,
        "lint/shader-magic-baseline.txt",
        "lint/max-file-size.txt",
    ] {
        let original = fs::read_to_string(Path::new(ROOT).join(file)).unwrap();
        let annotated = format!("# owner: Ada — annotation\n{original}");
        assert_eq!(
            crate::baseline::parse(&original).unwrap(),
            crate::baseline::parse(&annotated).unwrap()
        );
    }
    assert!(additions(FILE, "a 5\nb 2\nc 3\n", "b 2\na 7\na 4\nd 0")
        .unwrap()
        .is_empty());
    let raises = additions(FILE, "a 5\nb 1\n", "b 1\nb 2\nc 5").unwrap();
    assert_eq!(
        raises
            .iter()
            .map(|r| (r.path.as_str(), r.old, r.new))
            .collect::<Vec<_>>(),
        [("b", 1, 2), ("c", 0, 5)]
    );
}

#[test]
fn label_and_owner_are_both_required_and_explicit_label_wins() {
    let (temp, base) = repo();
    let dir = &temp.0;
    let unowned = commit(dir, &[(FILE, "a.rs 2")]);
    let fail = check(gate(dir, &base, &unowned).args(["--labels", ""]), 1);
    assert!(fail.contains("# owner:") && fail.contains("baseline-growth-approved"));
    assert!(check(gate(dir, &base, &unowned).args(["--labels", LABEL]), 1).contains("# owner:"));
    let head = commit(dir, &[(FILE, OWNED)]);
    check(gate(dir, &base, &head).args(["--labels", LABEL]), 0);
    check(gate(dir, &base, &head).args(["--labels", ""]), 1);
    check(
        gate(dir, &base, &head)
            .env("GENOS_BASELINE_GROWTH_LABEL", "other")
            .args(["--labels", "other"]),
        0,
    );
    check(
        gate(dir, &base, &head)
            .env("GENOS_BASELINE_GROWTH_LABEL", "other")
            .args(["--label", LABEL, "--labels", LABEL]),
        0,
    );
    check(
        gate(dir, &base, &head).args(["--label", "", "--labels", LABEL]),
        2,
    );
}

#[test]
fn raising_requires_a_separate_commit_lowering_does_not() {
    let (temp, base) = repo();
    let dir = &temp.0;
    let mixed = commit(dir, &[(FILE, OWNED), ("other.rs", "code")]);
    let problem = check(gate(dir, &base, &mixed).args(["--labels", LABEL]), 1);
    assert!(problem.contains("other.rs") && problem.contains("only baseline files"));
    let lower = commit(dir, &[(FILE, "a.rs 1"), ("other.rs", "less code")]);
    assert!(check(&mut gate(dir, &mixed, &lower), 0).contains("no added entries"));
    let raised = commit(dir, &[("lint/max-file-size.txt", OWNED)]);
    check(gate(dir, &mixed, &raised).args(["--labels", ""]), 1);
    check(gate(dir, &mixed, &raised).args(["--labels", LABEL]), 0);
}

#[test]
fn use_the_merge_base_and_pair_baselines_across_renames() {
    let (temp, base) = repo();
    let dir = &temp.0;
    let tip = commit(dir, &[(FILE, OWNED)]);
    git(dir, &["checkout", "-qb", "pr", &base]);
    let renamed = "lint/renamed-baseline.txt";
    fs::rename(dir.join(FILE), dir.join(renamed)).unwrap();
    let unchanged = commit(dir, &[]);
    check(&mut gate(dir, &tip, &unchanged), 0);
    let raised = commit(dir, &[(renamed, OWNED)]);
    check(gate(dir, &tip, &raised).args(["--labels", ""]), 1);
    check(gate(dir, &tip, &raised).args(["--labels", LABEL]), 0);
    fs::remove_file(dir.join(renamed)).unwrap();
    let rewritten = commit(dir, &[("lint/another-baseline.txt", "fresh 1")]);
    assert!(check(gate(dir, &raised, &rewritten).args(["--labels", ""]), 1).contains("fresh"));
    check(&mut gate(dir, "not-a-sha", &raised), 2);
    git(dir, &["checkout", "--orphan", "unrelated"]);
    let unrelated = commit(dir, &[(FILE, "new 1")]);
    assert!(check(&mut gate(dir, &unrelated, &raised), 2).contains("no merge base"));
}

#[test]
fn api_checks_status_and_label_shape_without_printing_secrets() {
    let (temp, base) = repo();
    let dir = &temp.0;
    let head = commit(dir, &[(FILE, OWNED)]);
    let api = || {
        let mut cmd = gate(dir, &base, &head);
        cmd.args(["--repo", "example/genos", "--pull", "7"]);
        cmd
    };
    assert!(check(&mut api(), 2).contains("no token"));
    for (status, body, code) in [
        (500, "sensitive-body", 2),
        (200, "bad-json", 2),
        (200, r##"{"body":"# owner: Ada — test"}"##, 2),
        (200, r#"{"labels":[{}]}"#, 2),
        (200, r#"{"labels":[]}"#, 1),
        (
            200,
            r#"{"labels":[{"name":"baseline-growth-approved"}]}"#,
            0,
        ),
    ] {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
            let lines: Vec<_> = BufReader::new(&socket)
                .lines()
                .map_while(|s| s.ok().filter(|s| !s.is_empty()))
                .collect();
            assert!(lines[0].starts_with("GET /repos/example/genos/pulls/7 "));
            assert!(lines
                .iter()
                .any(|s| s == "Authorization: Bearer test-token"));
            write!(
                socket,
                "HTTP/1.1 {status} Status\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )
            .unwrap();
        });
        let message = check(
            api()
                .env("GITHUB_TOKEN", "test-token")
                .env("NO_PROXY", "127.0.0.1")
                .args(["--api-base", &url]),
            code,
        );
        server.join().unwrap();
        assert!(!message.contains("test-token") && !message.contains("sensitive-body"));
        if status == 500 {
            assert!(message.contains("HTTP 500"));
        }
    }
    for url in ["http://127.0.0.1:1", "http://example.com"] {
        assert!(check(
            api()
                .env("GH_TOKEN", "test-token")
                .args(["--api-base", url]),
            2
        )
        .contains("Fail closed"));
    }
}

#[test]
fn trusted_workflow_only_runs_the_default_branch_gate() {
    let workflow =
        fs::read_to_string(Path::new(ROOT).join(".github/workflows/baseline-growth.yml")).unwrap();
    for expected in [
        "pull_request_target:",
        "contents: read",
        "pull-requests: read",
        "opened, synchronize, reopened, labeled, unlabeled, edited",
        "ref: ${{ github.sha }}",
        "fetch-depth: 0",
        "persist-credentials: true",
        "TRUSTED_SHA: ${{ github.sha }}",
        "BASE_SHA: ${{ github.event.pull_request.base.sha }}",
        "HEAD_SHA: ${{ github.event.pull_request.head.sha }}",
        "PR_NUMBER: ${{ github.event.pull_request.number }}",
        "--label baseline-growth-approved",
    ] {
        assert!(workflow.contains(expected), "{expected}");
    }
    for forbidden in [
        ": write",
        "ref: ${{ github.event.",
        "clone_url",
        "head.repo",
        "--labels",
        "pull_request.labels",
        "git checkout",
        "git switch",
        "continue-on-error",
        "\n        if:",
    ] {
        assert!(!workflow.contains(forbidden), "{forbidden}");
    }
    assert_eq!(workflow.matches("actions/checkout@").count(), 1);
    let (fetch, gate) = workflow
        .split_once("lint-baseline-growth-ci.sh fetch")
        .unwrap();
    assert!(!fetch.contains("github.token"));
    let (guard, run) = gate.split_once("lint-baseline-growth-ci.sh guard").unwrap();
    assert!(guard.contains("GITHUB_TOKEN: ${{ github.token }}"));
    let (_, run) = run
        .split_once("scripts/ci-tools.sh baseline-growth --self-test")
        .unwrap();
    assert!(run.contains("scripts/ci-tools.sh baseline-growth") && run.contains("--pull"));
}

#[test]
fn fetch_checks_event_head_and_never_executes_the_pull_head() {
    let (temp, base) = repo();
    let seed = &temp.0;
    for path in [
        "scripts/lint-baseline-growth-ci.sh",
        "scripts/ci-tools.sh",
        "scripts/ci-tools/main.rs",
        "scripts/ci-tools/growth.rs",
        "scripts/ci-tools/growth/api.rs",
        "scripts/rust-tools/src/baseline.rs",
        "crates/json/src/lib.rs",
    ] {
        let target = seed.join(path);
        fs::create_dir_all(target.parent().unwrap()).unwrap();
        fs::copy(Path::new(ROOT).join(path), target).unwrap();
    }
    let trusted = commit(seed, &[]);
    git(seed, &["checkout", "-qb", "old", &base]);
    let same = commit(seed, &[("scripts/ci-tools.sh", "touch untrusted-ran\n")]);
    let grown = commit(seed, &[(FILE, "a.rs 2")]);
    let owned = commit(seed, &[(FILE, OWNED)]);
    for (n, id) in [("9", &same), ("10", &grown), ("11", &owned)] {
        git(seed, &["update-ref", &format!("refs/pull/{n}/head"), id]);
    }
    let origin = Temp::new();
    let dir = &origin.0;
    git(dir, &["clone", "-qb", "main", seed.to_str().unwrap(), "."]);
    let guard = |mode: &str, pull: &str, head: &str| {
        let mut cmd = Command::new("bash");
        cmd.current_dir(dir)
            .args(["scripts/lint-baseline-growth-ci.sh", mode])
            .env("TRUSTED_SHA", &trusted)
            .env("PR_NUMBER", pull)
            .env("HEAD_SHA", head)
            .env("BASE_SHA", &base)
            .env("BASE_REF", "old");
        cmd
    };
    let refs = git(dir, &["show-ref"]);
    for (pull, head, labels, code) in [
        ("9", &same, "", 0),
        ("10", &grown, "", 1),
        ("11", &owned, LABEL, 0),
    ] {
        check(&mut guard("fetch", pull, head), 0);
        check(&mut guard("guard", pull, head), 0);
        check(gate(dir, &base, head).args(["--labels", labels]), code);
        assert_eq!(git(dir, &["rev-parse", "HEAD"]), trusted);
        assert_eq!(git(dir, &["show-ref"]), refs);
        assert!(!dir.join("untrusted-ran").exists());
    }
    check(&mut guard("fetch", "10", &same), 2);
    check(guard("fetch", "10", &grown).env("BASE_REF", "../bad"), 2);
    check(&mut guard("guard", "bad", &grown), 2);
    fs::remove_file(dir.join("scripts/ci-tools/growth.rs")).unwrap();
    assert!(check(&mut guard("guard", "10", &grown), 2).contains("no gate script"));
}

#[test]
fn optional_live_stack_175() {
    if std::env::var("GENOS_BASELINE_GROWTH_LIVE_STACK").as_deref() != Ok("1") {
        return;
    }
    let base = "c856b2c95ce59ff77fd4258174522e6c3441bb07";
    let head = "12f50a53b1f95f88441b3d4c6a02fd166ca614b3";
    let temp = Temp::new();
    let dir = &temp.0;
    git(dir, &["init", "-q"]);
    git(
        dir,
        &[
            "fetch",
            "--filter=blob:none",
            "--no-tags",
            "https://github.com/AnthonyPoschen/genos-engine.git",
            base,
            head,
        ],
    );
    check(gate(dir, base, head).args(["--labels", ""]), 0);
    git(dir, &["sparse-checkout", "set", "lint"]);
    git(dir, &["checkout", "-q", base]);
    let old = fs::read_to_string(dir.join(FILE)).unwrap();
    let denied = commit(dir, &[(FILE, &format!("{old}\nprobe.rs 1\n"))]);
    check(gate(dir, base, &denied).args(["--labels", ""]), 1);
    let allowed = commit(
        dir,
        &[(FILE, &format!("{old}\n# owner: Ada — probe\nprobe.rs 1\n"))],
    );
    check(gate(dir, base, &allowed).args(["--labels", LABEL]), 0);
}
