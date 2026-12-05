//! What the runner finds of each CLI on its machine. It reads the CLI's
//! version and whether it is signed in, never its credentials.

use std::{path::Path, process::Stdio, time::Duration};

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

/// The CLI's output, or `None` when it is missing, fails or hangs.
async fn probe(binary: &Path, args: &[&str]) -> Option<String> {
    let output = tokio::time::timeout(
        PROBE_TIMEOUT,
        Command::new(binary)
            .args(args)
            .stdin(Stdio::null())
            .kill_on_drop(true)
            .output(),
    )
    .await
    .ok()?
    .ok()?;
    output
        .status
        .success()
        .then(|| String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_missing_cli_is_not_announced() {
        assert!(claude(Path::new("/nonexistent/claude")).await.is_none());
    }
}
