//! Starts a CLI in a process group of its own, with a reduced environment,
//! and stops the whole group: an agent's commands (tests, builds…) go with
//! it.

use std::{collections::HashSet, path::Path, process::Stdio, time::Duration};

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

/// SIGTERM to the CLI's group and to the group of every process it started,
/// then SIGKILL to the same groups once the CLI is gone or the grace is over.
///
/// The groups are read from `/proc` while the CLI still runs: Codex starts its
/// sandboxed commands in a session of their own, out of the CLI's group, and
/// once the CLI exits nothing links them back to it. Signals go through
/// `kill(1)`: the workspace forbids unsafe code.
pub async fn stop(child: &mut Child) {
    let Some(pid) = child.id() else {
        return;
    };
    let groups = groups_of_tree(pid);
    for group in &groups {
        signal_group(*group, "TERM").await;
    }
    let _ = tokio::time::timeout(GRACE, child.wait()).await;
    for group in &groups {
        signal_group(*group, "KILL").await;
    }
    let _ = child.wait().await;
}

/// The process groups under a running CLI, its own first: to stop later
/// what it started, even once the CLI itself has exited.
pub fn groups_under(child: &Child) -> Vec<u32> {
    child.id().map(groups_of_tree).unwrap_or_default()
}

/// SIGKILL to each group that is still there.
pub async fn kill_groups(groups: &[u32]) {
    for group in groups {
        signal_group(*group, "KILL").await;
    }
}

/// The process group of `pid` and of all its descendants, `pid`'s first.
fn groups_of_tree(pid: u32) -> Vec<u32> {
    let mut groups = vec![pid];
    let mut seen = HashSet::new();
    let mut pending = vec![pid];
    while let Some(current) = pending.pop() {
        if !seen.insert(current) {
            continue;
        }
        for child in children(current) {
            if let Some(group) = process_group(child)
                && !groups.contains(&group)
            {
                groups.push(group);
            }
            pending.push(child);
        }
    }
    groups
}

fn children(pid: u32) -> Vec<u32> {
    let Ok(tasks) = std::fs::read_dir(format!("/proc/{pid}/task")) else {
        return Vec::new();
    };
    tasks
        .flatten()
        .filter_map(|task| std::fs::read_to_string(task.path().join("children")).ok())
        .flat_map(|list| {
            list.split_whitespace()
                .filter_map(|child| child.parse().ok())
                .collect::<Vec<u32>>()
        })
        .collect()
}

/// The fifth field of `/proc/<pid>/stat`, read after the command name, which
/// may itself hold spaces and parentheses.
fn process_group(pid: u32) -> Option<u32> {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    let (_, after_name) = stat.rsplit_once(')')?;
    after_name.split_whitespace().nth(2)?.parse().ok()
}

async fn signal_group(group: u32, signal: &str) {
    if let Err(error) = Command::new("kill")
        .args([&format!("-{signal}"), "--", &format!("-{group}")])
        .stderr(Stdio::null())
        .status()
        .await
    {
        tracing::warn!(%error, group, signal, "could not signal a process group");
    }
}

#[cfg(test)]
mod tests {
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

    /// Codex starts its sandboxed commands in a session of their own: they
    /// leave the CLI's group, yet stopping the CLI must stop them too.
    #[tokio::test]
    async fn stopping_a_cli_stops_the_commands_it_moved_to_another_session() {
        use tokio::io::{AsyncBufReadExt, BufReader};

        let mut child = command(Path::new("sh"), &std::env::temp_dir())
            .args(["-c", "setsid sleep 300 & echo $!; wait"])
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let stdout = child.stdout.take().unwrap();
        let line = BufReader::new(stdout)
            .lines()
            .next_line()
            .await
            .unwrap()
            .unwrap();
        let escaped: u32 = line.trim().parse().unwrap();
        // Let setsid take effect before reading the tree.
        tokio::time::sleep(Duration::from_millis(200)).await;
        assert_ne!(process_group(escaped), process_group(child.id().unwrap()));

        stop(&mut child).await;

        let alive = Command::new("kill")
            .args(["-0", &escaped.to_string()])
            .stderr(Stdio::null())
            .status()
            .await
            .unwrap();
        assert!(!alive.success(), "the command in its own session is gone");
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
