use super::*;

pub(super) struct Untracked {
    pub(super) file: GitDiffFile,
    pub(super) patch: Option<String>,
}

pub(super) fn stat<'a>(files: impl Iterator<Item = &'a GitDiffFile>) -> DiffStat {
    files.fold(DiffStat::default(), |acc, file| DiffStat {
        files: acc.files + 1,
        additions: acc.additions + file.additions,
        deletions: acc.deletions + file.deletions,
    })
}

fn assemble(
    base_ref: Option<String>,
    files: Vec<GitDiffFile>,
    patches: &HashMap<String, String>,
    only: Option<&str>,
) -> GitDiff {
    let mut out = GitDiff {
        base_ref,
        ..GitDiff::default()
    };
    for mut file in files {
        let wanted = only.is_none_or(|p| file.path == p || file.old_path.as_deref() == Some(p));
        if !wanted {
            continue;
        }
        let patch = patches.get(&header_for(&file));
        let lines = file.additions + file.deletions;
        file.too_large = file.too_large
            || lines > TOO_LARGE_LINES
            || patch.is_some_and(|patch| patch.len() > TOO_LARGE_PATCH_BYTES);
        if let Some(patch) = patch
            && (!file.too_large || only.is_some())
        {
            if out.patch.len() + patch.len() > MAX_PATCH_BYTES {
                out.truncated = true;
            } else {
                out.patch.push_str(patch);
            }
        }
        out.files.push(file);
    }
    out
}

fn untracked_file(root: &Path, path: String, with_patch: bool) -> Option<Untracked> {
    let full = root.join(&path);
    let meta = std::fs::symlink_metadata(&full).ok()?;
    if meta.is_dir() {
        return None;
    }
    let size = meta.len();
    let mut file = GitDiffFile {
        path,
        old_path: None,
        status: GitFileStatus::Untracked,
        additions: 0,
        deletions: 0,
        binary: false,
        too_large: size > TOO_LARGE_PATCH_BYTES as u64,
    };
    if meta.file_type().is_symlink() {
        file.additions = 1;
        let target = std::fs::read_link(&full).ok()?;
        let text = format!("{}\n", target.display());
        let patch = with_patch.then(|| new_file_patch(&file.path, "120000", &text));
        return Some(Untracked { file, patch });
    }
    let readable = size <= MAX_COUNTED_BYTES;
    let mut bytes = Vec::new();
    let mut handle = std::fs::File::open(&full).ok()?;
    if readable {
        handle.read_to_end(&mut bytes).ok()?;
    } else {
        (&mut handle)
            .take(BINARY_SNIFF_BYTES as u64)
            .read_to_end(&mut bytes)
            .ok()?;
    }
    file.binary = bytes.iter().take(BINARY_SNIFF_BYTES).any(|byte| *byte == 0);
    if file.binary {
        let patch = with_patch.then(|| binary_patch(&file.path));
        return Some(Untracked { file, patch });
    }
    if !readable {
        return Some(Untracked { file, patch: None });
    }
    let text = String::from_utf8_lossy(&bytes);
    file.additions = text.lines().count() as u32;
    file.too_large = file.too_large || file.additions > TOO_LARGE_LINES;
    let patch = with_patch.then(|| new_file_patch(&file.path, mode(&meta), &text));
    Some(Untracked { file, patch })
}

#[cfg(unix)]
pub(super) fn mode(meta: &std::fs::Metadata) -> &'static str {
    use std::os::unix::fs::PermissionsExt;
    if meta.permissions().mode() & 0o111 != 0 {
        "100755"
    } else {
        "100644"
    }
}

#[cfg(not(unix))]
pub(super) fn mode(_meta: &std::fs::Metadata) -> &'static str {
    "100644"
}

fn new_file_patch(path: &str, mode: &str, text: &str) -> String {
    let mut out = format!(
        "diff --git {} {}\nnew file mode {mode}\n",
        quote_path("a/", path),
        quote_path("b/", path)
    );
    if text.is_empty() {
        return out;
    }
    let lines: Vec<&str> = text.lines().collect();
    out.push_str(&format!(
        "--- /dev/null\n+++ {}\n@@ -0,0 +1{} @@\n",
        quote_path("b/", path),
        if lines.len() == 1 {
            String::new()
        } else {
            format!(",{}", lines.len())
        }
    ));
    for line in &lines {
        out.push('+');
        out.push_str(line);
        out.push('\n');
    }
    if !text.ends_with('\n') {
        out.push_str("\\ No newline at end of file\n");
    }
    out
}

fn binary_patch(path: &str) -> String {
    format!(
        "diff --git {} {}\nnew file mode 100644\nBinary files /dev/null and {} differ\n",
        quote_path("a/", path),
        quote_path("b/", path),
        quote_path("b/", path)
    )
}

pub fn quote_path(prefix: &str, path: &str) -> String {
    let needs = path
        .chars()
        .any(|c| c == '"' || c == '\\' || (c as u32) < 0x20 || c as u32 == 0x7f);
    if !needs {
        return format!("{prefix}{path}");
    }
    let mut out = String::from("\"");
    out.push_str(prefix);
    for c in path.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\u{7}' => out.push_str("\\a"),
            '\u{8}' => out.push_str("\\b"),
            '\u{b}' => out.push_str("\\v"),
            '\u{c}' => out.push_str("\\f"),
            c if (c as u32) < 0x20 || c as u32 == 0x7f => {
                out.push_str(&format!("\\{:03o}", c as u32));
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn header_for(file: &GitDiffFile) -> String {
    let old = file.old_path.as_deref().unwrap_or(&file.path);
    format!(
        "diff --git {} {}",
        quote_path("a/", old),
        quote_path("b/", &file.path)
    )
}

pub fn split_patch(patch: &str) -> HashMap<String, String> {
    let mut out: HashMap<String, String> = HashMap::new();
    let mut current: Option<(String, String)> = None;
    for line in patch.split_inclusive('\n') {
        if line.starts_with("diff --git ") {
            if let Some((header, body)) = current.take() {
                out.insert(header, body);
            }
            let header = line.trim_end_matches(['\n', '\r']).to_owned();
            current = Some((header, line.to_owned()));
        } else if let Some((_, body)) = current.as_mut() {
            body.push_str(line);
        }
    }
    if let Some((header, body)) = current {
        out.insert(header, body);
    }
    out
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct NameStatus {
    pub(super) status: GitFileStatus,
    pub(super) path: String,
    pub(super) old_path: Option<String>,
}

fn parse_name_status(out: &[u8]) -> Vec<NameStatus> {
    let mut parts = out.split(|byte| *byte == 0).map(lossy);
    let mut list = Vec::new();
    while let Some(code) = parts.next() {
        let Some(letter) = code.chars().next() else {
            continue;
        };
        let Some(first) = parts.next() else {
            break;
        };
        let (status, path, old_path) = match letter {
            'R' | 'C' => {
                let Some(second) = parts.next() else {
                    break;
                };
                let status = if letter == 'R' {
                    GitFileStatus::Renamed
                } else {
                    GitFileStatus::Added
                };
                let old = (letter == 'R').then_some(first);
                (status, second, old)
            }
            'A' => (GitFileStatus::Added, first, None),
            'D' => (GitFileStatus::Deleted, first, None),
            'U' => (GitFileStatus::Conflicted, first, None),
            _ => (GitFileStatus::Modified, first, None),
        };
        list.push(NameStatus {
            status,
            path,
            old_path,
        });
    }
    list
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct NumStat {
    pub(super) path: String,
    pub(super) additions: u32,
    pub(super) deletions: u32,
    pub(super) binary: bool,
}

pub(super) fn parse_numstat(out: &[u8]) -> Vec<NumStat> {
    let mut parts = out.split(|byte| *byte == 0).map(lossy);
    let mut list = Vec::new();
    while let Some(record) = parts.next() {
        let mut fields = record.splitn(3, '\t');
        let (Some(added), Some(deleted), Some(path)) =
            (fields.next(), fields.next(), fields.next())
        else {
            continue;
        };
        let path = if path.is_empty() {
            let _old = parts.next();
            match parts.next() {
                Some(new) => new,
                None => break,
            }
        } else {
            path.to_owned()
        };
        let binary = added == "-" && deleted == "-";
        list.push(NumStat {
            path,
            additions: added.parse().unwrap_or(0),
            deletions: deleted.parse().unwrap_or(0),
            binary,
        });
    }
    list
}

fn merge_stats(statuses: &[NameStatus], numstats: &[NumStat]) -> Vec<GitDiffFile> {
    let counts: HashMap<&str, &NumStat> = numstats.iter().map(|n| (n.path.as_str(), n)).collect();
    statuses
        .iter()
        .map(|entry| {
            let count = counts.get(entry.path.as_str());
            GitDiffFile {
                path: entry.path.clone(),
                old_path: entry.old_path.clone(),
                status: entry.status,
                additions: count.map_or(0, |c| c.additions),
                deletions: count.map_or(0, |c| c.deletions),
                binary: count.is_some_and(|c| c.binary),
                too_large: false,
            }
        })
        .collect()
}

impl Git {
    pub(super) async fn tracked(
        &self,
        range: &[String],
        ignore_whitespace: bool,
        with_patch: bool,
        only: Option<&str>,
    ) -> Result<(Vec<GitDiffFile>, HashMap<String, String>, bool), RpcError> {
        let mut base: Vec<&str> = vec![
            "diff",
            "--relative",
            "--no-color",
            "--no-ext-diff",
            "--src-prefix=a/",
            "--dst-prefix=b/",
            "-M",
        ];
        if ignore_whitespace {
            base.push("-w");
        }
        base.extend(range.iter().map(String::as_str));
        let with = |extra: &[&'static str]| {
            let mut args = base.clone();
            args.extend_from_slice(extra);
            args.push("--");
            args
        };
        let numstat = self.listing(&with(&["--numstat", "-z"]), 0).await?;
        let statuses = self.listing(&with(&["--name-status", "-z"]), 0).await?;
        let mut files = merge_stats(&parse_name_status(&statuses), &parse_numstat(&numstat));
        if !with_patch {
            return Ok((files, HashMap::new(), false));
        }
        let mut patch_args = with(&[]);
        let scoped: Vec<String> = match only {
            Some(only) => files
                .iter()
                .filter(|file| file.path == only || file.old_path.as_deref() == Some(only))
                .flat_map(|file| std::iter::once(&file.path).chain(&file.old_path))
                .map(|path| format!(":(literal){path}"))
                .collect(),
            None => Vec::new(),
        };
        if only.is_some() && scoped.is_empty() {
            return Ok((files, HashMap::new(), false));
        }
        patch_args.extend(scoped.iter().map(String::as_str));
        let (text, truncated) = self.patch(&patch_args).await?;
        let patches = split_patch(&text);
        if truncated {
            for file in &mut files {
                if !file.binary
                    && file.additions + file.deletions > 0
                    && !patches.contains_key(&header_for(file))
                {
                    file.too_large = true;
                }
            }
        }
        Ok((files, patches, truncated))
    }

    fn untracked_paths(&self, listed: &[u8]) -> Vec<String> {
        listed
            .split(|byte| *byte == 0)
            .filter(|part| !part.is_empty())
            .map(lossy)
            .take(MAX_UNTRACKED)
            .collect()
    }

    pub(super) async fn untracked(&self, with_patch: bool) -> Result<Vec<Untracked>, RpcError> {
        let listed = self
            .listing(&["ls-files", "--others", "--exclude-standard", "-z"], 0)
            .await?;
        Ok(self
            .untracked_paths(&listed)
            .into_iter()
            .filter_map(|path| untracked_file(&self.root, path, with_patch))
            .collect())
    }

    pub async fn diff(
        &self,
        params: &GitDiffParams,
        checkpoints: Option<(String, String)>,
    ) -> Result<GitDiff, RpcError> {
        if !self.is_repo().await {
            return Err(RpcError::new(ErrorCode::NotARepository));
        }
        let (range, base_ref, include_untracked) = match params.scope {
            DiffScope::Base => {
                let base = match params.base.clone() {
                    Some(base) => base,
                    None => self.default_base().await.ok_or_else(|| bad_ref("base"))?,
                };
                (vec![self.merge_base(&base).await?], Some(base), true)
            }
            DiffScope::Uncommitted => (vec![self.head_or_empty().await?], None, true),
            DiffScope::Commit => {
                let commit = params.commit.as_deref().ok_or_else(|| bad_ref("commit"))?;
                let sha = self.resolve(commit).await?;
                let parent = match self
                    .line(&["rev-parse", "--verify", "-q", &format!("{sha}^")])
                    .await
                {
                    Some(parent) => parent,
                    None => self.empty_tree().await?,
                };
                (vec![parent, sha], None, false)
            }
            DiffScope::Turn | DiffScope::Thread => {
                let (from, to) = checkpoints.ok_or_else(missing_checkpoint)?;
                let mut range = Vec::new();
                for reference in [from, to] {
                    let commit = format!("{reference}^{{commit}}");
                    if self
                        .line(&["rev-parse", "--verify", "-q", &commit])
                        .await
                        .is_none()
                    {
                        return Err(missing_checkpoint());
                    }
                    range.push(commit);
                }
                (range, None, false)
            }
        };
        let (mut files, mut patches, truncated) = self
            .tracked(
                &range,
                params.ignore_whitespace,
                true,
                params.path.as_deref(),
            )
            .await?;
        if include_untracked {
            for mut untracked in self.untracked(true).await? {
                if let Some(patch) = untracked.patch {
                    patches.insert(header_for(&untracked.file), patch);
                }
                untracked.file.too_large = false;
                files.push(untracked.file);
            }
        }
        let mut diff = assemble(base_ref, files, &patches, params.path.as_deref());
        diff.truncated |= truncated;
        Ok(diff)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numstat_handles_renames_and_binary() {
        let out = b"3\t1\tsrc/a.rs\0-\t-\timg.png\x000\t0\t\0old name.txt\0new name.txt\0";
        let parsed = parse_numstat(out);
        assert_eq!(parsed.len(), 3);
        assert_eq!(parsed[0].additions, 3);
        assert_eq!(parsed[0].deletions, 1);
        assert!(parsed[1].binary);
        assert_eq!(parsed[2].path, "new name.txt");
    }

    #[test]
    fn name_status_maps_letters_to_codes() {
        let out = b"M\0a.rs\0A\0b.rs\0D\0c.rs\0R087\0old.rs\0new.rs\0U\0d.rs\0T\0e.rs\0";
        let parsed = parse_name_status(out);
        let codes: Vec<GitFileStatus> = parsed.iter().map(|p| p.status).collect();
        assert_eq!(
            codes,
            vec![
                GitFileStatus::Modified,
                GitFileStatus::Added,
                GitFileStatus::Deleted,
                GitFileStatus::Renamed,
                GitFileStatus::Conflicted,
                GitFileStatus::Modified,
            ]
        );
        assert_eq!(parsed[3].old_path.as_deref(), Some("old.rs"));
        assert_eq!(parsed[3].path, "new.rs");
    }

    #[test]
    fn patch_splits_by_header_and_quotes_special_paths() {
        let patch = "diff --git a/x y.txt b/x y.txt\n@@ -1 +1 @@\n-a\n+b\ndiff --git \"a/t\\tab\" \"b/t\\tab\"\n@@ -1 +1 @@\n-c\n+d\n";
        let split = split_patch(patch);
        assert_eq!(split.len(), 2);
        assert!(split.contains_key("diff --git a/x y.txt b/x y.txt"));
        let quoted = format!(
            "diff --git {} {}",
            quote_path("a/", "t\tab"),
            quote_path("b/", "t\tab")
        );
        assert!(split[&quoted].ends_with("+d\n"));
        assert_eq!(quote_path("b/", "中文.md"), "b/中文.md");
    }

    #[test]
    fn new_file_patch_counts_lines_and_marks_missing_newline() {
        let patch = new_file_patch("a.txt", "100644", "one\ntwo");
        assert!(patch.contains("@@ -0,0 +1,2 @@\n+one\n+two\n\\ No newline at end of file\n"));
        let single = new_file_patch("b.txt", "100644", "x\n");
        assert!(single.contains("@@ -0,0 +1 @@\n+x\n"));
    }
}
