//! Local Git adapter backed by the system `git` executable.
//!
//! Using the system binary keeps the user's existing credential helpers,
//! SSH keys, LFS filters and line-ending configuration working. Commands
//! never prompt interactively (`GIT_TERMINAL_PROMPT=0`).

use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use async_trait::async_trait;
use ports::{
    GitCommit, GitHttpAuth, GitOps, GitStatus, GitSwitchOutcome, GitSyncResult, PortError,
};
use tokio::process::Command;

const GIT_TIMEOUT: Duration = Duration::from_secs(180);
const CLONE_TIMEOUT: Duration = Duration::from_secs(900);

pub struct SystemGit;

impl Default for SystemGit {
    fn default() -> Self {
        Self::new()
    }
}

impl SystemGit {
    pub fn new() -> Self {
        Self
    }

    async fn run(path: &Path, args: &[&str]) -> Result<(bool, String, String), PortError> {
        Self::run_with(Some(path), args, None, GIT_TIMEOUT).await
    }

    async fn run_with(
        cwd: Option<&Path>,
        args: &[&str],
        auth: Option<&GitHttpAuth>,
        timeout: Duration,
    ) -> Result<(bool, String, String), PortError> {
        let mut command = Command::new("git");
        if let Some(path) = cwd {
            command.arg("-C").arg(path);
        }
        command
            .args(args)
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("LC_ALL", "C");
        if let Some(auth) = auth {
            // Passed through GIT_CONFIG_* so repo `.git/config` is untouched.
            let mut entries: Vec<(String, String)> = Vec::new();
            if !auth.header.is_empty() {
                entries.push(("http.extraHeader".to_string(), auth.header.clone()));
            }
            if let Some((from, to)) = &auth.url_rewrite {
                // Rewrite e.g. http://host/... -> https://host/... before the
                // request is made, avoiding the redirect that strips the auth
                // header.
                entries.push((format!("url.{to}.insteadOf"), from.clone()));
            }
            // Never let a credential helper (e.g. Git Credential Manager on
            // Windows) pop up an interactive login dialog for unattended
            // operations; fail fast instead.
            entries.push(("credential.helper".to_string(), String::new()));
            command.env("GIT_CONFIG_COUNT", entries.len().to_string());
            for (index, (key, value)) in entries.iter().enumerate() {
                command
                    .env(format!("GIT_CONFIG_KEY_{index}"), key)
                    .env(format!("GIT_CONFIG_VALUE_{index}"), value);
            }
            if !auth.verify_tls {
                command.env("GIT_SSL_NO_VERIFY", "1");
            }
        }
        command
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        #[cfg(target_os = "windows")]
        {
            // CREATE_NO_WINDOW: never flash a console window for background git.
            command.creation_flags(0x0800_0000);
        }
        let output = tokio::time::timeout(timeout, command.output())
            .await
            .map_err(|_| PortError::Git(format!("git {} timed out", args.join(" "))))?
            .map_err(|e| PortError::Git(format!("failed to run git: {e}")))?;
        let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
        let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
        Ok((output.status.success(), stdout, stderr))
    }

    async fn run_ok(path: &Path, args: &[&str]) -> Result<String, PortError> {
        let (ok, stdout, stderr) = Self::run(path, args).await?;
        if ok {
            Ok(stdout.trim().to_string())
        } else {
            let detail = if stderr.trim().is_empty() {
                stdout.trim().to_string()
            } else {
                stderr.trim().to_string()
            };
            Err(PortError::Git(format!(
                "git {} failed: {detail}",
                args.join(" ")
            )))
        }
    }

    async fn head(path: &Path) -> Option<String> {
        let (ok, stdout, _) = Self::run(path, &["rev-parse", "--verify", "HEAD"]).await.ok()?;
        if ok && !stdout.trim().is_empty() {
            Some(stdout.trim().to_string())
        } else {
            None
        }
    }
}

#[async_trait]
impl GitOps for SystemGit {
    async fn validate_repo(&self, path: &Path) -> Result<(), PortError> {
        if !path.is_dir() {
            return Err(PortError::Git(format!(
                "repository path does not exist: {}",
                path.display()
            )));
        }
        let value = Self::run_ok(path, &["rev-parse", "--is-inside-work-tree"]).await?;
        if value != "true" {
            return Err(PortError::Git(format!(
                "not a git work tree: {}",
                path.display()
            )));
        }
        Ok(())
    }

    async fn clone_repo(
        &self,
        url: &str,
        path: &Path,
        auth: Option<&GitHttpAuth>,
    ) -> Result<(), PortError> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| PortError::Git(format!("create {}: {e}", parent.display())))?;
        }
        let path_text = path
            .to_str()
            .ok_or_else(|| PortError::Git(format!("invalid clone path: {}", path.display())))?;
        let (ok, stdout, stderr) =
            Self::run_with(None, &["clone", url, path_text], auth, CLONE_TIMEOUT).await?;
        if ok {
            Ok(())
        } else {
            let detail = if stderr.trim().is_empty() {
                stdout.trim().to_string()
            } else {
                stderr.trim().to_string()
            };
            Err(PortError::Git(format!("git clone failed: {detail}")))
        }
    }

    async fn status(&self, path: &Path) -> Result<GitStatus, PortError> {
        let branch = {
            let (ok, stdout, _) = Self::run(path, &["symbolic-ref", "--quiet", "--short", "HEAD"]).await?;
            if ok {
                let text = stdout.trim().to_string();
                if text.is_empty() { None } else { Some(text) }
            } else {
                None
            }
        };
        let head = Self::head(path).await;
        let subject = if head.is_some() {
            let (ok, stdout, _) = Self::run(path, &["log", "-1", "--pretty=%s"]).await?;
            if ok {
                Some(stdout.trim().to_string())
            } else {
                None
            }
        } else {
            None
        };
        let (ok, stdout, stderr) = Self::run(path, &["status", "--porcelain=v1"]).await?;
        if !ok {
            return Err(PortError::Git(format!(
                "git status failed: {}",
                stderr.trim()
            )));
        }
        let mut dirty = false;
        let mut untracked = false;
        let mut changes = Vec::new();
        for line in stdout.lines() {
            if line.trim().is_empty() {
                continue;
            }
            if line.starts_with("?? ") {
                untracked = true;
            } else if !line.starts_with("!! ") {
                dirty = true;
            }
            if changes.len() < 50 {
                changes.push(line.to_string());
            }
        }
        Ok(GitStatus {
            detached: head.is_some() && branch.is_none(),
            branch,
            head,
            subject,
            dirty,
            untracked,
            changes,
        })
    }

    async fn fetch(
        &self,
        path: &Path,
        remote: &str,
        auth: Option<&GitHttpAuth>,
    ) -> Result<String, PortError> {
        let (ok, stdout, stderr) = Self::run_with(
            Some(path),
            &["fetch", "--prune", remote],
            auth,
            GIT_TIMEOUT,
        )
        .await?;
        if ok {
            Ok(stdout.trim().to_string())
        } else {
            let detail = if stderr.trim().is_empty() {
                stdout.trim().to_string()
            } else {
                stderr.trim().to_string()
            };
            Err(PortError::Git(format!("git fetch failed: {detail}")))
        }
    }

    async fn sync(
        &self,
        path: &Path,
        remote: &str,
        auth: Option<&GitHttpAuth>,
    ) -> Result<GitSyncResult, PortError> {
        let before = self.status(path).await?;
        let fetch_output = self.fetch(path, remote, auth).await?;
        let mut result = GitSyncResult {
            fetch_output,
            branch: before.branch.clone(),
            head_before: before.head.clone(),
            head_after: before.head.clone(),
            fast_forwarded: false,
            note: String::new(),
        };
        let Some(branch) = before.branch.clone() else {
            result.note = if before.head.is_some() {
                "detached HEAD; fetched only, HEAD not moved".to_string()
            } else {
                "unborn branch; fetched only".to_string()
            };
            return Ok(result);
        };
        if before.dirty {
            result.note = "working tree has uncommitted changes; fetched only".to_string();
            return Ok(result);
        }
        let _ = branch;
        let upstream = Self::run(
            path,
            &["rev-parse", "--abbrev-ref", "--symbolic-full-name", "@{u}"],
        )
        .await?;
        if !upstream.0 || upstream.1.trim().is_empty() {
            result.note = "no upstream configured; fetched only".to_string();
            return Ok(result);
        }
        let (ok, _, stderr) = Self::run(path, &["merge", "--ff-only", "@{u}"]).await?;
        if ok {
            let after = Self::head(path).await;
            result.fast_forwarded = after != before.head;
            result.head_after = after;
            result.note = if result.fast_forwarded {
                "fast-forwarded to upstream".to_string()
            } else {
                "already up to date".to_string()
            };
        } else {
            result.note = format!("fast-forward skipped: {}", stderr.trim());
        }
        Ok(result)
    }

    async fn default_remote(&self, path: &Path) -> Result<Option<String>, PortError> {
        let (ok, stdout, _) = Self::run(path, &["remote"]).await?;
        if !ok {
            return Ok(None);
        }
        Ok(stdout
            .lines()
            .map(str::trim)
            .find(|line| !line.is_empty())
            .map(str::to_string))
    }

    async fn remote_url(&self, path: &Path, remote: &str) -> Result<Option<String>, PortError> {
        let (ok, stdout, _) = Self::run(path, &["remote", "get-url", remote]).await?;
        if !ok {
            return Ok(None);
        }
        let text = stdout.trim();
        if text.is_empty() {
            Ok(None)
        } else {
            Ok(Some(text.to_string()))
        }
    }

    async fn switch_to_branch(
        &self,
        path: &Path,
        branch: &str,
        discard: bool,
    ) -> Result<GitSwitchOutcome, PortError> {
        let branch = branch.trim().trim_start_matches("origin/");
        if branch.is_empty() {
            return Err(PortError::Git("branch name is required".to_string()));
        }
        let status = self.status(path).await?;
        if status.dirty {
            if !discard {
                return Err(PortError::Git(
                    "working tree has uncommitted changes; commit/stash them or pass --discard (requires explicit approval)"
                        .to_string(),
                ));
            }
            Self::run_ok(path, &["reset", "--hard", "HEAD"]).await?;
        }
        let remote_ref = format!("origin/{branch}");
        Self::run_ok(
            path,
            &["rev-parse", "--verify", &format!("{remote_ref}^{{commit}}")],
        )
        .await
        .map_err(|e| {
            PortError::Git(format!(
                "remote branch '{remote_ref}' is not available locally: {e}"
            ))
        })?;
        let (exists, _, _) = Self::run(
            path,
            &["show-ref", "--verify", "--quiet", &format!("refs/heads/{branch}")],
        )
        .await?;
        if exists {
            Self::run_ok(path, &["checkout", branch]).await?;
            let (ok, _, stderr) = Self::run(path, &["merge", "--ff-only", &remote_ref]).await?;
            if !ok {
                return Err(PortError::Git(format!(
                    "branch '{branch}' cannot fast-forward to {remote_ref}: {}",
                    stderr.trim()
                )));
            }
        } else {
            Self::run_ok(path, &["checkout", "-b", branch, "--track", &remote_ref]).await?;
        }
        let new_head = Self::head(path)
            .await
            .ok_or_else(|| PortError::Git("HEAD is unavailable after checkout".to_string()))?;
        Ok(GitSwitchOutcome {
            previous_head: status.head,
            new_head,
            branch: Some(branch.to_string()),
        })
    }

    async fn resolve_commit(&self, path: &Path, rev: &str) -> Result<String, PortError> {
        let spec = format!("{rev}^{{commit}}");
        let (ok, stdout, stderr) = Self::run(path, &["rev-parse", "--verify", spec.as_str()]).await?;
        if ok && !stdout.trim().is_empty() {
            Ok(stdout.trim().to_string())
        } else {
            let detail = stderr.trim();
            Err(PortError::Git(format!(
                "unknown revision '{rev}'{}",
                if detail.is_empty() {
                    String::new()
                } else {
                    format!(": {detail}")
                }
            )))
        }
    }

    async fn switch_detach(
        &self,
        path: &Path,
        commit: &str,
        discard: bool,
    ) -> Result<GitSwitchOutcome, PortError> {
        let status = self.status(path).await?;
        if status.dirty {
            if !discard {
                return Err(PortError::Git(
                    "working tree has uncommitted changes; commit/stash them or pass --discard (requires explicit approval)"
                        .to_string(),
                ));
            }
            Self::run_ok(path, &["reset", "--hard", "HEAD"]).await?;
        }
        Self::run_ok(path, &["checkout", "--detach", commit]).await?;
        let new_head = Self::head(path)
            .await
            .ok_or_else(|| PortError::Git("HEAD is unavailable after checkout".to_string()))?;
        Ok(GitSwitchOutcome {
            previous_head: status.head,
            new_head,
            branch: None,
        })
    }

    async fn log(&self, path: &Path, limit: u32) -> Result<Vec<GitCommit>, PortError> {
        let count = format!("-n{}", limit.clamp(1, 100));
        let (ok, stdout, _) = Self::run(
            path,
            &["log", count.as_str(), "--pretty=format:%H%x1f%h%x1f%an%x1f%at%x1f%s"],
        )
        .await?;
        if !ok {
            return Ok(Vec::new());
        }
        let mut commits = Vec::new();
        for line in stdout.lines() {
            let parts: Vec<&str> = line.split('\x1f').collect();
            if parts.len() < 5 {
                continue;
            }
            let timestamp_ms = parts[3]
                .parse::<i64>()
                .ok()
                .map(|sec| sec * 1000)
                .unwrap_or(0);
            commits.push(GitCommit {
                hash: parts[0].to_string(),
                short_hash: parts[1].to_string(),
                author: parts[2].to_string(),
                timestamp_ms,
                subject: parts[4].to_string(),
            });
        }
        Ok(commits)
    }

    async fn commit_count(&self, path: &Path) -> Result<u64, PortError> {
        let (ok, stdout, _) = Self::run(path, &["rev-list", "--count", "--all"]).await?;
        if !ok {
            return Ok(0);
        }
        Ok(stdout.trim().parse::<u64>().unwrap_or(0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::process::Command as StdCommand;

    fn git(dir: &Path, args: &[&str]) -> String {
        let output = StdCommand::new("git")
            .arg("-C")
            .arg(dir)
            .args(args)
            .env("GIT_TERMINAL_PROMPT", "0")
            .output()
            .expect("run git");
        assert!(
            output.status.success(),
            "git {:?} failed: {}{}",
            args,
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8_lossy(&output.stdout).trim().to_string()
    }

    fn init_repo(dir: &Path) {
        std::fs::create_dir_all(dir).unwrap();
        let _ = git(dir, &["init", "-b", "main"]);
        git(dir, &["config", "user.email", "test@example.com"]);
        git(dir, &["config", "user.name", "Test"]);
    }

    fn commit_file(dir: &Path, name: &str, content: &str, message: &str) -> String {
        std::fs::write(dir.join(name), content).unwrap();
        git(dir, &["add", name]);
        git(dir, &["commit", "-m", message]);
        git(dir, &["rev-parse", "HEAD"])
    }

    fn temp_root(tag: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        std::env::temp_dir().join(format!(
            "mediterranean-git-{tag}-{}-{nanos}",
            std::process::id()
        ))
    }

    #[tokio::test]
    async fn status_sync_switch_and_discard_against_local_remote() {
        let root = temp_root("ops");
        let remote = root.join("remote.git");
        let local = root.join("local");
        let other = root.join("other");
        std::fs::create_dir_all(&remote).unwrap();
        git(&remote, &["init", "--bare", "-b", "main"]);

        init_repo(&local);
        let first = commit_file(&local, "a.txt", "one\n", "first");
        git(&local, &["remote", "add", "origin", remote.to_str().unwrap()]);
        git(&local, &["push", "-u", "origin", "main"]);

        // Advance the remote from a second clone.
        let clone = StdCommand::new("git")
            .args(["clone", remote.to_str().unwrap(), other.to_str().unwrap()])
            .output()
            .expect("clone");
        assert!(clone.status.success(), "{}", String::from_utf8_lossy(&clone.stderr));
        git(&other, &["config", "user.email", "test@example.com"]);
        git(&other, &["config", "user.name", "Test"]);
        let second = commit_file(&other, "b.txt", "two\n", "second");
        git(&other, &["push"]);

        let ops = SystemGit::new();
        ops.validate_repo(&local).await.unwrap();
        let status = ops.status(&local).await.unwrap();
        assert_eq!(status.branch.as_deref(), Some("main"));
        assert_eq!(status.head.as_deref(), Some(first.as_str()));
        assert!(!status.dirty);

        // Sync fast-forwards the clean branch.
        let sync = ops.sync(&local, "origin", None).await.unwrap();
        assert!(sync.fast_forwarded, "{sync:?}");
        assert_eq!(sync.head_after.as_deref(), Some(second.as_str()));

        // Switch back to the first commit (detached).
        let switched = ops.switch_detach(&local, &first, false).await.unwrap();
        assert_eq!(switched.new_head, first);
        let status = ops.status(&local).await.unwrap();
        assert!(status.detached);
        assert!(status.branch.is_none());
        assert_eq!(status.head.as_deref(), Some(first.as_str()));

        // Sync on detached HEAD only fetches and does not move HEAD.
        let sync = ops.sync(&local, "origin", None).await.unwrap();
        assert!(!sync.fast_forwarded);
        assert_eq!(ops.status(&local).await.unwrap().head.as_deref(), Some(first.as_str()));

        // Dirty tracked file blocks switching unless discard is set.
        std::fs::write(local.join("a.txt"), "dirty\n").unwrap();
        assert!(ops.status(&local).await.unwrap().dirty);
        let blocked = ops.switch_detach(&local, &second, false).await;
        assert!(blocked.is_err(), "dirty switch must fail without discard");
        let switched = ops.switch_detach(&local, &second, true).await.unwrap();
        assert_eq!(switched.new_head, second);
        assert_eq!(
            std::fs::read_to_string(local.join("a.txt")).unwrap().trim(),
            "one"
        );

        assert!(ops.resolve_commit(&local, "does-not-exist").await.is_err());
        let log = ops.log(&local, 5).await.unwrap();
        assert!(log.len() >= 2);
        assert_eq!(log[0].hash, second);

        let _ = std::fs::remove_dir_all(&root);
    }
}
