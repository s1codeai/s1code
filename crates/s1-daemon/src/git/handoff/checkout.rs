use super::*;
use crate::engine::Engine;
use crate::worktree::{
    directory,
    registration::{self, Worktree},
};

struct Change {
    name: String,
    previous: Option<String>,
    commit: String,
}

async fn available(root: &Path, reference: &str) -> Result<bool, Problem> {
    Ok(!registration::registered(root)
        .await
        .map_err(|_| Problem::Git)?
        .iter()
        .any(|item| item.branch.as_deref() == Some(reference)))
}

async fn plan(root: &Path, m: &Manifest) -> Result<(Option<String>, Vec<Change>), Problem> {
    let mut branch = m.branch.clone();
    let mut changes = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let heads = m
        .extras
        .iter()
        .map(|extra| (&extra.branch, &extra.commit))
        .chain(m.branch.iter().map(|name| (name, &m.tip)));
    for (name, oid) in heads {
        if name.len() > 512
            || name.starts_with('-')
            || name == "HEAD"
            || !seen.insert(name)
            || git(root, &["check-ref-format", "--branch", name])
                .await?
                .as_str()
                != name
        {
            return Err(Problem::Invalid);
        }
        let reference = format!("refs/heads/{name}");
        let result = command(root)
            .args(["rev-parse", "--verify", "--quiet", &reference])
            .allow_non_zero_exit()
            .run()
            .await
            .map_err(|_| Problem::Git)?;
        let previous = match result.code {
            0 => Some(result.stdout_text().trim().to_owned()),
            1 => None,
            _other => return Err(Problem::Git),
        };
        if !available(root, &reference).await? {
            if m.branch.as_ref() == Some(name) {
                branch = None;
                continue;
            }
            if previous.as_ref() != Some(oid) {
                return Err(Problem::Diverged);
            }
        }
        if previous.as_ref() == Some(oid) {
            continue;
        }
        if let Some(prior) = &previous
            && repo::is_ancestor(root, prior, oid).await != Some(true)
        {
            return Err(Problem::Diverged);
        }
        changes.push(Change {
            name: reference,
            previous,
            commit: oid.clone(),
        });
    }
    Ok((branch, changes))
}

pub(crate) struct Imported {
    pub(crate) tree: Worktree,
    pub(crate) branch: Option<String>,
    repository: PathBuf,
    common: PathBuf,
    changes: Vec<Change>,
    tip: String,
    expected: Option<(String, String)>,
}

impl Imported {
    pub(crate) async fn finish(self, engine: &Engine) {
        REPOSITORY_HOOKS.scope(RepositoryHooks::None,async {
            if !engine.release_worktree_claim(&self.repository,&self.tree).await {
                tracing::warn!(path=%self.tree.path.display(),"could not release a moved checkout claim");
            }
        }).await;
    }

    async fn matches(&self) -> bool {
        let path = &self.tree.path;
        if !registration::owns_registration(&self.repository, &self.tree).await
            || repo::head(path).await.ok().as_ref() != Some(&self.tip)
            || repo::current_branch(path).await != self.branch
        {
            return false;
        }
        let Some((index, working)) = &self.expected else {
            return path
                .read_dir()
                .is_ok_and(|mut items| items.all(|r| r.is_ok_and(|e| e.file_name() == ".git")));
        };
        if !git(
            path,
            &[
                "ls-files",
                "--others",
                "--ignored",
                "--exclude-standard",
                "-z",
            ],
        )
        .await
        .is_ok_and(|s| s.is_empty())
        {
            return false;
        }
        let Ok(snapshot) = take(path).await else {
            return false;
        };
        snapshot.working.tree == *working
            && snapshot.index.tree == *index
            && modules::unchanged(path, &snapshot).await
    }

    async fn revert(&self, engine: &Engine) {
        let root = &self.repository;
        let path = &self.tree.path;
        let removed = if !directory::exists_or_inaccessible(path) {
            true
        } else if self.matches().await && registration::unlock(root, &self.tree).await {
            output(
                command(root)
                    .args(["worktree", "remove", "--force", "--"])
                    .arg(path),
            )
            .await
            .is_ok()
        } else {
            false
        };
        if !removed {
            if let Err(error) = engine
                .store()
                .mark_worktree_claim_interrupted(&self.tree, true)
            {
                tracing::warn!(%error,"could not keep an interrupted move for review");
            }
            return;
        }
        for change in self.changes.iter().rev() {
            if available(root, &change.name).await != Ok(true) {
                continue;
            }
            let update = match &change.previous {
                Some(previous) => {
                    git(
                        root,
                        &[
                            "update-ref",
                            "--no-deref",
                            &change.name,
                            previous,
                            &change.commit,
                        ],
                    )
                    .await
                }
                None => {
                    git(
                        root,
                        &[
                            "update-ref",
                            "--no-deref",
                            "-d",
                            &change.name,
                            &change.commit,
                        ],
                    )
                    .await
                }
            };
            if let Err(error) = update {
                tracing::warn!(%error,"leaving a branch that changed during a move")
            }
        }
        if let Err(error) = engine.store().finish_worktree_claim(&self.tree) {
            tracing::warn!(%error,"could not finish the reverted move")
        }
    }

    pub(crate) async fn undo(self, engine: &Engine) {
        let _lock = engine.checkout_lock(&self.common).lock_owned().await;
        REPOSITORY_HOOKS
            .scope(RepositoryHooks::None, self.revert(engine))
            .await;
    }

    async fn checkout(&mut self, m: &Manifest, updates: Vec<Change>) -> Result<(), Problem> {
        let root = &self.repository;
        if !updates.is_empty() {
            let mut transaction = String::new();
            for change in &updates {
                match &change.previous {
                    Some(old) => transaction
                        .push_str(&format!("update {} {} {old}\n", change.name, change.commit)),
                    None => {
                        transaction.push_str(&format!("create {} {}\n", change.name, change.commit))
                    }
                }
            }
            output(
                command(root)
                    .args(["update-ref", "--no-deref", "--stdin"])
                    .stdin(transaction.into_bytes()),
            )
            .await?;
            self.changes = updates;
        }
        let path = &self.tree.path;
        if directory::exists_or_inaccessible(path) {
            return Err(Problem::Changed);
        }
        let mut add = command(root).args([
            "worktree",
            "add",
            "--no-checkout",
            "--lock",
            "--reason",
            &self.tree.lock_reason,
        ]);
        if self.branch.is_none() {
            add = add.arg("--detach")
        }
        output(
            add.arg("--")
                .arg(path)
                .arg(self.branch.as_deref().unwrap_or(&m.tip)),
        )
        .await?;
        if !self.matches().await {
            return Err(Problem::Changed);
        }
        let index = git(root, &["rev-parse", &format!("{}^{{tree}}", m.index)]).await?;
        let working = git(root, &["rev-parse", &format!("{}^{{tree}}", m.working)]).await?;
        self.expected = Some((index, working));
        let apply = || {
            command(path)
                .config("core.sparseCheckout", "false")
                .config("filter.lfs.process", "")
                .config("filter.lfs.smudge", "")
                .config("filter.lfs.required", "false")
        };
        output(apply().args(["read-tree", "--reset", &m.working])).await?;
        output(apply().args(["checkout-index", "--all", "--ignore-skip-worktree-bits"])).await?;
        output(apply().args(["read-tree", "--reset", &m.index])).await?;
        if repo::head(path).await.ok() != Some(m.tip.clone())
            || repo::current_branch(path).await != self.branch
        {
            return Err(Problem::Changed);
        }
        Ok(())
    }
}

pub(crate) async fn apply(
    engine: &Engine,
    root: &Path,
    m: &Manifest,
    bytes: &[u8],
) -> Result<Imported, Problem> {
    REPOSITORY_HOOKS
        .scope(RepositoryHooks::None, async {
            let common = repo::common_dir(root)
                .await
                .map_err(|_| Problem::NotRepository)?;
            unpack(root, m, bytes).await?;
            let modules = modules::plan(root, m, engine.settings().worktree_submodules).await?;
            let _lock = engine.checkout_lock(&common).lock_owned().await;
            let (branch, changes) = plan(root, m).await?;
            let dir = directory::resolve(
                &engine.settings().worktrees_directory,
                &engine.default_worktrees_root(),
            )
            .map_err(|_| Problem::Storage)?;
            let name = branch
                .clone()
                .unwrap_or_else(|| format!("s1code/moved/{}", uuid::Uuid::new_v4().simple()));
            let candidate = registration::managed_path(&dir, root, &common, &name);
            let path = directory::managed_location(&candidate, &dir).ok_or(Problem::Storage)?;
            let tree = Worktree::new(path, name);
            engine
                .store()
                .claim_worktree(root, &tree, &m.tip, &m.tip)
                .map_err(|_| Problem::Storage)?;
            let mut imported = Imported {
                tree,
                branch,
                repository: root.to_owned(),
                common,
                changes: Vec::new(),
                tip: m.tip.clone(),
                expected: None,
            };
            if let Err(problem) = imported.checkout(m, changes).await {
                imported.revert(engine).await;
                return Err(problem);
            }
            drop(_lock);
            if let Err(problem) = modules::restore(&imported.tree.path, modules).await {
                imported.undo(engine).await;
                return Err(problem);
            }
            Ok(imported)
        })
        .await
}
