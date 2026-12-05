//! Starts a CLI in a process group of its own, with a reduced environment,
//! and stops the whole group: an agent's commands (tests, builds…) go with
//! it.

use std::{path::Path, time::Duration};

use tokio::process::{Child, Command};

/// What a CLI keeps from the runner's environment: enough to find its tools
/// and its own sign-in under `HOME`, nothing else. API keys in the runner's
/// environment never reach the agent, so a CLI uses its subscription.
const KEPT: &[&str] = &[
    "PATH", "HOME", "USER", "LOGNAME", "SHELL", "LANG", "LC_ALL", "TMPDIR",
];

/// How long a CLI has to stop on SIGTERM before SIGKILL.
const GRACE: Duration = Duration::from_secs(4);

pub fn command(program: &Path, cwd: &Path) -> Command {
    let mut command = Command::new(program);
    command.current_dir(cwd).env_clear();
    for name in KEPT {
        if let Some(value) = std::env::var_os(name) {
            command.env(name, value);
        }
    }
    command
        .env("GIT_TERMINAL_PROMPT", "0")
        .process_group(0)
        .kill_on_drop(true);
    command
}

/// SIGTERM to the CLI's whole group, then SIGKILL if it is still there.
/// Signals go through `kill(1)`: the workspace forbids unsafe code.
pub async fn stop(child: &mut Child) {
    let Some(pid) = child.id() else {
        return;
    };
    signal_group(pid, "TERM").await;
    if tokio::time::timeout(GRACE, child.wait()).await.is_err() {
        signal_group(pid, "KILL").await;
        let _ = child.wait().await;
    }
}

async fn signal_group(pid: u32, signal: &str) {
    let group = format!("-{pid}");
    if let Err(error) = Command::new("kill")
        .args([&format!("-{signal}"), "--", &group])
        .status()
        .await
    {
        tracing::warn!(%error, pid, signal, "could not signal the CLI's process group");
    }
}

#[cfg(test)]
mod tests {
    use std::process::Stdio;

    use super::*;

    #[tokio::test]
    async fn stopping_a_cli_stops_the_commands_it_started() {
        let cwd = std::env::temp_dir();
        let mut child = command(Path::new("sh"), &cwd)
            .args(["-c", "sleep 300 & sleep 300; wait"])
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        let pid = child.id().unwrap();

        stop(&mut child).await;

        let alive = Command::new("kill")
            .args(["-0", "--", &format!("-{pid}")])
            .stderr(Stdio::null())
            .status()
            .await
            .unwrap();
        assert!(!alive.success(), "the group is gone, children included");
    }

    #[tokio::test]
    async fn a_cli_sees_only_the_kept_part_of_the_runners_environment() {
        // Cargo sets CARGO_PKG_NAME for the test process: the CLI must not see it.
        assert!(std::env::var_os("CARGO_PKG_NAME").is_some());
        let output = command(Path::new("sh"), &std::env::temp_dir())
            .args(["-c", "echo \"${CARGO_PKG_NAME:-none} ${HOME:+home}\""])
            .output()
            .await
            .unwrap();
        assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "none home");
    }
}
