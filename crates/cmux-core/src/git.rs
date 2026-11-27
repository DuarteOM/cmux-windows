//! Small git helpers for the sidebar: the current branch of a pane's
//! working directory.

use std::path::Path;
use std::process::Command;

/// Current branch name of the git repository containing `cwd`, if any.
/// Returns `None` outside a repository, on a detached HEAD, or when git
/// is not installed.
pub fn git_branch(cwd: &Path) -> Option<String> {
    let output = Command::new("git")
        .args(["rev-parse", "--abbrev-ref", "HEAD"])
        .current_dir(cwd)
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let branch = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if branch.is_empty() || branch == "HEAD" {
        None
    } else {
        Some(branch)
    }
}
