//! What the runner finds of each CLI on its machine. It reads the CLI's
//! version and whether it is signed in, never its credentials.

use std::{
    path::Path,
    process::{Output, Stdio},
    time::Duration,
};

use matos_runner_protocol::{Harness, HarnessInfo};
use serde_json::Value;
use tokio::process::Command;

const PROBE_TIMEOUT: Duration = Duration::from_secs(15);

pub async fn claude(binary: &Path) -> Option<HarnessInfo> {
    let version = probe(binary, &["--version"]).await?;
    let signed_in = probe(binary, &["auth", "status", "--json"])
        .await
        .and_then(|status| serde_json::from_str::<Value>(&status).ok())
        .and_then(|status| status["loggedIn"].as_bool());
    Some(HarnessInfo {
        harness: Harness::Claude,
        version: version.split_whitespace().next().map(str::to_owned),
        signed_in,
    })
}

pub async fn codex(binary: &Path) -> Option<HarnessInfo> {
    // `codex-cli 0.174.0`
    let version = probe(binary, &["--version"]).await?;
    // Exits 0 with `Logged in using …`, 1 with `Not logged in`, on stderr.
    let signed_in =
        run(binary, &["login", "status"])
            .await
            .and_then(|output| match output.status.code() {
                Some(0) => Some(true),
                _ if String::from_utf8_lossy(&output.stderr).contains("Not logged in")
                    || String::from_utf8_lossy(&output.stdout).contains("Not logged in") =>
                {
                    Some(false)
                }
                _ => None,
            });
    Some(HarnessInfo {
        harness: Harness::Codex,
        version: version.split_whitespace().last().map(str::to_owned),
        signed_in,
    })
}

/// The CLI's output, or `None` when it is missing, fails or hangs.
async fn probe(binary: &Path, args: &[&str]) -> Option<String> {
    let output = run(binary, args).await?;
    output
        .status
        .success()
        .then(|| String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

/// The CLI's exit and output, or `None` when it is missing or hangs.
async fn run(binary: &Path, args: &[&str]) -> Option<Output> {
    tokio::time::timeout(
        PROBE_TIMEOUT,
        Command::new(binary)
            .args(args)
            .stdin(Stdio::null())
            .kill_on_drop(true)
            .output(),
    )
    .await
    .ok()?
    .ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_missing_cli_is_not_announced() {
        assert!(claude(Path::new("/nonexistent/claude")).await.is_none());
        assert!(codex(Path::new("/nonexistent/codex")).await.is_none());
    }

    /// A fake `codex` answering the probes as codex-cli 0.174.0 does.
    async fn fake_codex(signed_in: bool) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("matos-runner-{}", uuid::Uuid::now_v7()));
        tokio::fs::create_dir_all(&dir).await.unwrap();
        let script = dir.join("codex");
        let status = if signed_in {
            "echo 'Logged in using ChatGPT' >&2; exit 0"
        } else {
            "echo 'Not logged in' >&2; exit 1"
        };
        tokio::fs::write(
            &script,
            format!(
                "#!/bin/sh\ncase \"$1\" in\n--version) echo 'codex-cli 0.174.0' ;;\nlogin) {status} ;;\n*) exit 2 ;;\nesac\n"
            ),
        )
        .await
        .unwrap();
        let mut permissions = tokio::fs::metadata(&script).await.unwrap().permissions();
        std::os::unix::fs::PermissionsExt::set_mode(&mut permissions, 0o755);
        tokio::fs::set_permissions(&script, permissions)
            .await
            .unwrap();
        script
    }

    #[tokio::test]
    async fn codex_is_announced_with_its_version_and_sign_in() {
        let signed_in = codex(&fake_codex(true).await).await.unwrap();
        assert_eq!(
            signed_in,
            HarnessInfo {
                harness: Harness::Codex,
                version: Some("0.174.0".into()),
                signed_in: Some(true),
            }
        );
        let signed_out = codex(&fake_codex(false).await).await.unwrap();
        assert_eq!(signed_out.signed_in, Some(false));
    }
}
