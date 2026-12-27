use super::{Options, Result, Unavailable};
use std::{
    io::Write,
    process::{Command, Stdio},
};

fn origin(url: &str) -> bool {
    let Some((scheme, address)) = url.split_once("://") else {
        return false;
    };
    let authority = address.split('/').next().unwrap_or_default();
    let (host, port) = authority.split_once(':').unwrap_or((authority, "443"));
    if host.is_empty()
        || !host
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b".-".contains(&c))
        || port.parse::<u16>().is_err()
    {
        return false;
    }
    scheme == "https"
        || scheme == "http" && (host == "127.0.0.1" || host.eq_ignore_ascii_case("localhost"))
}

pub(super) fn labels(opts: &Options) -> Result<Vec<String>> {
    let fail = |reason: &str| Unavailable(format!("pull request metadata failed ({reason})"));
    let pull = opts
        .pull
        .filter(|n| *n > 0)
        .ok_or_else(|| fail("no pull number"))?;
    if opts.repo.split('/').count() != 2
        || !opts.repo.split('/').all(|part| {
            !part.is_empty()
                && part
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b".-_".contains(&c))
        })
    {
        return Err(fail("repository must be owner/name"));
    }
    if !origin(&opts.api) {
        return Err(fail("api base is not https"));
    }
    let token = ["GITHUB_TOKEN", "GH_TOKEN"]
        .into_iter()
        .filter_map(|key| std::env::var(key).ok())
        .find(|s| !s.trim().is_empty())
        .ok_or_else(|| fail("no token"))?;
    if token.trim().contains(['\r', '\n']) {
        return Err(fail("invalid token"));
    }
    let url = format!(
        "{}/repos/{}/pulls/{pull}",
        opts.api.trim_end_matches('/'),
        opts.repo
    );
    // Pass the bearer token on stdin so it never appears in command lines or errors.
    let mut child = Command::new("curl")
        .args([
            "-q",
            "--silent",
            "--globoff",
            "--max-time",
            "20",
            "--header",
            "@-",
            "--header",
            "Accept: application/vnd.github+json",
            "--header",
            "X-GitHub-Api-Version: 2022-11-28",
            "--user-agent",
            "genos-baseline-growth",
            "--write-out",
            "\n%{http_code}",
            "--url",
            &url,
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|_| fail("curl unavailable"))?;
    writeln!(
        child.stdin.take().ok_or_else(|| fail("no stdin"))?,
        "Authorization: Bearer {}",
        token.trim()
    )
    .map_err(|_| fail("header error"))?;
    let out = child
        .wait_with_output()
        .map_err(|_| fail("request error"))?;
    if !out.status.success() {
        return Err(fail("request error"));
    }
    let text = std::str::from_utf8(&out.stdout).map_err(|_| fail("invalid response"))?;
    let (body, status) = text.rsplit_once('\n').ok_or_else(|| fail("no status"))?;
    if status != "200" {
        return Err(fail(&format!("HTTP {status}")));
    }
    let response = genos_json::parse(body).map_err(|_| fail("invalid JSON"))?;
    let labels = crate::array(&response, "labels").map_err(|_| fail("no labels"))?;
    labels
        .iter()
        .map(|item| {
            crate::field(item, "name")
                .ok()
                .filter(|s| !s.is_empty())
                .map(String::from)
                .ok_or_else(|| fail("bad label"))
        })
        .collect()
}
