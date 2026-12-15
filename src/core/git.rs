use anyhow::{bail, Context, Result};
use std::path::Path;
use std::process::Command;

#[derive(Debug, Clone)]
pub struct GitCommitInfo {
    pub hash: String,
    pub date: String,
    pub message: String,
}

fn run_git(repo_dir: &Path, args: &[&str]) -> Result<String> {
    let output = Command::new("git")
        .args(args)
        .current_dir(repo_dir)
        .output()
        .with_context(|| format!("failed to spawn git {:?}", args))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let stdout = String::from_utf8_lossy(&output.stdout);
        bail!(
            "git {:?} failed ({}): {} {}",
            args,
            output.status,
            stderr.trim(),
            stdout.trim()
        );
    }

    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

pub fn ensure_repo(repo_dir: &Path, branch: &str, remote_url: Option<&str>) -> Result<()> {
    std::fs::create_dir_all(repo_dir)?;
    if !repo_dir.join(".git").exists() {
        run_git(repo_dir, &["init", "-b", branch])?;
    }

    // Ensure local repo identity exists even on fresh servers without global git config
    if run_git(repo_dir, &["config", "user.name"]).is_err() {
        let _ = run_git(repo_dir, &["config", "user.name", "CoLib Librarian"]);
    }
    if run_git(repo_dir, &["config", "user.email"]).is_err() {
        let _ = run_git(repo_dir, &["config", "user.email", "librarian@colib.local"]);
    }

    if let Some(url) = remote_url {
        let has_origin = run_git(repo_dir, &["remote", "get-url", "origin"]).is_ok();
        if has_origin {
            let _ = run_git(repo_dir, &["remote", "set-url", "origin", url]);
        } else {
            run_git(repo_dir, &["remote", "add", "origin", url])?;
        }
    }
    Ok(())
}

pub fn pull_rebase(repo_dir: &Path, branch: &str, has_remote: bool) -> Result<()> {
    if !has_remote {
        return Ok(());
    }
    // Check whether remote has any commits on branch yet
    if run_git(repo_dir, &["ls-remote", "--exit-code", "--heads", "origin", branch]).is_err() {
        return Ok(());
    }
    run_git(repo_dir, &["pull", "--rebase", "origin", branch])?;
    Ok(())
}

pub fn commit_all(repo_dir: &Path, message: &str) -> Result<Option<String>> {
    run_git(repo_dir, &["add", "-A"])?;
    let status = run_git(repo_dir, &["status", "--porcelain"])?;
    if status.is_empty() {
        return Ok(None);
    }
    run_git(repo_dir, &["commit", "-m", message])?;
    let hash = run_git(repo_dir, &["rev-parse", "--short", "HEAD"])?;
    Ok(Some(hash))
}

pub fn push(repo_dir: &Path, branch: &str, should_push: bool) -> Result<()> {
    if !should_push {
        return Ok(());
    }
    run_git(repo_dir, &["push", "-u", "origin", branch])?;
    Ok(())
}

pub fn revert_commit(repo_dir: &Path, commit_hash: &str) -> Result<String> {
    let ok = run_git(repo_dir, &["revert", "--no-commit", commit_hash]).is_ok();
    if !ok {
        let unmerged = run_git(repo_dir, &["diff", "--name-only", "--diff-filter=U"])
            .unwrap_or_default();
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

    // Never allow reverting an AI Librarian commit to delete immutable member raw/ submissions
    if run_git(repo_dir, &["ls-tree", "-r", "--name-only", "HEAD", "raw"])
        .map(|s| !s.is_empty())
        .unwrap_or(false)
    {
        let _ = run_git(repo_dir, &["checkout", "HEAD", "--", "raw"]);
    }

    let staged = run_git(repo_dir, &["diff", "--cached", "--name-only"]).unwrap_or_default();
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
