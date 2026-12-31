use super::*;
use crate::git::clone::CloneRemote;
use s1_protocol::settings::WorktreeSubmodules;

pub(in crate::git::handoff) struct Plan {
    modules: Vec<Module>,
    mode: WorktreeSubmodules,
    fenced: bool,
}

struct Module {
    path: String,
    name: String,
    oid: String,
    url: String,
    trusted: bool,
}

fn resolve(base: Option<&str>, value: &str) -> Result<String, Problem> {
    let relative = value.starts_with("./") || value.starts_with("../");
    let remote = if !relative {
        value.to_owned()
    } else {
        let base = base.ok_or(Problem::Submodule)?;
        if base.contains("://") {
            let base = url::Url::parse(&format!("{}/", base.trim_end_matches('/')))
                .map_err(|_| Problem::Submodule)?;
            base.join(value)
                .map_err(|_| Problem::Submodule)?
                .to_string()
        } else {
            let (host, path) = base.split_once(':').ok_or(Problem::Submodule)?;
            let mut parts = path
                .split('/')
                .filter(|p| !p.is_empty() && *p != ".")
                .collect::<Vec<_>>();
            for segment in value.split('/') {
                match segment {
                    "." | "" => (),
                    ".." => {
                        parts.pop().ok_or(Problem::Submodule)?;
                    }
                    other => parts.push(other),
                }
            }
            if parts.is_empty() {
                return Err(Problem::Submodule);
            }
            let slash = if path.starts_with('/') { "/" } else { "" };
            format!("{host}:{slash}{}", parts.join("/"))
        }
    };
    let parsed = CloneRemote::parse(&remote, None).map_err(|_| Problem::Submodule)?;
    if parsed.public_url() != remote
        || remote.starts_with(['-', '~', '/', '\\'])
        || remote.contains("::")
        || remote.to_ascii_lowercase().starts_with("file:")
        || remote.contains('\\')
        || Path::new(&remote).is_absolute()
        || remote.chars().any(char::is_control)
    {
        return Err(Problem::Submodule);
    }
    Ok(remote)
}

async fn configured(root: &Path, key: &str) -> Result<Option<String>, Problem> {
    let value = command(root)
        .args(["config", "--local", "--get", "--", key])
        .allow_non_zero_exit()
        .run()
        .await
        .map_err(|_| Problem::Git)?;
    if value.stdout_truncated {
        return Err(Problem::Submodule);
    }
    match value.code {
        0 => Ok(Some(
            value
                .stdout_text()
                .trim_end_matches(['\r', '\n'])
                .to_owned(),
        )),
        1 => Ok(None),
        _other => Err(Problem::Submodule),
    }
}

pub(in crate::git::handoff) async fn plan(
    root: &Path,
    m: &Manifest,
    mode: WorktreeSubmodules,
) -> Result<Plan, Problem> {
    let mut plan = Plan {
        modules: Vec::new(),
        mode,
        fenced: m.fenced,
    };
    let incoming = links(root, &m.working).await?;
    if incoming.is_empty() {
        return Ok(plan);
    }
    let tip = links(root, &m.tip).await?;
    let definitions = declared(root, &m.working).await?;
    let (trusted, known) = if repo::has_commit(root, "HEAD").await {
        (declared(root, "HEAD").await?, links(root, "HEAD").await?)
    } else {
        (Modules::new(), Links::new())
    };
    let mut base = None;
    if let Some((name, _)) = repo::remote_base(root, m.branch.as_deref().unwrap_or("HEAD")).await {
        base = Some(git(root, &["remote", "get-url", "--", &name]).await?);
    }
    for (path, oid) in incoming {
        let uncommitted = tip.get(&path) != Some(&oid);
        let Some(module) = definitions
            .get(&path)
            .filter(|_| mode != WorktreeSubmodules::None)
        else {
            if uncommitted {
                return Err(Problem::Submodule);
            }
            continue;
        };
        let current = trusted.get(&path);
        let same = current.is_some_and(|here| here.name == module.name);
        let local = async |field: &str| -> Result<Option<String>, Problem> {
            if same {
                configured(root, &format!("submodule.{}.{field}", module.name)).await
            } else {
                Ok(None)
            }
        };
        if local("update")
            .await?
            .as_deref()
            .or(module.update.as_deref())
            == Some("none")
        {
            if uncommitted {
                return Err(Problem::Submodule);
            }
            continue;
        }
        let url = resolve(base.as_deref(), &module.url)?;
        let matches = current
            .and_then(|here| resolve(base.as_deref(), &here.url).ok())
            .as_ref()
            == Some(&url);
        let override_url = local("url").await?;
        if m.fenced && !matches && override_url.as_ref() != Some(&url) {
            return Err(Problem::Submodule);
        }
        let effective = match override_url {
            Some(alternative) if matches => resolve(base.as_deref(), &alternative)?,
            _other => url,
        };
        let trusted = known.get(&path) == Some(&oid);
        plan.modules.push(Module {
            path,
            oid,
            url: effective,
            name: module.name.clone(),
            trusted,
        });
    }
    Ok(plan)
}

fn guarded(root: &Path) -> GitCommand {
    let mut cmd = command(root)
        .without_credential_prompts()
        .env("GIT_PROTOCOL_FROM_USER", "0")
        .env("SSH_ASKPASS_REQUIRE", "never")
        .env("GIT_ALLOW_PROTOCOL", "https:http:ssh:git")
        .config("protocol.ext.allow", "never")
        .config("protocol.file.allow", "never")
        .config("filter.lfs.process", "")
        .config("filter.lfs.smudge", "")
        .config("filter.lfs.required", "false");
    for hook in [
        "post-checkout",
        "reference-transaction",
        "post-merge",
        "post-rewrite",
        "post-index-change",
    ] {
        cmd = cmd.config(&format!("hook.{hook}.enabled"), "false");
    }
    cmd
}

async fn clone_module(parent: &Path, module: &Module) -> Result<PathBuf, Problem> {
    let admin = PathBuf::from(git(parent, &["rev-parse", "--absolute-git-dir"]).await?);
    let target = directory(parent, &module.path)?;
    let metadata = directory(&admin, &format!("modules/{}", module.name))?;
    if !empty(&target) || metadata.try_exists().map_err(|_| Problem::Submodule)? {
        return Err(Problem::Submodule);
    }
    let base = metadata.parent().ok_or(Problem::Submodule)?;
    std::fs::create_dir_all(base).map_err(|_| Problem::Submodule)?;
    let staging = tempfile::Builder::new()
        .prefix(".s1-move-")
        .tempdir_in(parent)
        .map_err(|_| Problem::Storage)?;
    let work = staging.path().join("checkout");
    let checkout = guarded(parent)
        .args([
            "clone",
            "-q",
            "--no-checkout",
            "--no-local",
            "--template=",
            "--separate-git-dir",
        ])
        .arg(&metadata)
        .args(["--", &module.url])
        .arg(&work);
    output(checkout).await?;
    let actual = PathBuf::from(git(&work, &["rev-parse", "--absolute-git-dir"]).await?);
    if canonicalize(actual).map_err(|_| Problem::Submodule)?
        != canonicalize(&metadata).map_err(|_| Problem::Submodule)?
    {
        return Err(Problem::Submodule);
    }
    if !repo::has_commit(&work, &module.oid).await {
        output(guarded(&work).args([
            "fetch",
            "--quiet",
            "--no-tags",
            "--no-recurse-submodules",
            "origin",
            &module.oid,
        ]))
        .await?;
    }
    if lfs::has_pointers(&work, &module.oid).await? {
        return Err(Problem::Submodule);
    }
    output(guarded(&work).args(["checkout", "--quiet", "--detach", &module.oid])).await?;
    if git(&work, &["rev-parse", "HEAD"]).await? != module.oid
        || !git(
            &work,
            &[
                "-c",
                "status.showStash=false",
                "status",
                "--porcelain=v2",
                "-z",
                "--ignore-submodules=all",
                "--untracked-files=no",
            ],
        )
        .await?
        .is_empty()
    {
        return Err(Problem::Submodule);
    }
    if directory(parent, &module.path)? != target || !empty(&target) {
        return Err(Problem::Changed);
    }
    if target.try_exists().map_err(|_| Problem::Submodule)? {
        std::fs::remove_dir(&target).map_err(|_| Problem::Changed)?;
    }
    std::fs::rename(&work, &target).map_err(|_| Problem::Submodule)?;
    Ok(target)
}

async fn traverse(root: &Path, plan: Plan) -> Result<(), Problem> {
    let mut pending = vec![(root.to_path_buf(), plan.modules, 0)];
    let mut count = 0;
    while let Some((parent, modules, depth)) = pending.pop() {
        if depth >= MAX_DEPTH {
            return Err(Problem::Submodule);
        }
        for module in modules {
            count += 1;
            if count > MAX_MODULES {
                return Err(Problem::Submodule);
            }
            let work = clone_module(&parent, &module).await?;
            if plan.mode != WorktreeSubmodules::Recursive {
                continue;
            }
            let nested = links(&work, "HEAD").await?;
            if nested.is_empty() {
                continue;
            }
            let declarations = declared(&work, "HEAD").await?;
            let mut planned = Vec::new();
            for (path, oid) in nested {
                let Some(decl) = declarations.get(&path) else {
                    continue;
                };
                if decl.update.as_deref() == Some("none") {
                    continue;
                }
                if plan.fenced && !module.trusted {
                    return Err(Problem::Submodule);
                }
                let url = resolve(Some(&module.url), &decl.url)?;
                planned.push(Module {
                    path,
                    oid,
                    url,
                    name: decl.name.clone(),
                    trusted: module.trusted,
                });
            }
            if !planned.is_empty() {
                pending.push((work, planned, depth + 1))
            }
        }
    }
    Ok(())
}

pub(in crate::git::handoff) async fn restore(root: &Path, plan: Plan) -> Result<(), Problem> {
    match tokio::time::timeout(Duration::from_secs(120), traverse(root, plan)).await {
        Ok(Ok(())) => Ok(()),
        Ok(Err(_)) | Err(_) => Err(Problem::Submodule),
    }
}
