mod restore;
pub(super) use restore::{plan, restore};

use super::*;
use s1_protocol::platform::canonicalize;
use std::collections::{BTreeMap, BTreeSet};

const MAX_DEPTH: usize = 16;
const MAX_MODULES: usize = 512;
type Links = BTreeMap<String, String>;
type Modules = BTreeMap<String, Declaration>;

#[derive(Default)]
struct Declaration {
    name: String,
    path: String,
    url: String,
    update: Option<String>,
}

fn safe(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('-')
        && !name.contains(['\\', ':'])
        && !name.chars().any(char::is_control)
        && name.split('/').all(|s| {
            !s.is_empty()
                && !s.ends_with(['.', ' '])
                && !s.eq_ignore_ascii_case(".git")
                && !s.eq_ignore_ascii_case("git~1")
        })
}

fn overlaps(known: &mut BTreeSet<String>, value: &str) -> bool {
    let value = value.to_lowercase();
    if known
        .range(value.clone()..)
        .next()
        .is_some_and(|item| item.starts_with(&format!("{value}/")))
    {
        return true;
    }
    if value
        .match_indices('/')
        .any(|(pos, _)| known.contains(&value[..pos]))
    {
        return true;
    }
    !known.insert(value)
}

async fn links(dir: &Path, tree: &str) -> Result<Links, Problem> {
    let data = output(
        command(dir)
            .args(["ls-tree", "-r", "-z", "--full-tree", tree])
            .keep_records(|record| record.starts_with(b"160000 ")),
    )
    .await?;
    let mut links = Links::new();
    let mut names = BTreeSet::new();
    for record in data.split_terminator('\0') {
        let (header, path) = record.split_once('\t').ok_or(Problem::Submodule)?;
        let oid = header
            .strip_prefix("160000 commit ")
            .filter(|v| repo::valid_oid(v))
            .ok_or(Problem::Submodule)?;
        if links.len() >= MAX_MODULES || !safe(path) || overlaps(&mut names, path) {
            return Err(Problem::Submodule);
        }
        links.insert(path.into(), oid.into());
    }
    Ok(links)
}

async fn declared(root: &Path, tree: &str) -> Result<Modules, Problem> {
    let entry = git(root, &["ls-tree", tree, "--", ".gitmodules"]).await?;
    if entry.is_empty() {
        return Ok(Modules::new());
    }
    if !entry.starts_with("100644 blob ") && !entry.starts_with("100755 blob ") {
        return Err(Problem::Submodule);
    }
    let records = command(root)
        .args([
            "config",
            "--no-includes",
            "--blob",
            &format!("{tree}:.gitmodules"),
            "--null",
            "--get-regexp",
            r"^submodule\..+\.(path|url|update)$",
        ])
        .allow_non_zero_exit()
        .run()
        .await
        .map_err(|_| Problem::Submodule)?;
    if records.stdout_truncated || !matches!(records.code, 0 | 1) {
        return Err(Problem::Submodule);
    }
    let mut entries = BTreeMap::<String, Declaration>::new();
    let mut keys = BTreeSet::new();
    let text = std::str::from_utf8(&records.stdout).map_err(|_| Problem::Submodule)?;
    for record in text.split_terminator('\0') {
        let (key, value) = record.split_once('\n').ok_or(Problem::Submodule)?;
        let (name, kind) = key
            .strip_prefix("submodule.")
            .and_then(|k| k.rsplit_once('.'))
            .ok_or(Problem::Submodule)?;
        if !safe(name)
            || !keys.insert(key)
            || value.is_empty()
            || value.chars().any(char::is_control)
        {
            return Err(Problem::Submodule);
        }
        let module = entries.entry(name.to_owned()).or_default();
        module.name = name.to_owned();
        match kind {
            "path" => module.path = value.trim_start_matches("./").into(),
            "url" => module.url = value.into(),
            "update" => module.update = Some(value.into()),
            _invalid => return Err(Problem::Submodule),
        }
    }
    let mut by_path = Modules::new();
    let mut names = BTreeSet::new();
    let mut paths = BTreeSet::new();
    for (_, module) in entries {
        if !safe(&module.path)
            || overlaps(&mut names, &module.name)
            || overlaps(&mut paths, &module.path)
            || module.url.is_empty()
            || module.url.starts_with('-')
        {
            return Err(Problem::Submodule);
        }
        by_path.insert(module.path.clone(), module);
    }
    Ok(by_path)
}

fn directory(parent: &Path, relative: &str) -> Result<PathBuf, Problem> {
    if !safe(relative) {
        return Err(Problem::Submodule);
    }
    let real = canonicalize(parent).map_err(|_| Problem::Submodule)?;
    let mut cursor = parent.to_owned();
    for segment in relative.split('/') {
        cursor.push(segment);
        match cursor.symlink_metadata() {
            Ok(info)
                if info.is_dir()
                    && canonicalize(&cursor).is_ok_and(|actual| actual.starts_with(&real)) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => (),
            _other => return Err(Problem::Submodule),
        }
    }
    Ok(cursor)
}

fn empty(dir: &Path) -> bool {
    match dir.read_dir() {
        Ok(mut items) => items.next().is_none(),
        Err(e) => e.kind() == std::io::ErrorKind::NotFound,
    }
}

async fn clean(dir: &Path, oid: &str, removing: bool) -> Result<(), Problem> {
    if removing
        && (!git(
            dir,
            &[
                "ls-files",
                "--others",
                "--ignored",
                "--exclude-standard",
                "-z",
            ],
        )
        .await?
        .is_empty()
            || !git(dir, &["rev-list", "-n", "1", "--all", "--not", "--remotes"])
                .await?
                .is_empty())
    {
        return Err(Problem::Changed);
    }
    let head = git(dir, &["rev-parse", "--verify", "HEAD"]).await?;
    if head != oid
        || !git(
            dir,
            &[
                "-c",
                "status.showStash=false",
                "status",
                "--porcelain=v2",
                "-z",
                "--ignore-submodules=none",
                "--untracked-files=normal",
            ],
        )
        .await?
        .is_empty()
        || !git(dir, &["rev-list", "-n", "1", "HEAD", "--not", "--remotes"])
            .await?
            .is_empty()
        || lfs::has_pointers(dir, oid).await?
    {
        return Err(Problem::Submodule);
    }
    Ok(())
}

pub(super) async fn verify(root: &Path, shot: &HandoffSnapshot) -> Result<(), Problem> {
    review(root, shot, false).await
}

pub(super) async fn unchanged(root: &Path, shot: &HandoffSnapshot) -> bool {
    review(root, shot, true).await.is_ok()
}

async fn review(root: &Path, shot: &HandoffSnapshot, removing: bool) -> Result<(), Problem> {
    let initial = links(root, &shot.tip).await?;
    let staged = links(root, &shot.index.tree).await?;
    let working = links(root, &shot.working.tree).await?;
    for path in initial.keys().chain(staged.keys()) {
        if staged.get(path) != initial.get(path) && staged.get(path) != working.get(path) {
            return Err(Problem::Submodule);
        }
    }
    let mut pending = vec![(root.to_path_buf(), shot.working.tree.clone(), working, 0)];
    let mut visited = 0;
    while let Some((dir, tree, links_here, depth)) = pending.pop() {
        if links_here.is_empty() {
            continue;
        }
        if depth >= MAX_DEPTH {
            return Err(Problem::Submodule);
        }
        let modules = declared(&dir, &tree).await?;
        for (path, oid) in links_here {
            visited += 1;
            let sub = directory(&dir, &path)?;
            let initialized = sub
                .join(".git")
                .try_exists()
                .map_err(|_| Problem::Submodule)?;
            let valid = modules.contains_key(&path);
            if visited > MAX_MODULES
                || (!valid && (initialized || (depth == 0 && initial.get(&path) != Some(&oid))))
            {
                return Err(Problem::Submodule);
            }
            if !initialized {
                if !empty(&sub) {
                    return Err(Problem::Submodule);
                }
                continue;
            }
            clean(&sub, &oid, removing)
                .await
                .map_err(|_| Problem::Submodule)?;
            let nested = links(&sub, &oid).await?;
            pending.push((sub, oid, nested, depth + 1));
        }
    }
    Ok(())
}
