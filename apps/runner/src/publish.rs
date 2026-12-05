//! What leaves the runner: the session branch pushed to the forge after a
//! turn, and its integration into a target branch on request. Git runs with
//! the runner's own credentials (SSH keys, credential helper) and `gh` with
//! its own sign-in: matos holds no forge token on this path.
//!
//! Nothing talks to the forge from the working copy: the agent can write its
//! `.git`, and a `core.sshCommand`, a remote URL or a credential helper put
//! there would run or leak outside its sandbox. Each operation clones the
//! working copy into a scratch repository next to it, with no config of the
//! agent's, and works there against the URL matos sent.

use std::{
    path::{Path, PathBuf},
    process::{Output, Stdio},
};

use matos_runner_protocol::{IntegrationMode, PushReport, SessionIntegrate, SessionIntegrated};
use tokio::process::Command;

use crate::{
    guard,
    workspace::{self, NETWORK_TIMEOUT, WorkspaceError, git, git_output},
};

/// Where the scratch repository lives, next to the working copy.
const SCRATCH: &str = "publish";
/// The committer of a rebase when the runner's account has no git identity.
const FALLBACK_IDENTITY: [&str; 4] = [
    "-c",
    "user.name=matos runner",
    "-c",
    "user.email=runner@matos.invalid",
];

/// Why an operation stopped, as people read it.
type Refusal = String;

/// A clone of the working copy without the agent's config, whose `origin` is
/// the repository matos named.
struct Scratch {
    path: PathBuf,
}

impl Scratch {
    async fn open(work: &Path, repository: &str) -> Result<Self, Refusal> {
        let root = work
            .parent()
            .map_or_else(|| work.join(SCRATCH), |session| session.join(SCRATCH));
        let _ = tokio::fs::remove_dir_all(&root).await;
        let path = root.join("repo");
        let cloned = git(
            None,
            &[
                "clone",
                "--quiet",
                "--no-hardlinks",
                "--no-checkout",
                "--",
                &work.to_string_lossy(),
                &path.to_string_lossy(),
            ],
        )
        .await;
        let scratch = Self { path: root };
        if let Err(error) = cloned {
            return Err(format!("copie de la branche impossible : {error}"));
        }
        if let Err(error) = git(
            Some(&scratch.repo()),
            &["remote", "set-url", "origin", repository],
        )
        .await
        {
            return Err(format!("dépôt distant inutilisable : {error}"));
        }
        Ok(scratch)
    }

    fn repo(&self) -> PathBuf {
        self.path.join("repo")
    }

    async fn close(self) {
        let _ = tokio::fs::remove_dir_all(&self.path).await;
    }

    async fn git(&self, args: &[&str]) -> Result<String, WorkspaceError> {
        git(Some(&self.repo()), args).await
    }

    /// A git command that talks to the forge.
    async fn remote(&self, args: &[&str]) -> Result<Output, Refusal> {
        git_output(Some(&self.repo()), args, Some(NETWORK_TIMEOUT))
            .await
            .map_err(|error| error.to_string())
    }

    /// `origin/<branch>`, fresh from the forge.
    async fn fetch(&self, branch: &str) -> Result<String, Refusal> {
        let tracking = format!("refs/remotes/origin/{branch}");
        let fetched = self
            .remote(&[
                "fetch",
                "--quiet",
                "--no-tags",
                "origin",
                &format!("+refs/heads/{branch}:{tracking}"),
            ])
            .await?;
        if !fetched.status.success() {
            return Err(format!(
                "récupération de {branch} depuis la forge impossible : {}",
                stderr(&fetched)
            ));
        }
        Ok(tracking)
    }

    /// Pushes `sha` to `branch`, fast forward only.
    async fn push(&self, sha: &str, branch: &str, lease: Option<&str>) -> Result<(), Pushed> {
        let lease = lease.map(|lease| format!("--force-with-lease=refs/heads/{branch}:{lease}"));
        let refspec = format!("{sha}:refs/heads/{branch}");
        let mut args = vec!["push", "--porcelain"];
        if let Some(lease) = &lease {
            args.push(lease);
        }
        args.extend(["origin", refspec.as_str()]);
        let pushed = self.remote(&args).await.map_err(Pushed::Failed)?;
        if pushed.status.success() {
            return Ok(());
        }
        let said = format!(
            "{}\n{}",
            String::from_utf8_lossy(&pushed.stdout),
            String::from_utf8_lossy(&pushed.stderr)
        );
        if [
            "[rejected]",
            "non-fast-forward",
            "fetch first",
            "stale info",
        ]
        .iter()
        .any(|sign| said.contains(sign))
        {
            Err(Pushed::Diverged)
        } else {
            Err(Pushed::Failed(stderr(&pushed)))
        }
    }

    /// The guard on what `head` brings over `base`: `Err` when it blocks.
    async fn guard(&self, base: &str, head: &str) -> Result<(), Refusal> {
        let reasons = guard::check(&self.repo(), base, head)
            .await
            .map_err(|error| format!("garde-fou impossible à appliquer : {error}"))?;
        if reasons.is_empty() {
            Ok(())
        } else {
            Err(format!("bloqué par le garde-fou : {}", reasons.join(" ; ")))
        }
    }
}

enum Pushed {
    /// The forge's branch has commits the pushed one lacks.
    Diverged,
    Failed(String),
}

fn stderr(output: &Output) -> String {
    let mut text = String::from_utf8_lossy(&output.stderr).trim().to_owned();
    if text.is_empty() {
        text = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    }
    if text.is_empty() {
        text = output.status.to_string();
    }
    text
}

/// Pushes the session branch after a turn, once the guard let its changes
/// over `base_branch` through. Never forced: a branch that diverged on the
/// forge is reported, not overwritten.
pub async fn push_session(
    work: &Path,
    repository: &str,
    base_branch: &str,
    branch: &str,
) -> PushReport {
    let reason = push_checked(work, repository, base_branch, branch)
        .await
        .err();
    PushReport {
        branch: branch.to_owned(),
        pushed: reason.is_none(),
        reason,
    }
}

async fn push_checked(
    work: &Path,
    repository: &str,
    base_branch: &str,
    branch: &str,
) -> Result<(), Refusal> {
    let head = workspace::head(work)
        .await
        .map_err(|error| error.to_string())?
        .ok_or("la branche n'a aucun commit")?;
    let scratch = Scratch::open(work, repository).await?;
    let result = async {
        let base = scratch.fetch(base_branch).await?;
        scratch.guard(&base, &head).await?;
        push_branch(&scratch, &head, branch).await
    }
    .await;
    scratch.close().await;
    result
}

async fn push_branch(scratch: &Scratch, head: &str, branch: &str) -> Result<(), Refusal> {
    match scratch.push(head, branch, None).await {
        Ok(()) => Ok(()),
        Err(Pushed::Diverged) => Err(format!(
            "la branche {branch} a divergé sur la forge : rien n'a été poussé"
        )),
        Err(Pushed::Failed(error)) => Err(format!("push de {branch} refusé : {error}")),
    }
}

/// What a successful integration hands back.
struct Integrated {
    url: Option<String>,
    note: Option<String>,
    head: String,
}

/// Integrates the session branch as `job` asks. The working copy is left
/// as it was on failure, and moved onto the integrated branch after a
/// direct integration.
pub async fn integrate(work: &Path, job: &SessionIntegrate, gh: &Path) -> SessionIntegrated {
    let result = integrate_checked(work, job, gh).await;
    let (ok, url, reason, head) = match result {
        Ok(done) => (true, done.url, done.note, Some(done.head)),
        Err(reason) => (false, None, Some(reason), None),
    };
    SessionIntegrated {
        integration_id: job.integration_id,
        session_id: job.session_id,
        ok,
        mode: job.mode,
        url,
        reason,
        head,
    }
}

async fn integrate_checked(
    work: &Path,
    job: &SessionIntegrate,
    gh: &Path,
) -> Result<Integrated, Refusal> {
    if !work.join(".git").exists() {
        return Err("la copie de travail de la session n'existe pas sur ce runner".into());
    }
    let branch = workspace::current_branch(work)
        .await
        .map_err(|error| error.to_string())?;
    if branch.as_deref() != Some(job.branch.as_str()) {
        return Err(format!(
            "la copie de travail n'est pas sur la branche {} de la session",
            job.branch
        ));
    }
    let dirty = git(
        Some(work),
        &["status", "--porcelain", "--untracked-files=no"],
    )
    .await
    .map_err(|error| error.to_string())?;
    if !dirty.is_empty() {
        return Err("la copie de travail a des modifications non commitées : demandez à l'agent de les commiter, puis relancez l'intégration".into());
    }
    let head = workspace::head(work)
        .await
        .map_err(|error| error.to_string())?
        .ok_or("la branche n'a aucun commit")?;
    let scratch = Scratch::open(work, &job.repository).await?;
    let result = async {
        let target = scratch.fetch(&job.target_branch).await?;
        let ahead = scratch
            .git(&["rev-list", "--count", &format!("{target}..{head}")])
            .await
            .map_err(|error| error.to_string())?;
        if ahead == "0" {
            return Err(format!(
                "rien à intégrer : la branche ne contient aucun commit absent de {}",
                job.target_branch
            ));
        }
        match job.mode {
            IntegrationMode::Direct => direct(&scratch, work, job, &target, &head).await,
            IntegrationMode::PullRequest => pull_request(&scratch, job, &target, &head, gh).await,
        }
    }
    .await;
    scratch.close().await;
    result
}

/// Rebases on the target, guards, pushes to the target fast forward only,
/// then moves the session branch, on the forge and in the working copy, to
/// what was integrated.
async fn direct(
    scratch: &Scratch,
    work: &Path,
    job: &SessionIntegrate,
    target: &str,
    head: &str,
) -> Result<Integrated, Refusal> {
    let into = &job.target_branch;
    scratch
        .git(&["checkout", "--quiet", "--detach", head])
        .await
        .map_err(|error| error.to_string())?;
    let identity: &[&str] = if scratch.git(&["config", "user.email"]).await.is_ok() {
        &[]
    } else {
        &FALLBACK_IDENTITY
    };
    let rebased = git_output(
        Some(&scratch.repo()),
        &[identity, &["rebase", "--quiet", target]].concat(),
        None,
    )
    .await
    .map_err(|error| error.to_string())?;
    if !rebased.status.success() {
        let conflicts = scratch
            .git(&["diff", "--name-only", "--diff-filter=U"])
            .await
            .unwrap_or_default();
        let _ = scratch.git(&["rebase", "--abort"]).await;
        let files: Vec<&str> = conflicts.lines().take(10).collect();
        let listed = if files.is_empty() {
            String::new()
        } else {
            format!(" sur : {}", files.join(", "))
        };
        return Err(format!(
            "conflit avec {into}{listed}. Rien n'a été poussé : demandez à l'agent de rebaser sa branche sur origin/{into} et de résoudre les conflits, puis relancez l'intégration"
        ));
    }
    let merged = scratch
        .git(&["rev-parse", "HEAD"])
        .await
        .map_err(|error| error.to_string())?;
    scratch.guard(target, &merged).await?;
    match scratch.push(&merged, into, None).await {
        Ok(()) => {}
        Err(Pushed::Diverged) => {
            return Err(format!(
                "{into} a avancé pendant l'intégration : rien n'a été poussé, relancez l'intégration"
            ));
        }
        Err(Pushed::Failed(error)) => return Err(format!("push vers {into} refusé : {error}")),
    }
    let short = merged.get(..12).unwrap_or(&merged);
    let mut notes = vec![format!("intégrée dans {into} ({short}) après rebase")];
    // The rebase rewrote the session's commits: its branch on the forge is
    // replaced, but only if nobody else moved it since it was read.
    let session = &job.branch;
    let known = scratch
        .remote(&["ls-remote", "origin", &format!("refs/heads/{session}")])
        .await
        .ok()
        .filter(|listed| listed.status.success())
        .map(|listed| {
            String::from_utf8_lossy(&listed.stdout)
                .split_whitespace()
                .next()
                .unwrap_or_default()
                .to_owned()
        });
    let moved = match known {
        Some(lease) => scratch.push(&merged, session, Some(&lease)).await.is_ok(),
        None => false,
    };
    if !moved {
        notes.push(format!(
            "la branche {session} n'a pas pu être mise à jour sur la forge"
        ));
    }
    if !follow(scratch, work, into, &merged).await {
        notes.push(
            "la copie de travail n'a pas pu suivre : demandez à l'agent de la resynchroniser"
                .into(),
        );
    }
    Ok(Integrated {
        url: None,
        note: Some(notes.join(" ; ")),
        head: merged,
    })
}

/// The working copy continues from what was integrated: `origin/<target>`
/// and its branch move there, its uncommitted files kept.
async fn follow(scratch: &Scratch, work: &Path, target: &str, merged: &str) -> bool {
    if scratch
        .git(&["update-ref", "refs/heads/integrated", merged])
        .await
        .is_err()
    {
        return false;
    }
    let tracking = format!("refs/remotes/origin/{target}");
    let fetched = git(
        Some(work),
        &[
            "fetch",
            "--quiet",
            "--no-tags",
            &scratch.repo().to_string_lossy(),
            &format!("+refs/heads/integrated:{tracking}"),
        ],
    )
    .await;
    fetched.is_ok()
        && git(Some(work), &["reset", "--quiet", "--keep", &tracking])
            .await
            .is_ok()
}

/// Guards, pushes the session branch, then opens its pull request with
/// `gh`, or finds the one already open.
async fn pull_request(
    scratch: &Scratch,
    job: &SessionIntegrate,
    target: &str,
    head: &str,
    gh: &Path,
) -> Result<Integrated, Refusal> {
    scratch.guard(target, head).await?;
    push_branch(scratch, head, &job.branch).await?;
    let pushed = format!("la branche {} est poussée", job.branch);
    let found = run_gh(
        gh,
        &scratch.repo(),
        &[
            "pr",
            "list",
            "--head",
            &job.branch,
            "--base",
            &job.target_branch,
            "--state",
            "open",
            "--json",
            "url",
            "--jq",
            ".[0].url // empty",
        ],
    )
    .await
    .map_err(|reason| format!("{reason} ; {pushed}"))?;
    if let Some(url) = last_line(&found) {
        return Ok(Integrated {
            url: Some(url),
            note: Some("une pull request était déjà ouverte pour cette branche".into()),
            head: head.to_owned(),
        });
    }
    let created = run_gh(
        gh,
        &scratch.repo(),
        &[
            "pr",
            "create",
            "--base",
            &job.target_branch,
            "--head",
            &job.branch,
            "--title",
            &job.title,
            "--body",
            &job.body,
        ],
    )
    .await
    .map_err(|reason| format!("{reason} ; {pushed}"))?;
    match last_line(&created) {
        Some(url) => Ok(Integrated {
            url: Some(url),
            note: None,
            head: head.to_owned(),
        }),
        None => Err(format!(
            "gh n'a pas donné l'adresse de la pull request ; {pushed}"
        )),
    }
}

fn last_line(text: &str) -> Option<String> {
    text.lines()
        .map(str::trim)
        .rfind(|line| !line.is_empty())
        .map(str::to_owned)
}

/// Runs `gh` with the runner's own sign-in, in the scratch repository whose
/// `origin` names the forge's repository.
async fn run_gh(gh: &Path, cwd: &Path, args: &[&str]) -> Result<String, Refusal> {
    let mut command = Command::new(gh);
    command
        .args(args)
        .current_dir(cwd)
        .env("GH_PROMPT_DISABLED", "1")
        .env("GH_NO_UPDATE_NOTIFIER", "1")
        .env("NO_COLOR", "1")
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(Stdio::null())
        .kill_on_drop(true);
    let output = match tokio::time::timeout(NETWORK_TIMEOUT, command.output()).await {
        Err(_) => return Err("gh a mis trop de temps à répondre".into()),
        Ok(Err(error)) if error.kind() == std::io::ErrorKind::NotFound => {
            return Err(format!(
                "le mode pull request demande la CLI gh sur le runner, introuvable ({})",
                gh.display()
            ));
        }
        Ok(Err(error)) => return Err(format!("lancement de gh impossible : {error}")),
        Ok(Ok(output)) => output,
    };
    if !output.status.success() {
        return Err(format!(
            "gh a échoué : {}. gh doit être connecté à la forge du dépôt (GitHub) ; Gitea n'est pas encore pris en charge",
            stderr(&output)
        ));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

#[cfg(test)]
mod tests {
    use matos_runner_protocol::{RunnerId, Workspace};
    use uuid::Uuid;

    use super::*;
    use crate::workspace::Sessions;

    async fn run(cwd: &Path, args: &[&str]) -> String {
        let mut all = vec!["-c", "user.name=t", "-c", "user.email=t@t"];
        all.extend_from_slice(args);
        git(Some(cwd), &all)
            .await
            .unwrap_or_else(|error| panic!("git {args:?}: {error}"))
    }

    /// A bare origin with one commit on `main`, and a session's working
    /// copy on its branch, in a fresh temporary folder.
    struct World {
        root: PathBuf,
        origin: PathBuf,
        work: PathBuf,
        workspace: Workspace,
    }

    async fn world() -> World {
        let root = std::env::temp_dir().join(format!("matos-publish-{}", Uuid::now_v7()));
        let seed = root.join("seed");
        tokio::fs::create_dir_all(&seed).await.unwrap();
        run(&seed, &["init", "--quiet", "--initial-branch", "main"]).await;
        tokio::fs::write(seed.join("README.md"), "matos\n")
            .await
            .unwrap();
        run(&seed, &["add", "README.md"]).await;
        run(&seed, &["commit", "--quiet", "-m", "first"]).await;
        let origin = root.join("origin.git");
        git(
            None,
            &[
                "clone",
                "--quiet",
                "--bare",
                &seed.to_string_lossy(),
                &origin.to_string_lossy(),
            ],
        )
        .await
        .unwrap();
        let workspace = Workspace {
            repository: origin.to_string_lossy().into_owned(),
            base_branch: "main".into(),
            branch: "matos/abc".into(),
        };
        let work = Sessions::new(root.join("runner"))
            .prepare(Uuid::now_v7(), &workspace)
            .await
            .unwrap();
        World {
            root,
            origin,
            work,
            workspace,
        }
    }

    impl World {
        async fn commit(&self, file: &str, text: &str) -> String {
            let path = self.work.join(file);
            if let Some(parent) = path.parent() {
                tokio::fs::create_dir_all(parent).await.unwrap();
            }
            tokio::fs::write(&path, text).await.unwrap();
            run(&self.work, &["add", file]).await;
            run(
                &self.work,
                &["commit", "--quiet", "-m", &format!("add {file}")],
            )
            .await;
            run(&self.work, &["rev-parse", "HEAD"]).await
        }

        async fn on_origin(&self, branch: &str) -> Option<String> {
            git(
                Some(&self.origin),
                &[
                    "rev-parse",
                    "--verify",
                    "--quiet",
                    &format!("refs/heads/{branch}"),
                ],
            )
            .await
            .ok()
        }

        /// Someone else commits `file` on `main` of the origin.
        async fn advance_main(&self, file: &str, text: &str) {
            let other = self.root.join(format!("other-{}", Uuid::now_v7()));
            git(
                None,
                &[
                    "clone",
                    "--quiet",
                    &self.origin.to_string_lossy(),
                    &other.to_string_lossy(),
                ],
            )
            .await
            .unwrap();
            tokio::fs::write(other.join(file), text).await.unwrap();
            run(&other, &["add", file]).await;
            run(&other, &["commit", "--quiet", "-m", "elsewhere"]).await;
            run(&other, &["push", "--quiet", "origin", "main"]).await;
        }

        async fn push(&self) -> PushReport {
            push_session(
                &self.work,
                &self.workspace.repository,
                "main",
                &self.workspace.branch,
            )
            .await
        }

        fn job(&self, mode: IntegrationMode) -> SessionIntegrate {
            SessionIntegrate {
                integration_id: Uuid::now_v7(),
                session_id: Uuid::now_v7(),
                runner_id: RunnerId::try_from("poste".to_owned()).unwrap(),
                repository: self.workspace.repository.clone(),
                branch: self.workspace.branch.clone(),
                mode,
                target_branch: "main".into(),
                title: "Implémente le parser".into(),
                body: "Tâche matos".into(),
            }
        }

        async fn gh(&self, script: &str) -> PathBuf {
            let gh = self.root.join("bin/gh");
            tokio::fs::create_dir_all(gh.parent().unwrap())
                .await
                .unwrap();
            tokio::fs::write(&gh, script).await.unwrap();
            let mut permissions = tokio::fs::metadata(&gh).await.unwrap().permissions();
            std::os::unix::fs::PermissionsExt::set_mode(&mut permissions, 0o755);
            tokio::fs::set_permissions(&gh, permissions).await.unwrap();
            gh
        }

        async fn clean(&self) -> bool {
            run(&self.work, &["status", "--porcelain"]).await.is_empty()
                && !self.work.join(".git/rebase-merge").exists()
                && !self.work.parent().unwrap().join(SCRATCH).exists()
        }
    }

    #[tokio::test]
    async fn the_session_branch_is_pushed_once_the_guard_lets_it_through() {
        let world = world().await;
        let head = world.commit("src/parser.rs", "fn parse() {}\n").await;

        let report = world.push().await;

        assert_eq!(
            report,
            PushReport {
                branch: "matos/abc".into(),
                pushed: true,
                reason: None
            }
        );
        assert_eq!(world.on_origin("matos/abc").await, Some(head));
        assert!(world.clean().await, "the scratch repository is removed");
    }

    #[tokio::test]
    async fn the_guard_blocks_a_sensitive_path_and_nothing_is_pushed() {
        let world = world().await;
        world.commit("src/parser.rs", "fn parse() {}\n").await;
        world.commit("deploy/prod.yaml", "replicas: 3\n").await;

        let report = world.push().await;

        assert!(!report.pushed);
        let reason = report.reason.unwrap();
        assert!(
            reason.contains("chemin sensible : deploy/prod.yaml"),
            "{reason}"
        );
        assert_eq!(world.on_origin("matos/abc").await, None);
    }

    #[tokio::test]
    async fn the_guard_reads_the_base_branchs_matos_toml_not_the_sessions() {
        let world = world().await;
        world
            .commit(".matos.toml", "[guard]\nallow_paths = [\"deploy/\"]\n")
            .await;
        world.commit("deploy/prod.yaml", "replicas: 3\n").await;

        let report = world.push().await;

        assert!(!report.pushed);
        let reason = report.reason.unwrap();
        assert!(reason.contains("chemin sensible : .matos.toml"), "{reason}");
        assert!(
            reason.contains("chemin sensible : deploy/prod.yaml"),
            "{reason}"
        );
    }

    #[tokio::test]
    async fn a_branch_that_diverged_on_the_forge_is_reported_not_forced() {
        let world = world().await;
        world.commit("a.txt", "a\n").await;
        assert!(world.push().await.pushed);
        // The agent rewrote its last commit.
        run(
            &world.work,
            &["commit", "--quiet", "--amend", "-m", "rewritten"],
        )
        .await;
        let before = world.on_origin("matos/abc").await;

        let report = world.push().await;

        assert!(!report.pushed);
        assert!(report.reason.unwrap().contains("a divergé"));
        assert_eq!(world.on_origin("matos/abc").await, before);
    }

    #[tokio::test]
    async fn a_direct_integration_rebases_and_fast_forwards_the_target() {
        let world = world().await;
        world.commit("src/parser.rs", "fn parse() {}\n").await;
        assert!(world.push().await.pushed);
        world.advance_main("NOTES.md", "ailleurs\n").await;

        let integrated = integrate(
            &world.work,
            &world.job(IntegrationMode::Direct),
            Path::new("/nonexistent/gh"),
        )
        .await;

        assert!(integrated.ok, "{integrated:?}");
        let main = world.on_origin("main").await.unwrap();
        assert_eq!(integrated.head.as_deref(), Some(main.as_str()));
        assert_eq!(
            world.on_origin("matos/abc").await.as_deref(),
            Some(main.as_str()),
            "the session branch follows"
        );
        assert_eq!(run(&world.work, &["rev-parse", "HEAD"]).await, main);
        assert!(world.work.join("NOTES.md").exists(), "the copy follows");
        let log = git(Some(&world.origin), &["log", "--format=%s", "main"])
            .await
            .unwrap();
        assert_eq!(log, "add src/parser.rs\nelsewhere\nfirst");
        assert!(world.clean().await);

        let again = integrate(
            &world.work,
            &world.job(IntegrationMode::Direct),
            Path::new("/nonexistent/gh"),
        )
        .await;
        assert!(!again.ok);
        assert!(again.reason.unwrap().starts_with("rien à intégrer"));
    }

    #[tokio::test]
    async fn a_conflict_is_reported_and_leaves_everything_as_it_was() {
        let world = world().await;
        let head = world.commit("README.md", "matos, par l'agent\n").await;
        world
            .advance_main("README.md", "matos, par quelqu'un d'autre\n")
            .await;
        let main = world.on_origin("main").await;

        let integrated = integrate(
            &world.work,
            &world.job(IntegrationMode::Direct),
            Path::new("/nonexistent/gh"),
        )
        .await;

        assert!(!integrated.ok);
        let reason = integrated.reason.unwrap();
        assert!(
            reason.starts_with("conflit avec main sur : README.md"),
            "{reason}"
        );
        assert_eq!(world.on_origin("main").await, main);
        assert_eq!(run(&world.work, &["rev-parse", "HEAD"]).await, head);
        assert!(world.clean().await);
    }

    #[tokio::test]
    async fn a_direct_integration_is_guarded_too() {
        let world = world().await;
        world.commit("k8s/app.yaml", "kind: Deployment\n").await;
        let main = world.on_origin("main").await;

        let integrated = integrate(
            &world.work,
            &world.job(IntegrationMode::Direct),
            Path::new("/nonexistent/gh"),
        )
        .await;

        assert!(!integrated.ok);
        assert!(
            integrated
                .reason
                .unwrap()
                .contains("chemin sensible : k8s/app.yaml")
        );
        assert_eq!(world.on_origin("main").await, main);
    }

    #[tokio::test]
    async fn a_pull_request_needs_gh_on_the_runner() {
        let world = world().await;
        world.commit("src/parser.rs", "fn parse() {}\n").await;

        let integrated = integrate(
            &world.work,
            &world.job(IntegrationMode::PullRequest),
            Path::new("/nonexistent/gh"),
        )
        .await;

        assert!(!integrated.ok);
        let reason = integrated.reason.unwrap();
        assert!(
            reason.contains("demande la CLI gh sur le runner"),
            "{reason}"
        );
        assert!(
            reason.contains("la branche matos/abc est poussée"),
            "{reason}"
        );
    }

    #[tokio::test]
    async fn a_pull_request_is_opened_with_gh_or_found_open() {
        let world = world().await;
        let head = world.commit("src/parser.rs", "fn parse() {}\n").await;
        let calls = world.root.join("gh-calls");
        let gh = world
            .gh(&format!(
                "#!/bin/sh\nprintf '%s|' \"$@\" >> '{calls}'\necho >> '{calls}'\ncase \"$2\" in\n  list) if [ -f '{calls}.open' ]; then echo https://forge.example/pr/7; fi ;;\n  create) touch '{calls}.open'; echo 'Creating pull request'; echo https://forge.example/pr/7 ;;\nesac\n",
                calls = calls.display()
            ))
            .await;

        let opened = integrate(&world.work, &world.job(IntegrationMode::PullRequest), &gh).await;

        assert!(opened.ok, "{opened:?}");
        assert_eq!(opened.url.as_deref(), Some("https://forge.example/pr/7"));
        assert_eq!(opened.head.as_deref(), Some(head.as_str()));
        assert_eq!(world.on_origin("matos/abc").await, Some(head));
        let called = tokio::fs::read_to_string(&calls).await.unwrap();
        assert!(called.contains(
            "pr|create|--base|main|--head|matos/abc|--title|Implémente le parser|--body|Tâche matos|"
        ), "{called}");

        let found = integrate(&world.work, &world.job(IntegrationMode::PullRequest), &gh).await;
        assert!(found.ok);
        assert_eq!(found.url.as_deref(), Some("https://forge.example/pr/7"));
        assert!(found.reason.unwrap().contains("déjà ouverte"));
        let called = tokio::fs::read_to_string(&calls).await.unwrap();
        assert_eq!(called.matches("|create|").count(), 1);
    }

    #[tokio::test]
    async fn uncommitted_work_is_not_integrated() {
        let world = world().await;
        world.commit("a.txt", "a\n").await;
        tokio::fs::write(world.work.join("a.txt"), "changed\n")
            .await
            .unwrap();

        let integrated = integrate(
            &world.work,
            &world.job(IntegrationMode::Direct),
            Path::new("/nonexistent/gh"),
        )
        .await;

        assert!(!integrated.ok);
        assert!(integrated.reason.unwrap().contains("non commitées"));
    }
}
