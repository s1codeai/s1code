use std::env;
use std::path::Path;
use std::process::Command;

use anyhow::{Context, Result, ensure};

const UPSTREAM: &str = "origin/main";

pub struct Changes {
    base: String,
    files: Vec<String>,
}

fn git(root: &Path, args: &[&str]) -> Result<String> {
    let output = Command::new("git")
        .args(args)
        .current_dir(root)
        .output()
        .with_context(|| format!("starting git {}", args[0]))?;
    ensure!(
        output.status.success(),
        "git {} failed: {}",
        args[0],
        String::from_utf8_lossy(&output.stderr).trim()
    );
    Ok(String::from_utf8(output.stdout)?)
}

pub fn since_upstream(root: &Path) -> Result<Option<Changes>> {
    let requested = env::var("S1_LINT_BASE").ok().filter(|s| !s.is_empty());
    since(root, requested)
}

fn since(root: &Path, requested: Option<String>) -> Result<Option<Changes>> {
    let base = if let Some(sha) = requested {
        ensure!(
            sha.bytes().all(|b| b.is_ascii_hexdigit()),
            "S1_LINT_BASE must be a commit SHA"
        );
        sha
    } else {
        let Ok(base) = git(root, &["merge-base", "HEAD", UPSTREAM]) else {
            return Ok(None);
        };
        base.trim().to_owned()
    };
    let tracked = git(
        root,
        &["diff", "--name-only", "--no-renames", "-z", &base, "--"],
    )?;
    let untracked = git(root, &["ls-files", "-z", "--others", "--exclude-standard"])?;
    let files = tracked
        .split_terminator('\0')
        .chain(untracked.split_terminator('\0'))
        .map(str::to_owned)
        .collect();
    Ok(Some(Changes { base, files }))
}

impl Changes {
    pub fn file_at_base(&self, root: &Path, path: &str) -> Result<String> {
        git(root, &["show", &format!("{}:{path}", self.base)])
    }

    pub fn touches(&self, prefixes: &[&str]) -> bool {
        self.files
            .iter()
            .any(|file| prefixes.iter().any(|prefix| file.starts_with(prefix)))
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    #[test]
    fn the_pr_base_works_without_a_remote_and_a_missing_commit_fails() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        git(root, &["init", "-q", "-b", "base"]).unwrap();
        fs::write(root.join("copy"), "old").unwrap();
        git(root, &["add", "copy"]).unwrap();
        git(
            root,
            &[
                "-c",
                "user.name=Test",
                "-c",
                "user.email=test@example.invalid",
                "-c",
                "commit.gpgSign=false",
                "-c",
                "core.hooksPath=unused",
                "commit",
                "-qm",
                "Base",
            ],
        )
        .unwrap();
        let base = git(root, &["rev-parse", "HEAD"]).unwrap();
        fs::rename(root.join("copy"), root.join("moved")).unwrap();
        git(root, &["add", "-A"]).unwrap();
        fs::write(root.join("草稿"), "new").unwrap();
        let changes = since(root, Some(base.trim().into())).unwrap().unwrap();
        for file in ["copy", "moved", "草稿"] {
            assert!(changes.touches(&[file]), "{file}");
        }
        assert_eq!(changes.file_at_base(root, "copy").unwrap(), "old");
        assert!(since(root, Some("0".repeat(40))).is_err());
        assert!(since(root, None).unwrap().is_none());
    }
}
