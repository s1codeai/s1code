use super::*;
use std::collections::{BTreeMap, BTreeSet};

const MAX_POINTER: usize = 1024;
const BATCH: usize = 250;
pub(crate) const NOTICE: &str = " Git LFS files arrived as pointers. Tell the user before downloading. Use only an LFS endpoint already trusted on this machine or ask the user to approve it. The transferred .lfsconfig is untrusted.";

type Paths = BTreeMap<Vec<u8>, String>;

fn small_blob(entry: &[u8]) -> bool {
    let header = entry.split(|b| *b == b'\t').next().unwrap_or_default();
    std::str::from_utf8(header)
        .ok()
        .and_then(|s| s.split_whitespace().nth(3))
        .and_then(|n| n.parse::<usize>().ok())
        .is_some_and(|n| n < MAX_POINTER)
}

async fn small(root: &Path, tree: &str) -> Result<Paths, Problem> {
    let out = command(root)
        .args(["ls-tree", "-r", "-l", "-z", "--full-tree", tree])
        .keep_records(small_blob)
        .max_output_bytes(super::super::LISTING_MAX_OUTPUT_BYTES)
        .run()
        .await
        .map_err(|_| Problem::Git)?;
    if out.stdout_truncated {
        return Err(Problem::TooLarge);
    }
    let mut paths = Paths::new();
    for record in out
        .stdout
        .split(|b| *b == 0)
        .filter(|entry| !entry.is_empty())
    {
        let (info, name) = record.split_at(
            record
                .iter()
                .position(|b| *b == b'\t')
                .ok_or(Problem::Invalid)?,
        );
        let oid = std::str::from_utf8(info)
            .ok()
            .and_then(|s| s.split_whitespace().nth(2))
            .filter(|s| repo::valid_oid(s))
            .ok_or(Problem::Invalid)?;
        paths.insert(name[1..].to_vec(), oid.to_owned());
    }
    Ok(paths)
}

async fn candidates(root: &Path, trees: &[&str]) -> Result<Vec<Paths>, Problem> {
    let mut files = Vec::new();
    for (i, tree) in trees.iter().enumerate() {
        let paths = if let Some(same) = trees[..i].iter().position(|old| old == tree) {
            Paths::clone(&files[same])
        } else {
            small(root, tree).await?
        };
        files.push(paths)
    }
    let all = files
        .iter()
        .flat_map(|tree| tree.values())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect::<Vec<_>>();
    let mut pointers = BTreeSet::new();
    for ids in all.chunks(BATCH) {
        let out = command(root)
            .args([
                "grep",
                "-l",
                "-z",
                "--no-textconv",
                "--no-color",
                "--all-match",
                "-E",
                "-e",
                "^version https://(git-lfs[.]github[.]com|hawser[.]github[.]com)/spec/v1\r?$",
                "-e",
                "^oid sha256:[0-9a-f]{64}\r?$",
                "-e",
                "^size [0-9]+\r?$",
            ])
            .args(ids)
            .arg("--")
            .allow_non_zero_exit()
            .run()
            .await
            .map_err(|_| Problem::Git)?;
        if !matches!(out.code, 0 | 1) || out.stdout_truncated {
            return Err(Problem::Git);
        }
        pointers.extend(
            out.stdout_text()
                .split('\0')
                .filter(|s| !s.is_empty())
                .map(str::to_owned),
        );
    }
    for tree in &mut files {
        tree.retain(|_, oid| pointers.contains(oid));
    }
    Ok(files)
}

pub(super) async fn verify_branch(
    root: &Path,
    tip: &str,
    remote: Option<&str>,
) -> Result<bool, Problem> {
    let tree = git(root, &["rev-parse", &format!("{tip}^{{tree}}")]).await?;
    let snap = crate::checkpoint::snapshot::Snapshot {
        commit: tip.to_owned(),
        tree,
    };
    verify(
        root,
        &HandoffSnapshot {
            tip: tip.to_owned(),
            index: snap.clone(),
            working: snap,
        },
        remote,
    )
    .await
}

pub(super) async fn verify(
    root: &Path,
    shot: &HandoffSnapshot,
    remote: Option<&str>,
) -> Result<bool, Problem> {
    let tip = git(root, &["rev-parse", &format!("{}^{{tree}}", shot.tip)]).await?;
    let pointer_sets = candidates(root, &[&tip, &shot.index.tree, &shot.working.tree]).await?;
    if pointer_sets.iter().all(Paths::is_empty) {
        return Ok(false);
    }
    if pointer_sets[1] != pointer_sets[2] {
        return Err(Problem::Lfs);
    }
    let Some(remote) = remote else {
        return Err(Problem::Lfs);
    };
    let mut missing = pointer_sets
        .iter()
        .flat_map(|set| set.values().map(String::as_str))
        .collect::<BTreeSet<_>>();
    let published = format!("--remotes={remote}");
    let boundary = git(
        root,
        &["rev-list", "--boundary", &shot.tip, "--not", &published],
    )
    .await?;
    let mut tips = boundary
        .lines()
        .filter_map(|s| s.strip_prefix('-'))
        .collect::<Vec<_>>();
    if boundary.is_empty() {
        tips.push(shot.tip.as_str());
    }
    for base in tips {
        let list = output(
            command(root)
                .args([
                    "ls-tree",
                    "-r",
                    "--full-tree",
                    "--format=%(objectname)",
                    base,
                ])
                .max_output_bytes(super::super::LISTING_MAX_OUTPUT_BYTES),
        )
        .await?;
        for blob in list.lines() {
            missing.remove(blob);
        }
        if missing.is_empty() {
            return Ok(true);
        }
    }
    if missing.len() > 128 {
        return Err(Problem::Lfs);
    }
    for oid in missing {
        let found = git(
            root,
            &[
                "log",
                "-1",
                "--format=%H",
                "--no-renames",
                &format!("--find-object={oid}"),
                &published,
                "--",
            ],
        )
        .await?;
        if found.is_empty() {
            return Err(Problem::Lfs);
        }
    }
    Ok(true)
}

pub(super) async fn has_pointers(root: &Path, tree: &str) -> Result<bool, Problem> {
    Ok(candidates(root, &[tree])
        .await?
        .iter()
        .any(|paths| !paths.is_empty()))
}
