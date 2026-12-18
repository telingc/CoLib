use anyhow::{bail, Context, Result};
use std::path::Path;
use std::process::{Command, Output};
use std::sync::{Mutex, MutexGuard, OnceLock};

#[derive(Debug, Clone)]
pub struct GitCommitInfo {
    pub hash: String,
    pub date: String,
    pub message: String,
}

static GIT_LOCK: OnceLock<Mutex<()>> = OnceLock::new();

fn lock_git() -> MutexGuard<'static, ()> {
    GIT_LOCK
        .get_or_init(|| Mutex::new(()))
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

// Never copy command arguments, remote URLs or hook output into logs / MCP replies.
fn git_output(repo_dir: &Path, args: &[&str]) -> Result<Output> {
    Command::new("git")
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GCM_INTERACTIVE", "never")
        .env("LC_ALL", "C")
        .current_dir(repo_dir)
        .output()
        .with_context(|| format!("failed to spawn git {}", args[0]))
}

fn checked_stdout(operation: &str, output: Output) -> Result<String> {
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let reason = if stderr.contains("Authentication failed")
            || stderr.contains("Permission denied")
        {
            "authentication denied"
        } else if stderr.contains("Could not resolve host") || stderr.contains("Failed to connect")
        {
            "remote unreachable"
        } else if stderr.contains("could not apply") || stderr.contains("CONFLICT") {
            "content conflict"
        } else {
            "check repository state and access"
        };
        bail!("git {operation} failed ({}): {reason}", output.status);
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

fn run_git(repo_dir: &Path, args: &[&str]) -> Result<String> {
    checked_stdout(args[0], git_output(repo_dir, args)?)
}

pub fn ensure_repo(repo_dir: &Path, branch: &str, remote_url: Option<&str>) -> Result<()> {
    let _guard = lock_git();
    ensure_repo_unlocked(repo_dir, branch, remote_url)
}

fn ensure_repo_unlocked(repo_dir: &Path, branch: &str, remote_url: Option<&str>) -> Result<()> {
    std::fs::create_dir_all(repo_dir)?;
    if !repo_dir.join(".git").exists() {
        run_git(repo_dir, &["init", "-b", branch])?;
    }

    // Inspect the effective identity and origin in one process. Do not touch the
    // config file on every publication, particularly on Windows.
    let settings = git_output(
        repo_dir,
        &[
            "config",
            "--get-regexp",
            r"^(user\.name|user\.email|remote\.origin\.url)$",
        ],
    )?;
    let settings = if settings.status.code() == Some(1) {
        String::new() // no matching keys
    } else {
        checked_stdout("config", settings)?
    };
    let value = |name: &str| settings.lines().rev().find_map(|l| l.strip_prefix(name));
    for (key, default) in [
        ("user.name", "CoLib Librarian"),
        ("user.email", "librarian@colib.local"),
    ] {
        if value(&format!("{key} ")).is_none_or(|v| v.trim().is_empty()) {
            run_git(repo_dir, &["config", key, default])?;
        }
    }
    if let Some(url) = remote_url {
        match value("remote.origin.url ") {
            Some(current) if current == url => (),
            Some(_) => {
                run_git(repo_dir, &["remote", "set-url", "origin", url])?;
            }
            None => {
                run_git(repo_dir, &["remote", "add", "origin", url])?;
            }
        }
    }
    Ok(())
}

pub fn pull_rebase(repo_dir: &Path, branch: &str, has_remote: bool) -> Result<()> {
    let _guard = lock_git();
    pull_rebase_unlocked(repo_dir, branch, has_remote)
}

fn pull_rebase_unlocked(repo_dir: &Path, branch: &str, has_remote: bool) -> Result<()> {
    if !has_remote {
        return Ok(());
    }
    let result = git_output(
        repo_dir,
        &["ls-remote", "--exit-code", "--heads", "origin", branch],
    )?;
    if result.status.code() == Some(2) {
        return Ok(()); // empty remote
    }
    checked_stdout("ls-remote", result)?;
    rebase_from_origin(repo_dir, branch)
}

fn rebase_from_origin(repo_dir: &Path, branch: &str) -> Result<()> {
    if let Err(e) = run_git(
        repo_dir,
        &["pull", "--rebase", "--autostash", "origin", branch],
    ) {
        let _ = run_git(repo_dir, &["rebase", "--abort"]);
        return Err(e);
    }
    Ok(())
}

pub fn commit_all(repo_dir: &Path, message: &str) -> Result<Option<String>> {
    let _guard = lock_git();
    commit_all_unlocked(repo_dir, message)
}

fn commit_all_unlocked(repo_dir: &Path, message: &str) -> Result<Option<String>> {
    run_git(repo_dir, &["add", "-A"])?;
    // The index is already staged. Avoid a second status scan of every
    // tracked and untracked file. Only exit code 1 means a difference.
    let staged = git_output(repo_dir, &["diff", "--cached", "--quiet", "--no-ext-diff"])?;
    match staged.status.code() {
        Some(0) => return Ok(None),
        Some(1) => {}
        _ => {
            checked_stdout("diff", staged)?;
        }
    }
    run_git(
        repo_dir,
        &["commit", "--quiet", "--no-status", "-m", message],
    )?;
    let hash = run_git(repo_dir, &["rev-parse", "--short", "HEAD"])?;
    Ok(Some(hash))
}

pub fn push(repo_dir: &Path, branch: &str, should_push: bool) -> Result<()> {
    let _guard = lock_git();
    push_unlocked(repo_dir, branch, should_push)
}

fn push_unlocked(repo_dir: &Path, branch: &str, should_push: bool) -> Result<()> {
    if !should_push {
        return Ok(());
    }
    run_git(repo_dir, &["push", "origin", branch])?;
    Ok(())
}

/// Hold the repository lock from staging through publication. Only a peer's newer
/// commit needs a pull. Authentication, network and hook failures are never forced.
pub fn commit_and_push(
    repo_dir: &Path,
    branch: &str,
    remote_url: Option<&str>,
    should_push: bool,
    message: &str,
) -> Result<Option<String>> {
    let (hash, delivery) =
        commit_with_delivery(repo_dir, branch, remote_url, should_push, message)?;
    delivery?;
    Ok(hash)
}

/// Distinguish a failed local commit from a saved revision awaiting remote sync.
/// A failed delivery must never turn an approved notebook draft into a new write.
pub(super) fn commit_with_delivery(
    repo_dir: &Path,
    branch: &str,
    remote_url: Option<&str>,
    should_push: bool,
    message: &str,
) -> Result<(Option<String>, Result<()>)> {
    let _guard = lock_git();
    ensure_repo_unlocked(repo_dir, branch, remote_url)?;
    let mut committed = commit_all_unlocked(repo_dir, message)?;
    if !should_push || remote_url.is_none() {
        return Ok((committed, Ok(())));
    }
    let delivery = (|| {
        let pushed = git_output(repo_dir, &["push", "--porcelain", "origin", branch])?;
        if !pushed.status.success()
            && String::from_utf8_lossy(&pushed.stdout).lines().any(|line| {
                line.starts_with("!\t")
                    && line.contains("[rejected]")
                    && (line.contains("(fetch first)") || line.contains("(non-fast-forward)"))
            })
        {
            rebase_from_origin(repo_dir, branch)?;
            if committed.is_some() {
                committed = Some(run_git(repo_dir, &["rev-parse", "--short", "HEAD"])?);
            }
            return push_unlocked(repo_dir, branch, true);
        }
        checked_stdout("push", pushed)?;
        Ok(())
    })();
    Ok((committed, delivery))
}

/// Unknown authors, missing history and uncommitted edits must never be
/// treated as proof that deleting a shared page is safe.
pub(super) fn only_member_edited(repo: &Path, path: &str, member: &str) -> bool {
    let _guard = lock_git();
    let prefix = format!("colib(@{member}): ");
    let clean = git_output(repo, &["diff", "--quiet", "HEAD", "--", path])
        .is_ok_and(|o| o.status.success());
    clean
        && run_git(repo, &["log", "--follow", "--format=%s", "--", path])
            .is_ok_and(|log| !log.is_empty() && log.lines().all(|s| s.starts_with(&prefix)))
}

pub(super) fn head_subject(repo: &Path) -> Result<String> {
    let _guard = lock_git();
    run_git(repo, &["log", "-1", "--format=%s"])
}

pub fn revert_commit(repo_dir: &Path, commit_hash: &str) -> Result<String> {
    let _guard = lock_git();
    if !(7..=64).contains(&commit_hash.len()) || !commit_hash.bytes().all(|b| b.is_ascii_hexdigit())
    {
        bail!("expected a Git commit hash");
    }
    let subject = run_git(repo_dir, &["log", "-1", "--format=%s", commit_hash])?;
    if subject.contains("[colib-notebook ") {
        bail!("原稿的撤回和恢复由作者在「我的笔记」中管理");
    }
    let ok = run_git(repo_dir, &["revert", "--no-commit", commit_hash]).is_ok();
    if !ok {
        let unmerged =
            run_git(repo_dir, &["diff", "--name-only", "--diff-filter=U"]).unwrap_or_default();
        if unmerged.is_empty() {
            let _ = run_git(repo_dir, &["revert", "--abort"]);
            bail!("git revert {commit_hash} failed");
        }

        let auto_ours = [
            "INDEX.md",
            "LOG.md",
            "graph.json",
            "dashboard-data.json",
            "library/SHELF.md",
        ];
        for file in unmerged.lines().map(str::trim).filter(|s| !s.is_empty()) {
            if auto_ours.contains(&file) || file.starts_with("raw/") {
                run_git(repo_dir, &["checkout", "--ours", "--", file])?;
                run_git(repo_dir, &["add", "--", file])?;
            } else {
                let _ = run_git(repo_dir, &["revert", "--abort"]);
                bail!("git revert conflict in content file '{file}'");
            }
        }
    }

    // Restore both deletions and additions back to HEAD. A restoration failure
    // must never be followed by a commit that changes raw submissions.
    if !run_git(repo_dir, &["diff", "--cached", "--name-only", "--", "raw"])?.is_empty() {
        if let Err(e) = run_git(
            repo_dir,
            &[
                "restore",
                "--source=HEAD",
                "--staged",
                "--worktree",
                "--",
                "raw",
            ],
        ) {
            let _ = run_git(repo_dir, &["revert", "--abort"]);
            return Err(e);
        }
    }

    let staged = run_git(repo_dir, &["diff", "--cached", "--name-only"])?;
    if staged.is_empty() {
        let _ = run_git(repo_dir, &["revert", "--abort"]);
        return run_git(repo_dir, &["rev-parse", "--short", "HEAD"]);
    }

    run_git(
        repo_dir,
        &["commit", "-m", &format!("Revert commit {commit_hash}")],
    )?;
    run_git(repo_dir, &["rev-parse", "--short", "HEAD"])
}

pub fn recent_commits(repo_dir: &Path, limit: usize) -> Result<Vec<GitCommitInfo>> {
    let _guard = lock_git();
    if run_git(repo_dir, &["rev-parse", "--verify", "HEAD"]).is_err() {
        return Ok(Vec::new());
    }
    let lim = limit.to_string();
    let out = run_git(
        repo_dir,
        &["log", "-n", &lim, "--pretty=format:%h\t%cs\t%s"],
    )?;
    let mut commits = Vec::new();
    for line in out.lines() {
        let mut parts = line.splitn(3, '\t');
        if let (Some(hash), Some(date), Some(message)) = (parts.next(), parts.next(), parts.next())
        {
            commits.push(GitCommitInfo {
                hash: hash.to_string(),
                date: date.to_string(),
                message: message.to_string(),
            });
        }
    }
    Ok(commits)
}
