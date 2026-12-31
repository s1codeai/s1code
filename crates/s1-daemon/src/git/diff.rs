use super::*;
use crate::checkpoint::snapshot::TempIndex;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Patches {
    Skip,
    Preview,
    Expand,
}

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
                file.too_large = true;
            } else {
                out.patch.push_str(patch);
            }
        }
        out.files.push(file);
    }
    out
}

fn line_count(bytes: &[u8]) -> u32 {
    memchr::memchr_iter(b'\n', bytes).count() as u32
        + u32::from(!bytes.is_empty() && !bytes.ends_with(b"\n"))
}

fn untracked_file(root: &Path, path: String, patches: Patches) -> Option<Untracked> {
    let with_patch = patches != Patches::Skip;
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
    let mut bytes = Vec::with_capacity(if readable {
        size as usize
    } else {
        BINARY_SNIFF_BYTES
    });
    let mut handle = std::fs::File::open(&full).ok()?;
    if readable {
        handle.read_to_end(&mut bytes).ok()?;
    } else {
        (&mut handle)
            .take(BINARY_SNIFF_BYTES as u64)
            .read_to_end(&mut bytes)
            .ok()?;
    }
    file.binary = bytes[..bytes.len().min(BINARY_SNIFF_BYTES)].contains(&0);
    if file.binary {
        let patch = with_patch.then(|| binary_patch(&file.path));
        return Some(Untracked { file, patch });
    }
    if !readable {
        return Some(Untracked { file, patch: None });
    }
    file.additions = line_count(&bytes);
    file.too_large = file.too_large || file.additions > TOO_LARGE_LINES;
    let patch = match patches {
        Patches::Skip => None,
        Patches::Preview if file.too_large => None,
        Patches::Preview | Patches::Expand => Some(new_file_patch(
            &file.path,
            mode(&meta),
            &String::from_utf8_lossy(&bytes),
        )),
    };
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
    let lines = line_count(text.as_bytes());
    out.push_str(&format!(
        "--- /dev/null\n+++ {}\n@@ -0,0 +1{} @@\n",
        quote_path("b/", path),
        if lines == 1 {
            String::new()
        } else {
            format!(",{lines}")
        }
    ));
    out.reserve(text.len() + lines as usize);
    for line in text.lines() {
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
                additions: count.and_then(|c| c.additions).unwrap_or(0),
                deletions: count.and_then(|c| c.deletions).unwrap_or(0),
                binary: count.is_some_and(|c| c.binary),
                too_large: false,
            }
        })
        .collect()
}

impl Git {
    fn review_command(&self, args: &[&str], index: Option<&TempIndex>) -> GitCommand {
        match index {
            None => self.command(args),
            Some(index) => {
                let mut scoped = vec![
                    "-c",
                    "core.splitIndex=false",
                    "-c",
                    "splitIndex.sharedIndexExpire=never",
                ];
                scoped.extend_from_slice(args);
                self.command(&scoped).env("GIT_INDEX_FILE", &index.0)
            }
        }
    }

    pub(super) async fn tracked(
        &self,
        range: &[String],
        ignore_whitespace: bool,
        patches: Patches,
        only: Option<&str>,
        index: Option<&TempIndex>,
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
        let with = |until: &[&'static str], format: &[&'static str]| {
            let mut args = base.clone();
            args.extend_from_slice(until);
            args.extend_from_slice(format);
            args.push("--");
            args
        };
        let list = async |until: &[&'static str]| {
            let args = with(until, &["--name-status", "-z"]);
            let listed = self.run_listing(&args, 0, self.review_command(&args, index));
            Ok::<_, RpcError>(parse_name_status(&listed.await?))
        };
        let worktree = range.len() == 1 && index.is_none();
        let mut until = self.end_of(worktree && patches != Patches::Skip).await;
        let mut known = None;
        let mut scoped = Vec::new();
        if only.is_some() || patches == Patches::Skip {
            let mut statuses = list(until).await?;
            if let Some(path) = only {
                statuses.retain(|file| file.path == path || file.old_path.as_deref() == Some(path));
                scoped = statuses
                    .iter()
                    .flat_map(|file| std::iter::once(&file.path).chain(&file.old_path))
                    .map(|path| format!(":(literal){path}"))
                    .collect();
            }
            if statuses.is_empty() {
                return Ok((Vec::new(), HashMap::new(), false));
            }
            if patches == Patches::Skip {
                until = self.end_of(worktree).await;
            }
            known = Some(statuses);
        }
        let mut numstat_args = with(until, &["--numstat", "-z"]);
        if !scoped
            .iter()
            .any(|path| path.contains(char::REPLACEMENT_CHARACTER))
        {
            numstat_args.extend(scoped.iter().map(String::as_str));
        }
        let numstat = self.run_listing(&numstat_args, 0, self.review_command(&numstat_args, index));
        if let (Patches::Skip, Some(statuses)) = (patches, &known) {
            let files = merge_stats(statuses, &parse_numstat(&numstat.await?));
            return Ok((files, HashMap::new(), false));
        }
        let statuses = async {
            match known {
                Some(statuses) => Ok(statuses),
                None => list(until).await,
            }
        };
        let mut patch_args = with(until, &[]);
        patch_args.extend(scoped.iter().map(String::as_str));
        let patch = self.patch(&patch_args, self.review_command(&patch_args, index));
        let (statuses, numstat, (text, truncated)) = tokio::try_join!(statuses, numstat, patch)?;
        let mut files = merge_stats(&statuses, &parse_numstat(&numstat));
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

    async fn end_of(&self, worktree: bool) -> &'static [&'static str] {
        if worktree && self.checkout_matches_head().await {
            &["HEAD"]
        } else {
            &[]
        }
    }

    async fn checkout_matches_head(&self) -> bool {
        let args = [
            "diff-index",
            "--relative",
            "--name-only",
            "-z",
            "HEAD",
            "--",
        ];
        self.listing(&args, 0)
            .await
            .is_ok_and(|changed| changed.is_empty())
    }

    fn untracked_files(
        &self,
        listed: &[u8],
        patches: Patches,
        include: impl Fn(&str) -> bool,
    ) -> Vec<Untracked> {
        listed
            .split(|byte| *byte == 0)
            .filter(|part| !part.is_empty())
            .take(MAX_UNTRACKED)
            .map(String::from_utf8_lossy)
            .filter(|path| include(path))
            .filter_map(|path| untracked_file(&self.root, path.into_owned(), patches))
            .collect()
    }

    async fn list_untracked(&self) -> Result<Vec<u8>, RpcError> {
        self.listing(&["ls-files", "--others", "--exclude-standard", "-z"], 0)
            .await
    }

    pub(super) async fn untracked(&self, patches: Patches) -> Result<Vec<Untracked>, RpcError> {
        self.untracked_matching(patches, |_| true).await
    }

    pub(super) async fn untracked_matching(
        &self,
        patches: Patches,
        include: impl Fn(&str) -> bool,
    ) -> Result<Vec<Untracked>, RpcError> {
        Ok(self.untracked_files(&self.list_untracked().await?, patches, include))
    }

    async fn review_untracked(
        &self,
        patches: Patches,
        only: Option<&str>,
    ) -> Result<(Vec<Untracked>, Option<TempIndex>), RpcError> {
        let (listed, sparse) = tokio::join!(
            self.list_untracked(),
            self.line(&["config", "--bool", "core.sparseCheckout"]),
        );
        let listed = listed?;
        if sparse.as_deref() != Some("true") {
            let include = |path: &str| only.is_none_or(|wanted| path == wanted);
            return Ok((self.untracked_files(&listed, patches, include), None));
        }
        let mut untracked = self.untracked_files(&listed, patches, |_| true);
        let index = self.sparse_review_index(&mut untracked).await?;
        Ok((untracked, Some(index)))
    }

    async fn sparse_review_index(
        &self,
        untracked: &mut Vec<Untracked>,
    ) -> Result<TempIndex, RpcError> {
        let locate = ["rev-parse", "--path-format=absolute", "--git-path", "index"];
        let path = PathBuf::from(
            self.line(&locate)
                .await
                .ok_or_else(|| git_failed(&locate))?,
        );
        let directory = path.parent().ok_or_else(|| git_failed(&locate))?;
        let index = TempIndex::new(directory);
        let mtime = match tokio::fs::metadata(&path).await {
            Ok(metadata) => {
                tokio::fs::copy(&path, &index.0)
                    .await
                    .map_err(RpcError::internal)?;
                let expand = ["update-index", "--no-split-index"];
                self.run(&expand, self.review_command(&expand, Some(&index)))
                    .await?;
                Some(metadata.modified().map_err(RpcError::internal)?)
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                let empty = ["read-tree", "--empty"];
                self.run(&empty, self.review_command(&empty, Some(&index)))
                    .await?;
                None
            }
            Err(error) => return Err(RpcError::internal(error)),
        };
        self.add_sparse_review_paths(&index, untracked).await?;
        if let Some(mtime) = mtime {
            let file = tokio::fs::File::options()
                .write(true)
                .open(&index.0)
                .await
                .map_err(RpcError::internal)?;
            file.into_std()
                .await
                .set_times(std::fs::FileTimes::new().set_modified(mtime))
                .map_err(RpcError::internal)?;
        }
        Ok(index)
    }

    async fn add_sparse_review_paths(
        &self,
        index: &TempIndex,
        untracked: &mut Vec<Untracked>,
    ) -> Result<(), RpcError> {
        if untracked.is_empty() {
            return Ok(());
        }
        let deletions = self
            .listing(
                &[
                    "diff",
                    "--cached",
                    "--name-only",
                    "--diff-filter=D",
                    "-z",
                    "--",
                ],
                0,
            )
            .await?;
        let removed: HashSet<_> = deletions.split(|byte| *byte == 0).collect();
        untracked.retain(|item| !removed.contains(item.file.path.as_bytes()));
        let mut paths = Vec::new();
        for item in untracked.iter().filter(|item| !item.file.too_large) {
            paths.extend_from_slice(item.file.path.as_bytes());
            paths.push(0);
        }
        if paths.is_empty() {
            return Ok(());
        }
        let sparse_add = self
            .line(&["--version"])
            .await
            .and_then(|version| git_release(&version))
            .is_none_or(|release| release >= (2, 34));
        let mut args = vec!["-c", "core.preloadIndex=false", "--literal-pathspecs"];
        if !sparse_add {
            args.extend(["-c", "core.sparseCheckout=false"]);
        }
        args.push("add");
        if sparse_add {
            args.push("--sparse");
        }
        args.extend([
            "--intent-to-add",
            "--pathspec-from-file=-",
            "--pathspec-file-nul",
        ]);
        self.run(
            &["add"],
            self.review_command(&args, Some(index)).stdin(paths),
        )
        .await?;
        Ok(())
    }

    pub async fn diff(
        &self,
        params: &GitDiffParams,
        checkpoints: Option<(String, String)>,
    ) -> Result<GitDiff, RpcError> {
        self.require_repo().await?;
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
        let mode = if params.stat_only {
            Patches::Skip
        } else if params.path.is_some() {
            Patches::Expand
        } else {
            Patches::Preview
        };
        let (mut untracked, index) = if include_untracked {
            self.review_untracked(mode, params.path.as_deref()).await?
        } else {
            (Vec::new(), None)
        };
        let (mut files, mut patches, truncated) = self
            .tracked(
                &range,
                params.ignore_whitespace,
                mode,
                params.path.as_deref(),
                index.as_ref(),
            )
            .await?;
        if index.is_some() {
            mark_review_untracked(&mut files, &mut untracked);
        }
        for mut item in untracked {
            if let Some(patch) = item.patch {
                patches.insert(header_for(&item.file), patch);
            }
            if mode == Patches::Skip || item.file.additions == 0 {
                item.file.too_large = false;
            }
            files.push(item.file);
        }
        let mut diff = assemble(base_ref, files, &patches, params.path.as_deref());
        diff.truncated |= truncated;
        Ok(diff)
    }
}

fn git_release(version: &str) -> Option<(u32, u32)> {
    let mut parts = version.strip_prefix("git version ")?.split('.');
    Some((parts.next()?.parse().ok()?, parts.next()?.parse().ok()?))
}

fn mark_review_untracked(files: &mut [GitDiffFile], untracked: &mut Vec<Untracked>) {
    let names: HashSet<_> = untracked
        .iter()
        .map(|item| item.file.path.as_str())
        .collect();
    let mut represented = HashSet::new();
    for file in files {
        if file.status == GitFileStatus::Added && names.contains(file.path.as_str()) {
            file.status = GitFileStatus::Untracked;
        }
        represented.insert(file.path.as_str());
    }
    untracked.retain(|item| !represented.contains(item.file.path.as_str()));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preview_cap_leaves_omitted_files_available_for_path_loading() {
        let names: Vec<_> = (0..22).map(|index| format!("file-{index}.txt")).collect();
        let statuses = names
            .iter()
            .map(|path| NameStatus {
                path: path.clone(),
                old_path: None,
                status: GitFileStatus::Modified,
            })
            .collect::<Vec<_>>();
        let files = merge_stats(&statuses, &[]);
        let patches = files
            .iter()
            .map(|file| (header_for(file), "x".repeat(TOO_LARGE_PATCH_BYTES)))
            .collect();
        let path = names.last().unwrap();
        let expanded = assemble(None, files.clone(), &patches, Some(path));
        assert_eq!(expanded.patch.len(), TOO_LARGE_PATCH_BYTES);
        let preview = assemble(None, files, &patches, None);
        assert!(preview.truncated);
        assert!(preview.files.last().unwrap().too_large);
        assert!(!preview.files.first().unwrap().too_large);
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
    fn a_count_that_does_not_fit_keeps_the_file_with_zero_lines() {
        let files = merge_stats(
            &parse_name_status(b"M\0big.txt\0"),
            &parse_numstat(b"4294967296\t3\tbig.txt\0"),
        );
        assert_eq!(files.len(), 1);
        assert_eq!((files[0].additions, files[0].deletions), (0, 3));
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

    #[test]
    fn untracked_previews_omit_oversized_bodies_before_assembly() {
        let root = tempfile::tempdir().unwrap();
        let path = "long.txt";
        let bytes = b"line\r\n".repeat(TOO_LARGE_LINES as usize);
        std::fs::write(root.path().join(path), [bytes.as_slice(), b"last"].concat()).unwrap();
        let preview = untracked_file(root.path(), path.into(), Patches::Preview).unwrap();
        assert_eq!(preview.file.additions, TOO_LARGE_LINES + 1);
        assert!(preview.file.too_large);
        assert!(preview.patch.is_none());
        let expanded = untracked_file(root.path(), path.into(), Patches::Expand).unwrap();
        assert_eq!(expanded.file, preview.file);
        assert!(
            expanded
                .patch
                .unwrap()
                .ends_with("+last\n\\ No newline at end of file\n")
        );
        std::fs::write(
            root.path().join(path),
            vec![b'x'; TOO_LARGE_PATCH_BYTES + 1],
        )
        .unwrap();
        let wide = untracked_file(root.path(), path.into(), Patches::Preview).unwrap();
        assert_eq!(wide.file.additions, 1);
        assert!(wide.file.too_large);
        assert!(wide.patch.is_none());
    }

    #[test]
    fn untracked_selection_is_literal_and_respects_the_listing_cap() {
        let dir = tempfile::tempdir().unwrap();
        let git = Git::new(dir.path(), None);
        let path = "file[1].txt";
        std::fs::write(dir.path().join(path), b"first\r\n\xff\nlast").unwrap();
        std::fs::write(dir.path().join("other.txt"), b"other").unwrap();
        let listed = b"other.txt\0file[1].txt\0";
        let selected = git.untracked_files(listed, Patches::Skip, |name| name == path);
        assert_eq!(selected.len(), 1);
        assert_eq!(selected[0].file.path, path);
        assert_eq!(selected[0].file.additions, 3);
        assert!(selected[0].patch.is_none());
        let mut capped = b"other.txt\0".repeat(MAX_UNTRACKED - 1);
        capped.extend_from_slice(listed);
        assert!(
            git.untracked_files(&capped, Patches::Expand, |name| name == path)
                .is_empty()
        );
    }

    #[tokio::test]
    async fn path_diff_preserves_renames_and_sparse_untracked_files() {
        use crate::checkpoint::snapshot::tests::{git, repository};
        let dir = repository(true).await;
        let root = dir.path();
        let repo = Git::new(root, None);
        git(root, &["mv", "kept.txt", "new[1].txt"]).await;
        std::fs::write(root.join("new[1].txt"), "kept\nadd\n").unwrap();
        std::fs::write(root.join("new1.txt"), "other\n").unwrap();
        let mut params = GitDiffParams {
            thread_id: "thr_test".into(),
            scope: DiffScope::Uncommitted,
            base: None,
            commit: None,
            turn_id: None,
            ignore_whitespace: false,
            stat_only: false,
            path: Some("kept.txt".into()),
        };
        let old = repo.diff(&params, None).await.unwrap();
        assert_eq!(old.files.len(), 1);
        assert_eq!(old.files[0].old_path.as_deref(), Some("kept.txt"));
        assert_eq!(old.files[0].additions, 1);
        assert!(old.patch.contains("+add"));
        params.path = Some("new[1].txt".into());
        assert_eq!(repo.diff(&params, None).await.unwrap(), old);
        params.path = Some("new1.txt".into());
        let ordinary = repo.diff(&params, None).await.unwrap();
        assert_eq!(ordinary.files.len(), 1);
        assert_eq!(ordinary.files[0].status, GitFileStatus::Untracked);
        assert!(ordinary.patch.contains("+other"));
        git(root, &["sparse-checkout", "init", "--cone"]).await;
        let sparse = repo.diff(&params, None).await.unwrap();
        assert_eq!(sparse.files, ordinary.files);
        assert!(sparse.patch.contains("+other"));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn path_stats_preserve_non_utf8_names_and_rename_sources() {
        use crate::checkpoint::snapshot::tests::{git, repository};
        use std::os::unix::ffi::OsStrExt;
        let dir = repository(true).await;
        let root = dir.path();
        let repo = Git::new(root, None);
        for (path, bytes) in [
            (b"old\xff.txt".as_slice(), b"first\nsecond\n".as_slice()),
            (b"image\xfe.bin", b"x\0y"),
        ] {
            let blob = repo
                .command(&["hash-object", "-w", "--stdin"])
                .stdin(bytes.to_vec())
                .run()
                .await
                .unwrap();
            repo.command(&[
                "update-index",
                "--add",
                "--cacheinfo",
                "100644",
                lossy(&blob.stdout).trim(),
            ])
            .arg(std::ffi::OsStr::from_bytes(path))
            .run()
            .await
            .unwrap();
        }
        let tree = git(root, &["write-tree"]).await.trim().to_owned();
        let range = ["HEAD".into(), tree.clone()];
        for name in ["old\u{fffd}.txt", "image\u{fffd}.bin"] {
            let (files, ..) = repo
                .tracked(&range, false, Patches::Skip, Some(name), None)
                .await
                .unwrap();
            assert_eq!(files[0].binary, name.ends_with(".bin"));
            assert_eq!(files[0].additions, if files[0].binary { 0 } else { 2 });
        }
        git(root, &["read-tree", "HEAD"]).await;
        std::fs::write(root.join("new.txt"), "first\nsecond\n").unwrap();
        git(root, &["add", "-f", "new.txt"]).await;
        let renamed = git(root, &["write-tree"]).await.trim().to_owned();
        let (files, ..) = repo
            .tracked(
                &[tree, renamed],
                false,
                Patches::Skip,
                Some("new.txt"),
                None,
            )
            .await
            .unwrap();
        assert_eq!(files[0].status, GitFileStatus::Renamed);
        assert_eq!(files[0].additions, 0);
    }
}
