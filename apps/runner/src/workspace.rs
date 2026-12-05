//! A session's working copy: cloned on its first turn, kept for the next
//! ones, always on the session's branch. Git runs with the runner's own
//! credentials (SSH keys, credential helper): matos sends none.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    process::Output,
    sync::{Arc, Mutex, PoisonError},
    time::Duration,
};

use matos_runner_protocol::{CommitRef, Workspace};
use tokio::{process::Command, sync::OwnedMutexGuard};
use uuid::Uuid;

/// A git command that talks to the forge and takes longer is stopped.
pub const NETWORK_TIMEOUT: Duration = Duration::from_secs(300);

#[derive(Debug, thiserror::Error)]
pub enum WorkspaceError {
    #[error("git {command} failed: {stderr}")]
    Git { command: String, stderr: String },
    #[error("running git: {0}")]
    Io(#[from] std::io::Error),
    #[error("git {0} took too long and was stopped")]
    TimedOut(String),
}

/// Where every session's working copy lives.
#[derive(Debug, Clone)]
pub struct Sessions {
    root: PathBuf,
    /// One lock per session: its turns and integrations take its working
    /// copy one at a time.
    locks: Arc<Mutex<HashMap<Uuid, Arc<tokio::sync::Mutex<()>>>>>,
}

impl Sessions {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self {
            root: root.into(),
            locks: Arc::default(),
        }
    }

    /// Waits until nothing else works on the session's working copy.
    pub async fn lock(&self, session: Uuid) -> OwnedMutexGuard<()> {
        let lock = Arc::clone(
            self.locks
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .entry(session)
                .or_default(),
        );
        lock.lock_owned().await
    }

    pub fn repository(&self, session: Uuid) -> PathBuf {
        self.root
            .join("sessions")
            .join(session.to_string())
            .join("repo")
    }

    /// The session's working copy on its branch: cloned from the base branch
    /// the first time, reused as it is afterwards, uncommitted work included.
    pub async fn prepare(
        &self,
        session: Uuid,
        workspace: &Workspace,
    ) -> Result<PathBuf, WorkspaceError> {
        let repository = self.repository(session);
        if !repository.join(".git").exists() {
            if let Some(parent) = repository.parent() {
                tokio::fs::create_dir_all(parent).await?;
            }
            git(
                None,
                &[
                    "clone",
                    "--branch",
                    &workspace.base_branch,
                    "--",
                    &workspace.repository,
                    &repository.to_string_lossy(),
                ],
            )
            .await?;
        }
        if current_branch(&repository).await?.as_deref() != Some(workspace.branch.as_str()) {
            let exists = git(
                Some(&repository),
                &[
                    "rev-parse",
                    "--verify",
                    "--quiet",
                    &format!("refs/heads/{}", workspace.branch),
                ],
            )
            .await
            .is_ok();
            let mut switch = vec!["switch"];
            if !exists {
                switch.push("-c");
            }
            switch.push(&workspace.branch);
            git(Some(&repository), &switch).await?;
        }
        Ok(repository)
    }
}

/// The branch's head, or `None` in a repository without a commit yet.
pub async fn head(repository: &Path) -> Result<Option<String>, WorkspaceError> {
    match git(
        Some(repository),
        &["rev-parse", "--verify", "--quiet", "HEAD"],
    )
    .await
    {
        Ok(sha) => Ok(Some(sha)),
        Err(WorkspaceError::Git { .. }) => Ok(None),
        Err(error) => Err(error),
    }
}

/// The commits after `since` on the current branch, oldest first.
pub async fn commits_since(
    repository: &Path,
    since: Option<&str>,
) -> Result<Vec<CommitRef>, WorkspaceError> {
    let range = match since {
        Some(since) => format!("{since}..HEAD"),
        None => "HEAD".to_owned(),
    };
    let log = git(
        Some(repository),
        &["log", "--reverse", "--format=%H%x1f%s", &range],
    )
    .await?;
    Ok(log
        .lines()
        .filter_map(|line| line.split_once('\u{1f}'))
        .map(|(sha, subject)| CommitRef {
            sha: sha.to_owned(),
            subject: subject.to_owned(),
        })
        .collect())
}

/// Whether the working copy has changes not committed, untracked files
/// included.
pub async fn is_dirty(repository: &Path) -> Result<bool, WorkspaceError> {
    Ok(!git(Some(repository), &["status", "--porcelain"])
        .await?
        .is_empty())
}

/// Where the session branch left `base_branch`, as the clone knows it; the
/// base branch's name when git cannot tell.
pub async fn fork_point(repository: &Path, base_branch: &str) -> String {
    for base in [format!("origin/{base_branch}"), base_branch.to_owned()] {
        if let Ok(sha) = git(Some(repository), &["merge-base", &base, "HEAD"]).await
            && !sha.is_empty()
        {
            return sha;
        }
    }
    format!("origin/{base_branch}")
}

/// Puts the working copy back on `branch` at `head`, as it was, and drops
/// what was added since: what a reviewer must not have left behind.
pub async fn restore(repository: &Path, branch: &str, head: &str) -> Result<(), WorkspaceError> {
    git(
        Some(repository),
        &["checkout", "--force", "-B", branch, head],
    )
    .await?;
    git(Some(repository), &["clean", "-fd"]).await?;
    Ok(())
}

pub async fn current_branch(repository: &Path) -> Result<Option<String>, WorkspaceError> {
    match git(
        Some(repository),
        &["symbolic-ref", "--quiet", "--short", "HEAD"],
    )
    .await
    {
        Ok(branch) => Ok(Some(branch)),
        Err(WorkspaceError::Git { .. }) => Ok(None),
        Err(error) => Err(error),
    }
}

pub async fn git(repository: Option<&Path>, args: &[&str]) -> Result<String, WorkspaceError> {
    let output = git_output(repository, args, None).await?;
    if !output.status.success() {
        return Err(WorkspaceError::Git {
            command: args.first().copied().unwrap_or_default().to_owned(),
            stderr: String::from_utf8_lossy(&output.stderr).trim().to_owned(),
        });
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

/// Git's whole output, failed or not; stopped past `timeout`.
pub async fn git_output(
    repository: Option<&Path>,
    args: &[&str],
    timeout: Option<Duration>,
) -> Result<Output, WorkspaceError> {
    let mut command = Command::new("git");
    if let Some(repository) = repository {
        command.arg("-C").arg(repository);
    }
    // Codex's sandbox lets the agent write `.git`, so that it can commit:
    // what it put there (hooks, an fsmonitor) must not run here, outside
    // the sandbox.
    command.args([
        "-c",
        "core.hooksPath=/dev/null",
        "-c",
        "core.fsmonitor=false",
    ]);
    command
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(std::process::Stdio::null())
        .kill_on_drop(true);
    let output = command.output();
    match timeout {
        None => Ok(output.await?),
        Some(timeout) => match tokio::time::timeout(timeout, output).await {
            Ok(output) => Ok(output?),
            Err(_) => Err(WorkspaceError::TimedOut(
                args.first().copied().unwrap_or_default().to_owned(),
            )),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A bare origin with one commit on `main`, in a fresh temporary folder.
    async fn origin() -> PathBuf {
        let root = std::env::temp_dir().join(format!("matos-runner-{}", Uuid::now_v7()));
        let seed = root.join("seed");
        tokio::fs::create_dir_all(&seed).await.unwrap();
        for args in [
            vec!["init", "--quiet", "--initial-branch", "main"],
            vec![
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@t",
                "commit",
                "--quiet",
                "--allow-empty",
                "-m",
                "first",
            ],
        ] {
            git(Some(&seed), &args).await.unwrap();
        }
        let bare = root.join("origin.git");
        git(
            None,
            &[
                "clone",
                "--quiet",
                "--bare",
                &seed.to_string_lossy(),
                &bare.to_string_lossy(),
            ],
        )
        .await
        .unwrap();
        bare
    }

    fn workspace(origin: &Path) -> Workspace {
        Workspace {
            repository: origin.to_string_lossy().into_owned(),
            base_branch: "main".into(),
            branch: "matos/12-parser".into(),
        }
    }

    #[tokio::test]
    async fn a_session_is_cloned_once_then_reused_on_its_branch() {
        let origin = origin().await;
        let sessions = Sessions::new(origin.parent().unwrap().join("runner"));
        let session = Uuid::now_v7();

        let repository = sessions
            .prepare(session, &workspace(&origin))
            .await
            .unwrap();
        assert_eq!(
            current_branch(&repository).await.unwrap().as_deref(),
            Some("matos/12-parser")
        );
        let before = head(&repository).await.unwrap();
        tokio::fs::write(repository.join("work.txt"), "en cours")
            .await
            .unwrap();
        git(Some(&repository), &["add", "work.txt"]).await.unwrap();
        git(
            Some(&repository),
            &[
                "-c",
                "user.name=a",
                "-c",
                "user.email=a@a",
                "commit",
                "--quiet",
                "-m",
                "feat: parse",
            ],
        )
        .await
        .unwrap();

        let again = sessions
            .prepare(session, &workspace(&origin))
            .await
            .unwrap();

        assert_eq!(again, repository);
        let commits = commits_since(&again, before.as_deref()).await.unwrap();
        assert_eq!(commits.len(), 1);
        assert_eq!(commits[0].subject, "feat: parse");
    }

    #[tokio::test]
    async fn the_hooks_of_a_working_copy_never_run_in_the_runner() {
        let origin = origin().await;
        let sessions = Sessions::new(origin.parent().unwrap().join("runner"));
        let session = Uuid::now_v7();
        let repository = sessions
            .prepare(session, &workspace(&origin))
            .await
            .unwrap();
        let ran = repository.parent().unwrap().join("hook-ran");
        let hook = repository.join(".git/hooks/post-checkout");
        tokio::fs::write(&hook, format!("#!/bin/sh\ntouch '{}'\n", ran.display()))
            .await
            .unwrap();
        let mut permissions = tokio::fs::metadata(&hook).await.unwrap().permissions();
        std::os::unix::fs::PermissionsExt::set_mode(&mut permissions, 0o755);
        tokio::fs::set_permissions(&hook, permissions)
            .await
            .unwrap();
        git(Some(&repository), &["switch", "--quiet", "main"])
            .await
            .unwrap();

        sessions
            .prepare(session, &workspace(&origin))
            .await
            .unwrap();

        assert!(!ran.exists(), "the post-checkout hook ran");
    }

    #[tokio::test]
    async fn a_missing_base_branch_is_a_git_error() {
        let origin = origin().await;
        let sessions = Sessions::new(origin.parent().unwrap().join("runner"));
        let mut wanted = workspace(&origin);
        wanted.base_branch = "nope".into();

        let refused = sessions.prepare(Uuid::now_v7(), &wanted).await.unwrap_err();

        assert!(matches!(refused, WorkspaceError::Git { .. }));
    }
}
