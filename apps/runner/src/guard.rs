//! The guard on a session branch's changes, checked before anything leaves
//! the runner: sensitive paths, size, and secrets in the added lines. A port
//! of the Kubernetes executor's `deploy/executor/guard.sh`, with its default
//! rules and the `[guard]` section of the repository's `.matos.toml`; the
//! runner does not depend on matos's core, so the rules live here too.

use std::{collections::BTreeSet, path::Path, sync::LazyLock};

use regex::Regex;
use serde::Deserialize;

use crate::workspace::{WorkspaceError, git};

/// Always denied unless `.matos.toml` allows them: a path ending in `/` is
/// a folder, anything else a pattern on the file's name.
pub const DEFAULT_DENY_PATHS: [&str; 13] = [
    ".github/workflows/",
    "deploy/",
    "charts/",
    "helm/",
    "terraform/",
    "k8s/",
    ".env*",
    "*.pem",
    "*.key",
    "id_rsa*",
    "*.p12",
    "credentials*",
    ".matos.toml",
];
pub const DEFAULT_MAX_FILES: u32 = 50;
pub const DEFAULT_MAX_LINES: u32 = 2000;
const CONFIG_PATH: &str = ".matos.toml";

/// The flags every diff of the guard takes: the working copy's own diff
/// drivers never run, and a rename counts as a deletion and an addition.
const DIFF: [&str; 4] = ["diff", "--no-ext-diff", "--no-textconv", "--no-renames"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Guard {
    deny_paths: Vec<String>,
    allow_paths: Vec<String>,
    max_files: u32,
    max_lines: u32,
}

#[derive(Debug, Default, Deserialize)]
struct RepositoryConfig {
    #[serde(default)]
    guard: GuardConfig,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct GuardConfig {
    #[serde(default)]
    allow_paths: Vec<String>,
    max_files: Option<u32>,
    max_lines: Option<u32>,
}

impl Default for Guard {
    fn default() -> Self {
        Self::from_config(&GuardConfig::default())
    }
}

impl Guard {
    fn from_config(config: &GuardConfig) -> Self {
        Self {
            deny_paths: DEFAULT_DENY_PATHS
                .iter()
                .map(|path| (*path).to_owned())
                .collect(),
            allow_paths: config
                .allow_paths
                .iter()
                .map(|path| path.trim().to_owned())
                .filter(|path| !path.is_empty())
                .collect(),
            max_files: config.max_files.unwrap_or(DEFAULT_MAX_FILES),
            max_lines: config.max_lines.unwrap_or(DEFAULT_MAX_LINES),
        }
    }

    /// The guard of a repository whose `.matos.toml` reads `text`; the
    /// defaults without one. An invalid file is an error: its rules are
    /// unknown, so nothing may leave.
    pub fn parse(text: Option<&str>) -> Result<Self, String> {
        let Some(text) = text else {
            return Ok(Self::default());
        };
        let config: RepositoryConfig = toml::from_str(text)
            .map_err(|error| format!("{CONFIG_PATH} invalide : {}", error.message()))?;
        Ok(Self::from_config(&config.guard))
    }

    pub fn denies(&self, path: &str) -> bool {
        if self
            .allow_paths
            .iter()
            .any(|allowed| path.starts_with(allowed.as_str()))
        {
            return false;
        }
        let name = path.rsplit('/').next().unwrap_or(path);
        self.deny_paths.iter().any(|denied| {
            if denied.ends_with('/') {
                path.starts_with(denied.as_str())
            } else {
                glob(denied, name)
            }
        })
    }

    /// Why the changes are blocked, given the files they touch, their size
    /// (`git diff --numstat`) and the diff itself (`git diff -U0`).
    pub fn reasons(&self, paths: &[String], numstat: &str, diff: &str) -> Vec<String> {
        let mut reasons: Vec<String> = paths
            .iter()
            .filter(|path| self.denies(path))
            .map(|path| format!("chemin sensible : {path}"))
            .collect();
        let (files, lines) = size(numstat);
        if files > u64::from(self.max_files) {
            reasons.push(format!(
                "trop de fichiers : {files} (maximum {})",
                self.max_files
            ));
        }
        if lines > u64::from(self.max_lines) {
            reasons.push(format!(
                "trop de lignes modifiées : {lines} (maximum {})",
                self.max_lines
            ));
        }
        reasons.extend(secrets(diff));
        reasons
    }
}

/// Checks the changes `head` brings over `base` (from their merge base), in
/// `repository`, with the guard of `base`'s `.matos.toml`: the branch cannot
/// loosen its own guard. Returns why they are blocked; empty when they may
/// leave.
pub async fn check(
    repository: &Path,
    base: &str,
    head: &str,
) -> Result<Vec<String>, WorkspaceError> {
    let config = git(
        Some(repository),
        &["show", &format!("{base}:{CONFIG_PATH}")],
    )
    .await
    .ok();
    let guard = match Guard::parse(config.as_deref()) {
        Ok(guard) => guard,
        Err(reason) => return Ok(vec![reason]),
    };
    let range = format!("{base}...{head}");
    let names = git(
        Some(repository),
        &[&DIFF[..], &["--name-only", "-z", &range]].concat(),
    )
    .await?;
    let paths: Vec<String> = names
        .split('\0')
        .filter(|path| !path.is_empty())
        .map(str::to_owned)
        .collect();
    let numstat = git(
        Some(repository),
        &[&DIFF[..], &["--numstat", &range]].concat(),
    )
    .await?;
    let diff = git(
        Some(repository),
        &[&DIFF[..], &["-U0", "--no-color", &range]].concat(),
    )
    .await?;
    Ok(guard.reasons(&paths, &numstat, &diff))
}

/// Files and changed lines in `git diff --numstat`; binary files count as
/// files without lines.
fn size(numstat: &str) -> (u64, u64) {
    numstat
        .lines()
        .filter(|line| !line.trim().is_empty())
        .fold((0, 0), |(files, lines), line| {
            let mut columns = line.split('\t');
            let added = columns.next().and_then(|n| n.parse::<u64>().ok());
            let deleted = columns.next().and_then(|n| n.parse::<u64>().ok());
            (files + 1, lines + added.unwrap_or(0) + deleted.unwrap_or(0))
        })
}

static SECRETS: LazyLock<Vec<(&'static str, Regex)>> = LazyLock::new(|| {
    [
        ("clé privée", r"-----BEGIN ([A-Z0-9]+ )*PRIVATE KEY-----"),
        (
            "jeton GitHub",
            r"gh[pousr]_[A-Za-z0-9]{36,}|github_pat_[A-Za-z0-9_]{22,}",
        ),
        ("clé d'accès AWS", r"AKIA[0-9A-Z]{16}"),
        ("clé Anthropic", r"sk-ant-[A-Za-z0-9_-]{20,}"),
        ("clé OpenAI", r"sk-proj-[A-Za-z0-9_-]{20,}|sk-[A-Za-z0-9]{32,}"),
        ("clé Google", r"AIza[0-9A-Za-z_-]{35}"),
        ("jeton Slack", r"xox[baprs]-[0-9A-Za-z-]{10,}"),
        (
            "mot de passe ou secret en dur",
            r#"(?i)[A-Za-z0-9_]*(password|passwd|secret)[A-Za-z0-9_]*["']?[[:space:]]*[=:][[:space:]]*["'][^"']{3,}["']"#,
        ),
    ]
    .into_iter()
    .filter_map(|(label, pattern)| Regex::new(pattern).ok().map(|regex| (label, regex)))
    .collect()
});

/// The secrets the diff adds, once per kind and file, as guard.sh reports
/// them.
fn secrets(diff: &str) -> Vec<String> {
    let mut found: BTreeSet<(usize, String)> = BTreeSet::new();
    let mut file = String::new();
    let mut header = false;
    for line in diff.lines() {
        if line.starts_with("diff --git ") {
            header = true;
            continue;
        }
        if line.starts_with("@@") {
            header = false;
            continue;
        }
        if header {
            if let Some(path) = line.strip_prefix("+++ ") {
                let path = path.trim_matches('"');
                file = path.strip_prefix("b/").unwrap_or(path).to_owned();
            }
            continue;
        }
        let Some(added) = line.strip_prefix('+') else {
            continue;
        };
        for (index, (_, regex)) in SECRETS.iter().enumerate() {
            if regex.is_match(added) {
                found.insert((index, file.clone()));
            }
        }
    }
    found
        .into_iter()
        .map(|(index, file)| format!("secret possible ({}) dans {file}", SECRETS[index].0))
        .collect()
}

/// A shell pattern on a file name: `*` is any run of characters, `?` any
/// one; anything else matches itself.
fn glob(pattern: &str, name: &str) -> bool {
    let pattern: Vec<char> = pattern.chars().collect();
    let name: Vec<char> = name.chars().collect();
    let (mut p, mut n) = (0, 0);
    let mut star: Option<(usize, usize)> = None;
    while n < name.len() {
        match pattern.get(p) {
            Some('*') => {
                star = Some((p, n));
                p += 1;
            }
            Some('?') => {
                p += 1;
                n += 1;
            }
            Some(c) if *c == name[n] => {
                p += 1;
                n += 1;
            }
            _ => match star {
                Some((star_p, star_n)) => {
                    p = star_p + 1;
                    n = star_n + 1;
                    star = Some((star_p, star_n + 1));
                }
                None => return false,
            },
        }
    }
    pattern[p..].iter().all(|c| *c == '*')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shell_pattern_matches_a_file_name() {
        assert!(glob(".env*", ".env"));
        assert!(glob(".env*", ".env.local"));
        assert!(glob("*.pem", "server.pem"));
        assert!(!glob("*.pem", "server.pem.txt"));
        assert!(glob("id_rsa*", "id_rsa.pub"));
        assert!(glob("a?c", "abc"));
        assert!(!glob(".matos.toml", "matos.toml"));
    }

    #[test]
    fn sensitive_paths_are_denied_unless_allowed() {
        let guard = Guard::default();
        assert!(guard.denies(".github/workflows/ci.yml"));
        assert!(guard.denies("deploy/executor/guard.sh"));
        assert!(guard.denies("config/.env.production"));
        assert!(guard.denies("certs/server.key"));
        assert!(guard.denies(".matos.toml"));
        assert!(!guard.denies("src/deploy/mod.rs"));
        assert!(!guard.denies("src/main.rs"));

        let allowed =
            Guard::parse(Some("[guard]\nallow_paths = [\".github/workflows/\"]\n")).unwrap();
        assert!(!allowed.denies(".github/workflows/ci.yml"));
        assert!(allowed.denies("deploy/x"));
    }

    #[test]
    fn the_repository_sets_the_limits_and_an_invalid_file_blocks() {
        let guard = Guard::parse(Some(
            "[guard]\nmax_files = 2\nmax_lines = 10\n\n[[companions]]\nrepository = \"a/b\"\n",
        ))
        .unwrap();
        let reasons = guard.reasons(
            &["a".into(), "b".into(), "c".into()],
            "5\t1\ta\n-\t-\tlogo.png\n4\t1\tc\n",
            "",
        );
        assert_eq!(
            reasons,
            [
                "trop de fichiers : 3 (maximum 2)",
                "trop de lignes modifiées : 11 (maximum 10)"
            ]
        );
        let refused = Guard::parse(Some("[guard]\nallow_path = []\n")).unwrap_err();
        assert!(refused.starts_with(".matos.toml invalide"), "{refused}");
    }

    #[test]
    fn secrets_in_added_lines_are_found_once_per_kind_and_file() {
        let diff = format!(
            "diff --git a/src/a.rs b/src/a.rs\n--- a/src/a.rs\n+++ b/src/a.rs\n@@ -1 +1,3 @@\n-let password = \"old-value\";\n+let token = \"ghp_{}\";\n+let db_password = \"hunter22\";\n+let other = \"ghp_{}\";\ndiff --git a/key b/key\nnew file mode 100644\n--- /dev/null\n+++ b/key\n@@ -0,0 +1 @@\n+-----BEGIN OPENSSH PRIVATE KEY-----\n",
            "a".repeat(36),
            "b".repeat(36)
        );
        assert_eq!(
            secrets(&diff),
            [
                "secret possible (clé privée) dans key",
                "secret possible (jeton GitHub) dans src/a.rs",
                "secret possible (mot de passe ou secret en dur) dans src/a.rs",
            ]
        );
        assert!(
            secrets("diff --git a/x b/x\n+++ b/x\n@@ -1 +0,0 @@\n-password = \"gone-now\"\n")
                .is_empty(),
            "a removed secret is not added"
        );
    }
}
