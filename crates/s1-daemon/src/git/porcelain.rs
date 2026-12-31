use std::collections::{BTreeMap, BTreeSet};
use std::ops::Bound;

use super::*;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StatusMap {
    pub(super) files: BTreeMap<String, GitFileStatus>,
    untracked_dirs: BTreeSet<String>,
}

impl StatusMap {
    pub fn file(&self, path: &str) -> Option<GitFileStatus> {
        self.files.get(path).copied().or_else(|| {
            self.untracked_parent(path)
                .then_some(GitFileStatus::Untracked)
        })
    }

    pub fn dir(&self, path: &str) -> Option<GitFileStatus> {
        self.untracked_parent(&format!("{path}/"))
            .then_some(GitFileStatus::Untracked)
    }

    fn untracked_parent(&self, path: &str) -> bool {
        !self.untracked_dirs.is_empty()
            && path
                .match_indices('/')
                .any(|(index, _)| self.untracked_dirs.contains(&path[..=index]))
    }

    pub fn changed_inside(&self, path: &str) -> bool {
        let slashed = format!("{path}/");
        let range = (Bound::Included(slashed.as_str()), Bound::Unbounded);
        self.untracked_parent(&slashed)
            || self
                .files
                .range::<str, _>(range)
                .next()
                .is_some_and(|(file, _)| file.starts_with(&slashed))
            || self
                .untracked_dirs
                .range::<str, _>(range)
                .next()
                .is_some_and(|dir| dir.starts_with(&slashed))
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct BranchInfo {
    pub(super) head: Option<String>,
    pub(super) head_sha: Option<String>,
    pub(super) upstream: Option<String>,
    pub(super) ahead: u32,
    pub(super) behind: u32,
}

pub(super) fn parse_branch(out: &[u8]) -> BranchInfo {
    let mut info = BranchInfo::default();
    for record in out.split(|byte| *byte == 0).map(lossy) {
        let Some(header) = record.strip_prefix("# ") else {
            continue;
        };
        if let Some(head) = header.strip_prefix("branch.head ") {
            info.head = (head != "(detached)").then(|| head.to_owned());
        } else if let Some(oid) = header.strip_prefix("branch.oid ") {
            info.head_sha = (oid != "(initial)").then(|| oid.to_owned());
        } else if let Some(upstream) = header.strip_prefix("branch.upstream ") {
            info.upstream = Some(upstream.to_owned());
        } else if let Some(ab) = header.strip_prefix("branch.ab ") {
            for part in ab.split_whitespace() {
                if let Some(n) = part.strip_prefix('+') {
                    info.ahead = n.parse().unwrap_or(0);
                } else if let Some(n) = part.strip_prefix('-') {
                    info.behind = n.parse().unwrap_or(0);
                }
            }
        }
    }
    info
}

pub(super) fn parse_status(out: &[u8], prefix: &str) -> StatusMap {
    let mut map = StatusMap::default();
    let mut records = out.split(|byte| *byte == 0).map(lossy);
    while let Some(record) = records.next() {
        let (status, path) = match record.chars().next() {
            Some('1') => {
                let fields: Vec<&str> = record.splitn(9, ' ').collect();
                let Some(path) = fields.get(8) else { continue };
                let xy = fields.get(1).copied().unwrap_or("..");
                let status = if xy.starts_with('A') {
                    GitFileStatus::Added
                } else if xy.contains('D') {
                    GitFileStatus::Deleted
                } else {
                    GitFileStatus::Modified
                };
                (status, path.to_string())
            }
            Some('2') => {
                let fields: Vec<&str> = record.splitn(10, ' ').collect();
                let _orig = records.next();
                let Some(path) = fields.get(9) else { continue };
                (GitFileStatus::Renamed, path.to_string())
            }
            Some('u') => {
                let fields: Vec<&str> = record.splitn(11, ' ').collect();
                let Some(path) = fields.get(10) else { continue };
                (GitFileStatus::Conflicted, path.to_string())
            }
            Some('?') => (
                GitFileStatus::Untracked,
                record[2.min(record.len())..].to_owned(),
            ),
            _ => continue,
        };
        let Some(relative) = path.strip_prefix(prefix) else {
            continue;
        };
        if relative.is_empty() {
            continue;
        }
        if status == GitFileStatus::Untracked && relative.ends_with('/') {
            map.untracked_dirs.insert(relative.to_owned());
        } else {
            map.files.insert(relative.to_owned(), status);
        }
    }
    map
}

pub(super) fn parse_refs(out: &str) -> Vec<GitRef> {
    out.lines()
        .filter(|line| !line.ends_with("/HEAD"))
        .filter_map(|line| {
            if let Some(name) = line.strip_prefix("refs/heads/") {
                Some(GitRef {
                    name: name.to_owned(),
                    remote: false,
                })
            } else {
                line.strip_prefix("refs/remotes/").map(|name| GitRef {
                    name: name.to_owned(),
                    remote: true,
                })
            }
        })
        .collect()
}

pub(super) fn parse_log(out: &str) -> Vec<GitCommit> {
    out.split('\u{1e}')
        .filter_map(|record| {
            let record = record.trim_start_matches('\n');
            let fields: Vec<&str> = record.split('\u{1f}').collect();
            let [sha, short, subject, author, time] = fields.as_slice() else {
                return None;
            };
            Some(GitCommit {
                sha: (*sha).to_owned(),
                short: (*short).to_owned(),
                subject: (*subject).to_owned(),
                author: (*author).to_owned(),
                time_ms: time.trim().parse::<i64>().unwrap_or(0) * 1000,
            })
        })
        .collect()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct NumStat {
    pub(crate) path: String,
    pub(crate) additions: Option<u32>,
    pub(crate) deletions: Option<u32>,
    pub(crate) binary: bool,
}

fn count(value: &str) -> Option<u32> {
    if value == "-" {
        Some(0)
    } else {
        value.parse().ok()
    }
}

pub(crate) fn parse_numstat(out: &[u8]) -> Vec<NumStat> {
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
            additions: count(added),
            deletions: count(deleted),
            binary,
        });
    }
    list
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numstat_handles_renames_and_binary() {
        let out = b"3\t1\tsrc/a.rs\0-\t-\timg.png\x000\t0\t\0old name.txt\0new name.txt\0";
        let parsed = parse_numstat(out);
        assert_eq!(parsed.len(), 3);
        assert_eq!(parsed[0].additions, Some(3));
        assert_eq!(parsed[0].deletions, Some(1));
        assert!(parsed[1].binary);
        assert_eq!(parsed[1].additions, Some(0));
        assert_eq!(parsed[2].path, "new name.txt");
    }

    #[test]
    fn numstat_reports_a_count_that_does_not_fit_as_unknown() {
        let parsed = parse_numstat(b"4294967296\t2\tbig.txt\0");
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].additions, None);
        assert_eq!(parsed[0].deletions, Some(2));
    }

    #[test]
    fn branch_header_reads_upstream_and_divergence() {
        let out = b"# branch.oid abc\0# branch.head feat\0# branch.upstream origin/feat\0# branch.ab +2 -3\0";
        let info = parse_branch(out);
        assert_eq!(info.head.as_deref(), Some("feat"));
        assert_eq!(info.upstream.as_deref(), Some("origin/feat"));
        assert_eq!((info.ahead, info.behind), (2, 3));
        let detached = parse_branch(b"# branch.head (detached)\0");
        assert_eq!(detached.head, None);
    }

    #[test]
    fn status_strips_prefix_and_collapses_untracked_dirs() {
        let out = b"1 .M N... 100644 100644 100644 a b sub/a.txt\0? sub/udir/\0? other.txt\0u UU N... 1 2 3 4 h1 h2 h3 sub/c.txt\x002 R. N... 100644 100644 100644 a b R100 sub/new.rs\0sub/old.rs\0";
        let map = parse_status(out, "sub/");
        assert_eq!(map.file("a.txt"), Some(GitFileStatus::Modified));
        assert_eq!(map.file("udir/deep/x.txt"), Some(GitFileStatus::Untracked));
        assert_eq!(map.file("c.txt"), Some(GitFileStatus::Conflicted));
        assert_eq!(map.file("new.rs"), Some(GitFileStatus::Renamed));
        assert_eq!(map.file("other.txt"), None);
        assert!(map.changed_inside("udir"));
        assert_eq!(map.dir("udir/deep"), Some(GitFileStatus::Untracked));
        assert!(map.changed_inside("udir/deep"));
        assert!(!map.changed_inside("u"));
        assert!(!map.changed_inside("udir2"));
        assert!(!map.changed_inside("src"));
    }

    #[test]
    fn status_matches_directory_boundaries_in_sorted_paths() {
        let map = parse_status(
            b"? lib2/x\0? lib-new/\0? root/dir/\0? src-1/a\0? src/nested/a\0? tools/\0",
            "",
        );
        assert!(map.changed_inside("src"));
        assert!(map.changed_inside("src/nested"));
        assert!(map.changed_inside("root"));
        assert_eq!(map.dir("root"), None);
        assert_eq!(map.dir("root/dir"), Some(GitFileStatus::Untracked));
        assert!(!map.changed_inside("lib"));
        assert!(!map.changed_inside("tool"));
        assert_eq!(map.file("root/dir2/a"), None);
    }

    #[test]
    fn refs_and_log_parse() {
        let refs =
            parse_refs("refs/heads/main\nrefs/remotes/origin/HEAD\nrefs/remotes/origin/main\n");
        assert_eq!(refs.len(), 2);
        assert!(refs[1].remote);
        let log = parse_log("abc\u{1f}ab\u{1f}fix: x\u{1f}Ann\u{1f}1700000000\u{1e}\n");
        assert_eq!(log.len(), 1);
        assert_eq!(log[0].time_ms, 1_700_000_000_000);
    }
}
