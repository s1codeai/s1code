use std::path::Path;
use std::process::{Command, Stdio};

const UPSTREAM: &str = "origin/main";

pub struct Changes {
    pub base: String,
    pub files: Vec<String>,
}

fn git(root: &Path, args: &[&str]) -> Option<String> {
    let output = Command::new("git")
        .args(args)
        .current_dir(root)
        .stderr(Stdio::null())
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    String::from_utf8(output.stdout).ok()
}

pub fn since_upstream(root: &Path) -> Option<Changes> {
    let base = git(root, &["merge-base", "HEAD", UPSTREAM])?
        .trim()
        .to_owned();
    let tracked = git(root, &["diff", "--name-only", &base])?;
    let untracked = git(root, &["ls-files", "--others", "--exclude-standard"])?;
    let files = tracked
        .lines()
        .chain(untracked.lines())
        .filter(|line| !line.is_empty())
        .map(str::to_owned)
        .collect();
    Some(Changes { base, files })
}

impl Changes {
    pub fn file_at_base(&self, root: &Path, path: &str) -> Option<String> {
        git(root, &["show", &format!("{}:{path}", self.base)])
    }

    pub fn touches(&self, prefixes: &[&str]) -> bool {
        self.files
            .iter()
            .any(|file| prefixes.iter().any(|prefix| file.starts_with(prefix)))
    }
}
