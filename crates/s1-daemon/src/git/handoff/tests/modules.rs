use super::*;
use hyper::{server::conn::http1, service::service_fn};
use hyper_util::rt::TokioIo;
use tower_http::services::ServeDir;

struct Published {
    url: String,
    handle: tokio::task::JoinHandle<()>,
}

impl Drop for Published {
    fn drop(&mut self) {
        self.handle.abort()
    }
}

async fn published(dir: &Path) -> Published {
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
        .await
        .unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let public = dir.join("public");
    fs::create_dir_all(&public).unwrap();
    let handle = tokio::spawn(async move {
        let mut serving = tokio::task::JoinSet::new();
        while let Ok((conn, _)) = listener.accept().await {
            let files = ServeDir::new(&public);
            serving.spawn(async move {
                let serve = service_fn(move |request| {
                    let mut files = files.clone();
                    async move { files.try_call(request).await }
                });
                let _closed = http1::Builder::new()
                    .serve_connection(TokioIo::new(conn), serve)
                    .await;
            });
        }
    });
    Published { url, handle }
}

async fn publish(dir: &Path, name: &str, nested: Option<&str>) {
    let source = repository(&dir.join(name)).await;
    fs::write(source.join("note"), name).unwrap();
    if let Some(url) = nested {
        git(&source, &["submodule", "add", "-q", url, "nested"])
            .await
            .unwrap();
    }
    git(&source, &["add", "note"]).await.unwrap();
    commit(&source, "publish").await;
    let bare = dir.join("public").join(name);
    git(
        dir,
        &[
            "clone",
            "--bare",
            "--no-local",
            "-q",
            source.to_str().unwrap(),
            bare.to_str().unwrap(),
        ],
    )
    .await
    .unwrap();
    git(
        dir,
        &["--git-dir", bare.to_str().unwrap(), "update-server-info"],
    )
    .await
    .unwrap();
}

#[tokio::test]
async fn a_nested_module_must_be_clean_and_published_and_moves_under_its_own_metadata() {
    let pair = pair().await;
    let home = pair._temp.path();
    let http = published(home).await;
    publish(home, "child", None).await;
    publish(home, "parent", Some(&format!("{}/child", http.url))).await;
    let root = &pair.source;
    git(
        root,
        &[
            "submodule",
            "add",
            "-q",
            &format!("{}/parent", http.url),
            "lib",
        ],
    )
    .await
    .unwrap();
    git(
        root,
        &["submodule", "update", "--init", "--recursive", "-q"],
    )
    .await
    .unwrap();
    git(root, &["config", "submodule.lib.ignore", "all"])
        .await
        .unwrap();
    let nested = root.join("lib/nested");
    fs::write(nested.join("note"), "local work").unwrap();
    assert!(matches!(pack(root, &[]).await, Err(Problem::Submodule)));
    fs::write(nested.join("note"), "child").unwrap();
    let bundle = pack(root, &[]).await.unwrap();
    let config = pair.target.join(".git/config");
    let before = fs::read(&config).unwrap();
    let imported = apply(&pair.engine, &pair.target, &bundle.manifest, &bundle.bytes)
        .await
        .unwrap();
    assert_eq!(fs::read(&config).unwrap(), before);
    let path = imported.tree.path.clone();
    assert_eq!(fs::read(path.join("lib/note")).unwrap(), b"parent");
    assert_eq!(fs::read(path.join("lib/nested/note")).unwrap(), b"child");
    assert_eq!(
        head(&path.join("lib/nested")).await.unwrap(),
        head(&nested).await.unwrap()
    );
    let admin = git(&path, &["rev-parse", "--absolute-git-dir"])
        .await
        .unwrap();
    let subadmin = git(&path.join("lib"), &["rev-parse", "--absolute-git-dir"])
        .await
        .unwrap();
    assert!(Path::new(&subadmin).starts_with(&admin));
    imported.undo(&pair.engine).await;
    assert!(!path.exists());
    assert_eq!(fs::read(config).unwrap(), before);
    let mut fenced = bundle.manifest.clone();
    fenced.fence();
    assert!(matches!(
        apply(&pair.engine, &pair.target, &fenced, &bundle.bytes).await,
        Err(Problem::Submodule)
    ));
    commit(&nested, "unpushed").await;
    assert!(matches!(pack(root, &[]).await, Err(Problem::Submodule)));
}

#[tokio::test]
async fn embedded_repositories_local_urls_and_overlapping_metadata_are_refused() {
    let pair = pair().await;
    let s = &pair.source;
    let embedded = repository(s).await;
    assert!(matches!(pack(s, &[]).await, Err(Problem::Submodule)));
    fs::rename(&embedded, pair._temp.path().join("elsewhere")).unwrap();
    git(
        s,
        &[
            "-c",
            "protocol.file.allow=always",
            "submodule",
            "add",
            "-q",
            pair.target.to_str().unwrap(),
            "local",
        ],
    )
    .await
    .unwrap();
    let package = pack(s, &[]).await.unwrap();
    assert!(matches!(
        apply(
            &pair.engine,
            &pair.target,
            &package.manifest,
            &package.bytes
        )
        .await,
        Err(Problem::Submodule)
    ));
    assert_eq!(
        crate::worktree::registration::registered(&pair.target)
            .await
            .unwrap()
            .len(),
        1
    );
}

#[tokio::test]
async fn removing_a_staged_gitlink_while_its_checkout_survives_must_not_drop_its_files() {
    let pair = pair().await;
    let s = &pair.source;
    let home = pair._temp.path();
    let http = published(home).await;
    publish(home, "library", None).await;
    git(
        s,
        &[
            "submodule",
            "add",
            "-q",
            &format!("{}/library", http.url),
            "lib",
        ],
    )
    .await
    .unwrap();
    commit(s, "module").await;
    git(s, &["rm", "--cached", "lib"]).await.unwrap();
    assert!(matches!(pack(s, &[]).await, Err(Problem::Submodule)));
    assert!(s.join("lib/note").exists());
}

#[tokio::test]
async fn undo_never_discards_a_later_edit_inside_an_imported_submodule() {
    let pair = pair().await;
    let home = pair._temp.path();
    let http = published(home).await;
    publish(home, "library", None).await;
    git(
        &pair.source,
        &[
            "submodule",
            "add",
            "-q",
            &format!("{}/library", http.url),
            "lib",
        ],
    )
    .await
    .unwrap();
    let bundle = pack(&pair.source, &[]).await.unwrap();
    let imported = apply(&pair.engine, &pair.target, &bundle.manifest, &bundle.bytes)
        .await
        .unwrap();
    let changed = imported.tree.path.join("lib/new-file");
    fs::write(&changed, "saved after handoff").unwrap();
    imported.undo(&pair.engine).await;
    assert_eq!(
        fs::read_to_string(changed).as_deref().ok(),
        Some("saved after handoff")
    );
}

#[tokio::test]
async fn damaged_module_paths_and_unknown_git_metadata_do_not_touch_an_existing_checkout() {
    let pair = pair().await;
    let root = &pair.source;
    let oid = head(root).await.unwrap();
    git(
        root,
        &[
            "update-index",
            "--add",
            "--cacheinfo",
            &format!("160000,{oid},vendor"),
        ],
    )
    .await
    .unwrap();
    commit(root, "orphan gitlink").await;
    fs::create_dir_all(root.join("vendor")).unwrap();
    assert!(pack(root, &[]).await.is_ok());
    fs::write(root.join("vendor/private.txt"), "local").unwrap();
    assert!(matches!(pack(root, &[]).await, Err(Problem::Submodule)));
    fs::remove_file(root.join("vendor/private.txt")).unwrap();
    fs::write(
        root.join(".gitmodules"),
        "[submodule \"lib/.GIT.\"]\npath=vendor\nurl=https://example.invalid/project\n",
    )
    .unwrap();
    assert!(pack(root, &[]).await.is_err());
    assert_eq!(fs::read(pair.target.join("file")).unwrap(), b"base");
}

#[tokio::test]
async fn a_pin_missing_at_the_remote_discards_the_unfinished_clone_and_its_claim() {
    let pair = pair().await;
    let root = &pair.source;
    let home = pair._temp.path();
    let http = published(home).await;
    publish(home, "library", None).await;
    let oid = head(root).await.unwrap();
    git(root, &["switch", "-qc", "topic"]).await.unwrap();
    git(
        root,
        &[
            "update-index",
            "--add",
            "--cacheinfo",
            &format!("160000,{oid},vendor"),
        ],
    )
    .await
    .unwrap();
    fs::write(
        root.join(".gitmodules"),
        format!(
            "[submodule \"library\"]\npath=vendor\nurl={}/library\n",
            http.url
        ),
    )
    .unwrap();
    fs::create_dir(root.join("vendor")).unwrap();
    git(root, &["add", ".gitmodules"]).await.unwrap();
    commit(root, "unavailable pin").await;
    let bundle = pack(root, &[]).await.unwrap();
    assert!(matches!(
        apply(&pair.engine, &pair.target, &bundle.manifest, &bundle.bytes).await,
        Err(Problem::Submodule)
    ));
    assert_eq!(
        crate::worktree::registration::registered(&pair.target)
            .await
            .unwrap()
            .len(),
        1
    );
    assert!(pair.engine.store().worktree_claims().unwrap().is_empty());
    assert!(!crate::git::repo::has_commit(&pair.target, "refs/heads/topic").await);
    assert!(root.join("vendor").is_dir());
    assert_eq!(fs::read(pair.target.join("file")).unwrap(), b"base");
}
