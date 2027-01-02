use std::sync::Arc;
use std::time::Duration;

use s1_client_core::net::DaemonClient;
use s1_daemon::engine::{DaemonPaths, Engine};
use s1_daemon::rpc::server::handle_connection;
use s1_daemon::store::Store;
use s1_protocol::ErrorCode;
use s1_protocol::ids::ThreadId;
use s1_protocol::ops::{
    ProjectCreate, ProjectCreateParams, ThreadCreate, ThreadCreateParams, ViewedImageParams,
    ViewedImageRead, WorkspaceEntriesList, WorkspaceFileParams, WorkspaceFileRead,
    WorkspaceImageRead,
};
use s1_protocol::platform::canonicalize;
use s1_protocol::workbench::WorkspaceEntriesParams;
use s1_protocol::{ProjectSummary, ThreadSummary};
use s1_transport::Connection;

mod common;

struct Harness {
    store: Arc<Store>,
    client: DaemonClient,
    events: tokio::sync::mpsc::UnboundedReceiver<s1_protocol::EventFrame>,
    project: ProjectSummary,
    project_dir: tempfile::TempDir,
}

async fn setup() -> Harness {
    setup_in(tempfile::tempdir().unwrap(), DaemonPaths::default()).await
}

async fn setup_in(project_dir: tempfile::TempDir, paths: DaemonPaths) -> Harness {
    let store = Arc::new(Store::open_in_memory().unwrap());
    let engine = Engine::new(store.clone(), common::fake_launcher(Duration::ZERO), "test");
    engine.set_paths(paths);
    let (client_io, server_io) = tokio::io::duplex(1 << 20);
    tokio::spawn(handle_connection(engine, Connection::new(server_io)));
    let (client, events) = DaemonClient::over(Connection::new(client_io));
    client.hello("workspace-files").await.unwrap();
    let project = client
        .request::<ProjectCreate>(&ProjectCreateParams {
            workspace_root: project_dir.path().display().to_string(),
            name: None,
            default_agent_id: None,
            tracked_folders: Vec::new(),
        })
        .await
        .unwrap();
    Harness {
        store,
        client,
        events,
        project,
        project_dir,
    }
}

fn thread_params(h: &Harness) -> ThreadCreateParams {
    ThreadCreateParams {
        workspace_strategy: None,
        project_id: h.project.project_id.clone(),
        agent_id: "fake".into(),
        title: Some("files".into()),
        permission_mode: None,
        model_id: None,
        effort: None,
        service_tier: None,
        interaction_mode: None,
    }
}

async fn create_thread(h: &Harness) -> ThreadSummary {
    h.client
        .request::<ThreadCreate>(&thread_params(h))
        .await
        .unwrap()
}

async fn entries(
    h: &Harness,
    thread_id: &ThreadId,
    dir: &str,
) -> s1_protocol::workbench::WorkspaceEntries {
    h.client
        .request::<WorkspaceEntriesList>(&WorkspaceEntriesParams {
            thread_id: thread_id.clone(),
            dir: dir.into(),
        })
        .await
        .unwrap()
}

#[tokio::test]
async fn workspace_entries_and_read_serve_project_workspace_by_default() {
    let h = setup().await;
    let root = h.project_dir.path();
    std::fs::create_dir_all(root.join("src")).unwrap();
    std::fs::write(root.join("src/lib.rs"), "pub fn ok() {}\n").unwrap();
    std::fs::write(root.join(".gitignore"), "target/\n").unwrap();
    std::fs::create_dir_all(root.join(".agents")).unwrap();
    std::fs::write(root.join(".agents/rule.md"), "# rule\n").unwrap();
    std::fs::create_dir_all(root.join(".git")).unwrap();
    std::fs::write(root.join(".git/HEAD"), "ref: refs/heads/main\n").unwrap();
    std::fs::write(root.join("src/.DS_Store"), "noise").unwrap();

    let thread = create_thread(&h).await;
    let listed = entries(&h, &thread.thread_id, "").await;
    assert_eq!(listed.root, h.project.workspace_root);
    let paths: Vec<&str> = listed.entries.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(paths, vec![".agents", "src", ".gitignore"]);
    let src = entries(&h, &thread.thread_id, "src").await;
    let paths: Vec<&str> = src.entries.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(paths, vec!["src/lib.rs"]);

    let content = h
        .client
        .request::<WorkspaceFileRead>(&WorkspaceFileParams {
            thread_id: thread.thread_id,
            path: "src/lib.rs".into(),
        })
        .await
        .unwrap();
    assert_eq!(content.path, "src/lib.rs");
    assert_eq!(content.text, "pub fn ok() {}\n");
    assert!(!content.binary);
    assert!(!content.truncated);
}

#[tokio::test]
async fn thread_worktree_path_takes_precedence_over_project_workspace_root() {
    let h = setup().await;
    std::fs::write(h.project_dir.path().join("project_only.txt"), "proj").unwrap();
    std::fs::write(h.project_dir.path().join("shared.txt"), "from-project").unwrap();

    let worktree_dir = tempfile::tempdir().unwrap();
    std::fs::write(worktree_dir.path().join("worktree_only.txt"), "wt").unwrap();
    std::fs::write(worktree_dir.path().join("shared.txt"), "from-worktree").unwrap();
    let worktree_root = canonicalize(worktree_dir.path())
        .unwrap()
        .display()
        .to_string();

    let thread = create_thread(&h).await;
    h.store
        .set_worktree(&thread.thread_id, &worktree_root, Some("feat/wt"))
        .unwrap();

    let listed = entries(&h, &thread.thread_id, "").await;
    assert_eq!(listed.root, worktree_root);
    let paths: Vec<&str> = listed.entries.iter().map(|f| f.path.as_str()).collect();
    assert!(paths.contains(&"worktree_only.txt"));
    assert!(paths.contains(&"shared.txt"));
    assert!(!paths.contains(&"project_only.txt"));

    let shared = h
        .client
        .request::<WorkspaceFileRead>(&WorkspaceFileParams {
            thread_id: thread.thread_id.clone(),
            path: "shared.txt".into(),
        })
        .await
        .unwrap();
    assert_eq!(shared.text, "from-worktree");

    let missing = h
        .client
        .request::<WorkspaceFileRead>(&WorkspaceFileParams {
            thread_id: thread.thread_id,
            path: "project_only.txt".into(),
        })
        .await
        .unwrap_err();
    assert_eq!(missing.code, ErrorCode::NotFound);
}

#[tokio::test]
async fn workspace_image_read_serves_host_images_by_type_and_size() {
    use base64::{Engine as _, engine::general_purpose::STANDARD};
    use s1_protocol::attachment::MAX_IMAGE_BYTES;

    let h = setup().await;
    let thread = create_thread(&h).await;
    let worktree = tempfile::tempdir().unwrap();
    let root = canonicalize(worktree.path()).unwrap();
    h.store
        .set_worktree(&thread.thread_id, root.to_str().unwrap(), None)
        .unwrap();
    let outside = h.project_dir.path().join("outside.png");
    std::fs::write(&outside, b"outside").unwrap();
    let secret = root.join("secret.txt");
    std::fs::write(&secret, b"secret").unwrap();
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&outside, root.join("link.png")).unwrap();
        std::os::unix::fs::symlink(&secret, root.join("disguised.png")).unwrap();
    }

    let read = |path: &str| {
        let client = &h.client;
        let params = WorkspaceFileParams {
            thread_id: thread.thread_id.clone(),
            path: path.into(),
        };
        async move { client.request::<WorkspaceImageRead>(&params).await }
    };
    let image = root.join("mockup.PNG");
    std::fs::write(&image, b"image bytes").unwrap();
    let result = read(image.to_str().unwrap()).await.unwrap();
    assert_eq!(result.mime_type, "image/png");
    assert_eq!(STANDARD.decode(result.data_base64).unwrap(), b"image bytes");

    let file = std::fs::OpenOptions::new()
        .write(true)
        .open(&image)
        .unwrap();
    file.set_len(MAX_IMAGE_BYTES).unwrap();
    let at_limit = read("mockup.PNG").await.unwrap();
    assert_eq!(
        STANDARD.decode(at_limit.data_base64).unwrap().len(),
        MAX_IMAGE_BYTES as usize
    );
    file.set_len(MAX_IMAGE_BYTES + 1).unwrap();

    let readable: &[&str] = &[
        outside.to_str().unwrap(),
        #[cfg(unix)]
        "link.png",
    ];
    for &path in readable {
        let found = read(path).await.unwrap();
        assert_eq!(
            STANDARD.decode(found.data_base64).unwrap(),
            b"outside",
            "{path}"
        );
    }

    let invalid: &[&str] = &[
        "mockup.PNG",
        #[cfg(unix)]
        "disguised.png",
        "notes.txt",
        secret.to_str().unwrap(),
        "//server/share/shot.png",
        "\\\\server\\share\\shot.png",
    ];
    for &path in invalid {
        assert_eq!(
            read(path).await.unwrap_err().code,
            ErrorCode::InvalidParams,
            "{path}"
        );
    }
    assert_eq!(
        read("missing.png").await.unwrap_err().code,
        ErrorCode::NotFound
    );
}

#[tokio::test]
async fn unknown_thread_id_returns_not_found() {
    let h = setup().await;
    let unknown = ThreadId::new();

    let files_err = h
        .client
        .request::<WorkspaceEntriesList>(&WorkspaceEntriesParams {
            thread_id: unknown.clone(),
            dir: String::new(),
        })
        .await
        .unwrap_err();
    assert_eq!(files_err.code, ErrorCode::NotFound);

    let read_err = h
        .client
        .request::<WorkspaceFileRead>(&WorkspaceFileParams {
            thread_id: unknown,
            path: "README.md".into(),
        })
        .await
        .unwrap_err();
    assert_eq!(read_err.code, ErrorCode::NotFound);
}

#[tokio::test]
async fn invalid_traversal_path_returns_invalid_params() {
    let h = setup().await;
    let thread = create_thread(&h).await;

    for bad_path in [
        "../secret.txt",
        "a/../../secret.txt",
        "//nas.test/share/a.md",
    ] {
        let err = h
            .client
            .request::<WorkspaceFileRead>(&WorkspaceFileParams {
                thread_id: thread.thread_id.clone(),
                path: bad_path.into(),
            })
            .await
            .unwrap_err();
        assert_eq!(err.code, ErrorCode::InvalidParams, "path={bad_path}");
    }
}

#[cfg(unix)]
#[tokio::test]
async fn a_linked_folder_lists_and_opens_like_the_path_it_points_to() {
    let h = setup().await;
    let thread_id = create_thread(&h).await.thread_id;
    let outside = tempfile::tempdir().unwrap();
    std::fs::write(outside.path().join("notes.txt"), "notes").unwrap();
    std::os::unix::fs::symlink(outside.path(), h.project_dir.path().join("linked")).unwrap();
    let listed = h
        .client
        .request::<WorkspaceEntriesList>(&WorkspaceEntriesParams {
            thread_id: thread_id.clone(),
            dir: "linked".into(),
        })
        .await
        .unwrap();
    let path = listed.entries[0].path.clone();
    assert_eq!(path, "linked/notes.txt");
    let file = h
        .client
        .request::<WorkspaceFileRead>(&WorkspaceFileParams { thread_id, path })
        .await
        .unwrap();
    assert_eq!(file.text, "notes");
}

fn viewed_image(status: s1_protocol::item::ItemStatus) -> s1_protocol::item::Item {
    use s1_protocol::ids::TurnId;
    use s1_protocol::item::{ActionCode, Item, ItemBody};

    Item::new(
        TurnId::new(),
        status,
        ItemBody::Generic {
            action: ActionCode::Read,
            tool: "view_image".into(),
            server: None,
            input: None,
            target: Some("shot.png".into()),
            result: None,
            viewed_image_path: Some("shot.png".into()),
        },
        1,
    )
}

#[tokio::test]
async fn viewed_images_preserve_each_completed_view_until_thread_deletion() {
    use base64::{Engine as _, engine::general_purpose::STANDARD};
    use s1_protocol::event::ThreadEvent;
    use s1_protocol::item::{Item, ItemStatus};

    let h = setup().await;
    let thread = create_thread(&h).await.thread_id;
    let worktree = tempfile::tempdir().unwrap();
    h.store
        .set_worktree(&thread, worktree.path().to_str().unwrap(), None)
        .unwrap();
    let path = worktree.path().join("shot.png");
    let append = |item: &Item| {
        h.store
            .append(&thread, &ThreadEvent::for_item(item.clone()), 1)
            .unwrap()
    };
    let read = |item: &Item| {
        let client = &h.client;
        let params = ViewedImageParams {
            thread_id: thread.clone(),
            item_id: item.item_id.clone(),
        };
        async move { client.request::<ViewedImageRead>(&params).await }
    };

    std::fs::write(&path, b"pending").unwrap();
    let mut first = viewed_image(ItemStatus::Running);
    append(&first);
    std::fs::write(&path, b"first").unwrap();
    first.status = ItemStatus::Completed;
    append(&first);
    std::fs::write(&path, b"second").unwrap();
    let second = viewed_image(ItemStatus::Completed);
    append(&second);
    append(&first);
    for (item, bytes) in [(&first, "first"), (&second, "second")] {
        let image = read(item).await.unwrap();
        assert_eq!(image.mime_type, "image/png");
        assert_eq!(
            STANDARD.decode(image.data_base64).unwrap(),
            bytes.as_bytes()
        );
    }
    std::fs::remove_file(path).unwrap();
    assert!(read(&first).await.is_ok());
    h.store.delete_thread(&thread).unwrap();
    assert_eq!(read(&first).await.unwrap_err().code, ErrorCode::NotFound);
}

#[tokio::test]
async fn viewed_image_without_snapshot_uses_the_current_file_only_for_a_successful_view() {
    use base64::{Engine as _, engine::general_purpose::STANDARD};
    use s1_protocol::attachment::MAX_IMAGE_BYTES;
    use s1_protocol::event::ThreadEvent;
    use s1_protocol::item::ItemStatus;

    let h = setup().await;
    let thread = create_thread(&h).await.thread_id;
    let path = h.project_dir.path().join("shot.png");
    std::fs::File::create(&path)
        .unwrap()
        .set_len(MAX_IMAGE_BYTES + 1)
        .unwrap();
    let item = viewed_image(ItemStatus::Completed);
    let mut params = ViewedImageParams {
        thread_id: thread.clone(),
        item_id: item.item_id.clone(),
    };
    let event = ThreadEvent::for_item(item);
    h.store.append(&thread, &event, 1).unwrap();
    std::fs::write(&path, b"replacement").unwrap();
    h.store.append(&thread, &event, 2).unwrap();
    std::fs::write(&path, b"current").unwrap();
    let image = h.client.request::<ViewedImageRead>(&params).await.unwrap();
    assert_eq!(STANDARD.decode(image.data_base64).unwrap(), b"current");
    params.thread_id = create_thread(&h).await.thread_id;
    assert_eq!(
        h.client
            .request::<ViewedImageRead>(&params)
            .await
            .unwrap_err()
            .code,
        ErrorCode::NotFound
    );
    let failed = viewed_image(ItemStatus::Failed);
    params.thread_id = thread.clone();
    params.item_id = failed.item_id.clone();
    h.store
        .append(&thread, &ThreadEvent::for_item(failed), 3)
        .unwrap();
    assert_eq!(
        h.client
            .request::<ViewedImageRead>(&params)
            .await
            .unwrap_err()
            .code,
        ErrorCode::NotFound
    );
}

async fn asset(
    h: &Harness,
    thread: &ThreadId,
    path: &str,
    purpose: s1_protocol::asset::AssetPurpose,
) -> s1_protocol::asset::AssetLocation {
    h.client
        .request::<s1_protocol::ops::AssetUrl>(&s1_protocol::asset::AssetUrlParams {
            subject: s1_protocol::asset::AssetSubject::Workspace {
                thread_id: thread.clone(),
                path: path.to_owned(),
            },
            purpose,
        })
        .await
        .unwrap()
}

#[tokio::test]
async fn asset_capabilities_pin_the_granted_file_support_ranges_and_force_downloads() {
    use s1_protocol::asset::{AssetPurpose, PreviewKind};
    let h = setup().await;
    let thread = create_thread(&h).await.thread_id;
    let path = h.project_dir.path().join("a clip.mp4");
    std::fs::write(&path, b"0123456789").unwrap();
    let at = s1_protocol::now_ms();
    let video = asset(&h, &thread, "a clip.mp4", AssetPurpose::View).await;
    assert_eq!(video.kind, PreviewKind::Video);
    assert_eq!(video.size_bytes, 10);
    assert!((at + 3_600_000..=s1_protocol::now_ms() + 3_600_000).contains(&video.expires_at));
    assert!(video.url.starts_with("http://127.0.0.1:"));
    let http = reqwest::Client::builder().no_proxy().build().unwrap();
    let head = http.head(&video.url).send().await.unwrap();
    assert_eq!(head.status(), 200);
    assert_eq!(head.headers()["content-length"], "10");
    assert_eq!(head.headers()["content-type"], "video/mp4");
    assert_eq!(head.headers()["x-content-type-options"], "nosniff");
    assert_eq!(head.headers()["accept-ranges"], "bytes");
    assert!(!head.headers().contains_key("content-disposition"));
    let part = http
        .get(&video.url)
        .header("Range", "bytes=2-5")
        .header("If-Range", &head.headers()["etag"])
        .send()
        .await
        .unwrap();
    assert_eq!(part.status(), 206);
    assert_eq!(part.headers()["content-range"], "bytes 2-5/10");
    assert_eq!(part.bytes().await.unwrap(), "2345");
    let last = http
        .get(&video.url)
        .header("Range", "bytes=-2")
        .header("If-Range", &head.headers()["last-modified"])
        .send()
        .await
        .unwrap();
    assert_eq!(last.bytes().await.unwrap(), "89");
    let stale = http
        .get(&video.url)
        .header("Range", "bytes=9-")
        .header("If-Range", "\"old\"")
        .send()
        .await
        .unwrap();
    assert_eq!(stale.status(), 200);
    assert_eq!(stale.bytes().await.unwrap(), "0123456789");
    let invalid = http
        .get(&video.url)
        .header("Range", "bytes=10-")
        .send()
        .await
        .unwrap();
    assert_eq!(invalid.status(), 416);
    assert_eq!(invalid.headers()["content-range"], "bytes */10");
    let download = asset(&h, &thread, "a clip.mp4", AssetPurpose::Download).await;
    let saved = http.get(&download.url).send().await.unwrap();
    assert_eq!(
        saved.headers()["content-disposition"],
        "attachment; filename*=UTF-8''a%20clip.mp4"
    );
    let changed = video.url.replace("/api/assets/", "/api/assets/x");
    assert_eq!(http.get(changed).send().await.unwrap().status(), 404);
    std::fs::rename(&path, h.project_dir.path().join("old.mp4")).unwrap();
    std::fs::write(&path, b"replacement").unwrap();
    assert_eq!(http.get(&video.url).send().await.unwrap().status(), 404);
}

#[tokio::test]
async fn an_asset_revision_changes_only_with_the_file() {
    use s1_protocol::asset::AssetPurpose;
    let h = setup().await;
    let thread = create_thread(&h).await.thread_id;
    let path = h.project_dir.path().join("shot.png");
    std::fs::write(&path, b"first").unwrap();
    let first = asset(&h, &thread, "shot.png", AssetPurpose::View).await;
    let again = asset(&h, &thread, "shot.png", AssetPurpose::View).await;
    assert!(first.revision.is_some());
    assert_eq!(first.revision, again.revision);
    std::fs::write(&path, b"second one").unwrap();
    let changed = asset(&h, &thread, "shot.png", AssetPurpose::View).await;
    assert_ne!(first.revision, changed.revision);
}

#[tokio::test]
async fn html_grants_only_preview_dependencies_in_the_entry_folder() {
    use s1_protocol::asset::{AssetPurpose, AssetSubject, AssetUrlParams};
    use s1_protocol::ops::AssetUrl;
    let h = setup().await;
    let thread = create_thread(&h).await.thread_id;
    let root = h.project_dir.path();
    std::fs::create_dir_all(root.join("pages/assets")).unwrap();
    for path in [
        "pages/index.html",
        "pages/assets/main.css",
        "pages/.secret.js",
        "pages/notes.txt",
        "shared.png",
    ] {
        std::fs::write(root.join(path), path).unwrap();
    }
    #[cfg(unix)]
    std::os::unix::fs::symlink(root.join("shared.png"), root.join("pages/link.png")).unwrap();
    let page = asset(&h, &thread, "pages/index.html", AssetPurpose::View).await;
    let http = reqwest::Client::builder().no_proxy().build().unwrap();
    let response = http.get(&page.url).send().await.unwrap();
    assert_eq!(response.headers()["content-type"], "text/html");
    let policy = response.headers()["content-security-policy"]
        .to_str()
        .unwrap();
    let sources = |name: &str| {
        policy
            .split("; ")
            .find_map(|directive| directive.strip_prefix(name))
            .unwrap()
            .split_whitespace()
            .collect::<Vec<_>>()
    };
    assert_eq!(sources("sandbox"), ["allow-scripts"]);
    for name in [
        "script-src",
        "style-src",
        "font-src",
        "img-src",
        "media-src",
    ] {
        assert!(sources(name).contains(&"https:"), "{name}");
    }
    let connect = sources("connect-src");
    assert!(connect.contains(&"https:") && connect.contains(&"wss:"));
    assert!(!connect.contains(&"'self'") && !connect.contains(&"http:"));
    let base = reqwest::Url::parse(&page.url).unwrap();
    let css = http
        .get(base.join("assets/main.css").unwrap())
        .send()
        .await
        .unwrap();
    assert_eq!(css.headers()["content-type"], "text/css");
    assert_eq!(css.text().await.unwrap(), "pages/assets/main.css");
    for path in ["..%2Fshared.png", "%2Esecret.js", "notes.txt", "link.png"] {
        assert_eq!(
            http.get(base.join(path).unwrap())
                .send()
                .await
                .unwrap()
                .status(),
            404,
            "{path}"
        );
    }
    let download = asset(&h, &thread, "pages/index.html", AssetPurpose::Download).await;
    let css = reqwest::Url::parse(&download.url)
        .unwrap()
        .join("assets/main.css")
        .unwrap();
    assert_eq!(http.get(css).send().await.unwrap().status(), 404);
    for path in ["../shared.png", "//share/public.png"] {
        let denied = h
            .client
            .request::<AssetUrl>(&AssetUrlParams {
                subject: AssetSubject::Workspace {
                    thread_id: thread.clone(),
                    path: path.into(),
                },
                purpose: AssetPurpose::View,
            })
            .await
            .unwrap_err();
        assert_eq!(denied.code, ErrorCode::InvalidParams);
    }
}

async fn setup_worktree(home: &std::path::Path) -> Harness {
    let worktrees = home.join("worktrees");
    std::fs::create_dir_all(&worktrees).unwrap();
    setup_in(
        tempfile::tempdir_in(&worktrees).unwrap(),
        DaemonPaths {
            home: home.to_path_buf(),
            ..DaemonPaths::default()
        },
    )
    .await
}

#[tokio::test]
async fn a_page_in_a_default_worktree_loads_its_own_styles() {
    let home = tempfile::tempdir().unwrap();
    let h = setup_worktree(home.path()).await;
    let thread = create_thread(&h).await.thread_id;
    let root = h.project_dir.path();
    std::fs::write(root.join("index.html"), "<link href=main.css>").unwrap();
    std::fs::write(root.join("main.css"), "body{}").unwrap();
    let purpose = s1_protocol::asset::AssetPurpose::View;
    let page = asset(&h, &thread, "index.html", purpose).await;
    let css = reqwest::Url::parse(&page.url)
        .unwrap()
        .join("main.css")
        .unwrap();
    let http = reqwest::Client::builder().no_proxy().build().unwrap();
    assert_eq!(http.get(css).send().await.unwrap().status(), 200);
}

#[cfg(unix)]
#[tokio::test]
async fn files_other_chats_made_open_while_daemon_state_stays_refused() {
    let home = tempfile::tempdir().unwrap();
    let h = setup_worktree(home.path()).await;
    let thread = create_thread(&h).await.thread_id;
    let read = |path: std::path::PathBuf| {
        let client = &h.client;
        let thread_id = thread.clone();
        async move {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, "made elsewhere").unwrap();
            client
                .request::<WorkspaceFileRead>(&WorkspaceFileParams {
                    thread_id,
                    path: path.display().to_string(),
                })
                .await
        }
    };
    for path in [
        "worktrees/other/report.md",
        "scratch/chat/report.md",
        "attachments/report.md",
    ] {
        let content = read(home.path().join(path)).await.unwrap();
        assert_eq!(content.text, "made elsewhere", "{path}");
    }
    for path in ["settings.json", "secrets/asset-access-signing-key"] {
        let refused = read(home.path().join(path)).await.unwrap_err();
        assert_eq!(refused.code, ErrorCode::InvalidParams, "{path}");
    }
}

#[tokio::test]
#[ignore = "requires an installed Chromium browser"]
async fn a_cover_is_kept_for_one_version_of_a_page_and_follows_the_file() {
    use s1_protocol::asset::{AssetPurpose, AssetSubject, AssetUrlParams, PreviewKind};
    use s1_protocol::ops::AssetCover;
    let home = tempfile::tempdir().unwrap();
    let h = setup_in(
        tempfile::tempdir().unwrap(),
        DaemonPaths {
            home: home.path().into(),
            ..DaemonPaths::default()
        },
    )
    .await;
    let thread = create_thread(&h).await.thread_id;
    let path = h.project_dir.path().join("page.html");
    let http = reqwest::Client::builder().no_proxy().build().unwrap();
    let cover = async |purpose| {
        let location = h
            .client
            .request::<AssetCover>(&AssetUrlParams {
                subject: AssetSubject::Workspace {
                    thread_id: thread.clone(),
                    path: "page.html".into(),
                },
                purpose,
            })
            .await
            .unwrap();
        assert_eq!(location.kind, PreviewKind::Image);
        let picture = http.get(&location.url).send().await.unwrap();
        assert_eq!(picture.headers()["content-type"], "image/jpeg");
        (location.revision, picture.bytes().await.unwrap())
    };
    let kept = || {
        std::fs::read_dir(home.path().join("covers"))
            .unwrap()
            .count()
    };
    let page = |color: &str| format!("<body style='background:{color}'>");
    std::fs::write(&path, page("light-dark(white,black)")).unwrap();
    let first = cover(AssetPurpose::Cover).await;
    assert!(first.1.starts_with(&[0xFF, 0xD8]));
    assert_eq!(cover(AssetPurpose::Cover).await, first);
    assert_eq!(kept(), 1);
    std::fs::write(&path, page("rgb(200,30,30)")).unwrap();
    let second = cover(AssetPurpose::Cover).await;
    assert_ne!(second.0, first.0);
    assert_ne!(second.1, first.1);
    assert_eq!(kept(), 2);
}

#[tokio::test]
async fn files_written_behind_the_daemon_are_announced_once_while_the_project_is_open() {
    use s1_protocol::event::EnvEvent;
    use s1_protocol::ids::ClientMsgId;
    use s1_protocol::ops::{
        Empty, EnvSubscribe, ThreadRef, ThreadSubscribe, ThreadSubscribeParams,
        WorkstreamContentsGet, WorkstreamCreate,
    };
    use s1_protocol::workstream::{WorkstreamCreateParams, WorkstreamLook};
    let home = tempfile::tempdir().unwrap();
    let paths = DaemonPaths {
        home: home.path().into(),
        ..DaemonPaths::default()
    };
    let mut h = setup_in(tempfile::tempdir().unwrap(), paths).await;
    h.client.request::<EnvSubscribe>(&Empty {}).await.unwrap();
    let create = WorkstreamCreateParams {
        command_id: ClientMsgId::new(),
        create: thread_params(&h),
        look: WorkstreamLook::default(),
        fallback_model: None,
        goal: None,
        opening: None,
    };
    let made = h.client.request::<WorkstreamCreate>(&create).await.unwrap();
    let project = ThreadRef {
        thread_id: made.thread_id.clone(),
    };
    let contents = async |client: &DaemonClient| {
        let read = client.request::<WorkstreamContentsGet>(&project).await;
        read.unwrap()
    };
    let first = contents(&h.client).await;
    let file = std::path::Path::new(&first.root).join("files/page.html");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, "<body>one").unwrap();
    h.client
        .request::<ThreadSubscribe>(&ThreadSubscribeParams {
            thread_id: made.thread_id.clone(),
            after_seq: None,
        })
        .await
        .unwrap();
    let mut known = first.revision;
    let mut shown = Vec::new();
    for text in ["<body>one", "<body>second", "<body>the third"] {
        std::fs::write(&file, text).unwrap();
        while shown.last() != Some(&(text.len() as u64)) {
            let frame = tokio::time::timeout(Duration::from_secs(20), h.events.recv())
                .await
                .expect("the written file was not announced")
                .unwrap();
            let Some(EnvEvent::ThreadUpserted { thread }) = frame.env_event() else {
                continue;
            };
            let revision = thread.workstream.map_or(0, |stream| stream.revision);
            if revision <= known {
                continue;
            }
            known = revision;
            let listed = contents(&h.client).await;
            shown.push(listed.files[0].size_bytes);
        }
    }
    assert_eq!(shown, [9, 12, 15]);
}
