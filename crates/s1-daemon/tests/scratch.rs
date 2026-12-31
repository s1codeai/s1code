use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use s1_client_core::net::DaemonClient;
use s1_daemon::engine::{DaemonPaths, Engine};
use s1_daemon::rpc::server::handle_connection;
use s1_daemon::store::Store;
use s1_protocol::event::EnvEvent;
use s1_protocol::ops::{
    Empty, GitSummaryGet, ProjectEnsureScratch, ProjectRef, ProjectRemove, ProjectUpdate,
    ProjectUpdateParams, ThreadCreate, ThreadCreateParams, ThreadRef, WorkspaceEntriesList,
};
use s1_protocol::workbench::WorkspaceEntriesParams;
use s1_protocol::{ErrorCode, ProjectKind, ProjectSummary, ThreadSummary};
use s1_transport::Connection;

mod common;

struct Harness {
    client: DaemonClient,
    engine: Arc<Engine>,
    home: tempfile::TempDir,
}

async fn harness() -> Harness {
    let store = Arc::new(Store::open_in_memory().unwrap());
    let engine = Engine::new(store, common::fake_launcher(Duration::ZERO), "test");
    let home = tempfile::tempdir().unwrap();
    engine.set_paths(DaemonPaths {
        home: home.path().to_path_buf(),
        ..Default::default()
    });
    let (client_io, server_io) = tokio::io::duplex(1 << 20);
    tokio::spawn(handle_connection(
        engine.clone(),
        Connection::new(server_io),
    ));
    let (client, _events) = DaemonClient::over(Connection::new(client_io));
    client.hello("scratch").await.unwrap();
    Harness {
        client,
        engine,
        home,
    }
}

impl Harness {
    async fn ensure(&self) -> ProjectSummary {
        self.client
            .request::<ProjectEnsureScratch>(&Empty {})
            .await
            .unwrap()
    }

    async fn chat(&self, project: &ProjectSummary, title: &str) -> ThreadSummary {
        self.client
            .request::<ThreadCreate>(&ThreadCreateParams {
                workspace_strategy: None,
                project_id: project.project_id.clone(),
                agent_id: "fake".into(),
                title: Some(title.into()),
                permission_mode: None,
                model_id: None,
                effort: None,
                service_tier: None,
                interaction_mode: None,
            })
            .await
            .unwrap()
    }

    fn scratch_root(&self) -> PathBuf {
        self.home.path().join("scratch")
    }
}

#[tokio::test]
async fn ensuring_the_scratch_project_is_lazy_and_idempotent() {
    let h = harness().await;
    assert!(!h.scratch_root().exists());
    assert!(h.engine.store().projects().unwrap().is_empty());
    let mut events = h.engine.hub().subscribe_env();
    let first = h.ensure().await;
    assert_eq!(first.kind, ProjectKind::Scratch);
    assert_eq!(Path::new(&first.workspace_root), h.scratch_root());
    assert!(h.scratch_root().is_dir());
    let second = h.ensure().await;
    assert_eq!(first, second);
    assert_eq!(h.engine.store().projects().unwrap(), vec![first.clone()]);
    let mut upserts = Vec::new();
    while let Ok(frame) = events.try_recv() {
        upserts.push(serde_json::from_value::<EnvEvent>(frame.event).unwrap());
    }
    assert_eq!(upserts, vec![EnvEvent::ProjectUpserted { project: first }]);
}

#[tokio::test]
async fn each_scratch_chat_gets_its_own_folder_without_git() {
    let h = harness().await;
    let project = h.ensure().await;
    let one = h.chat(&project, "Plan a Trip to Kyoto next spring").await;
    let two = h.chat(&project, "Plan a Trip to Kyoto next spring").await;
    let folder = PathBuf::from(one.worktree_path.clone().unwrap());
    assert_eq!(folder.parent().unwrap(), h.scratch_root());
    assert!(folder.is_dir());
    let name = folder.file_name().unwrap().to_string_lossy().into_owned();
    assert!(
        name.contains("-plan-a-trip-to-kyoto-"),
        "unexpected folder {name}"
    );
    assert_ne!(one.worktree_path, two.worktree_path);
    assert_eq!(one.branch, None);
    assert_eq!(one.git_status, None);
    let summary = h
        .client
        .request::<GitSummaryGet>(&ThreadRef {
            thread_id: one.thread_id.clone(),
        })
        .await
        .unwrap();
    assert!(!summary.repo);
    assert_eq!(summary.branch, None);
    std::fs::write(folder.join("notes.md"), "hi").unwrap();
    let entries = h
        .client
        .request::<WorkspaceEntriesList>(&WorkspaceEntriesParams {
            thread_id: one.thread_id,
            dir: String::new(),
        })
        .await
        .unwrap();
    let names: Vec<&str> = entries.entries.iter().map(|e| e.name.as_str()).collect();
    assert_eq!(names, vec!["notes.md"]);
}

#[tokio::test]
async fn the_scratch_project_cannot_be_renamed_or_removed() {
    let h = harness().await;
    let project = h.ensure().await;
    let renamed = h
        .client
        .request::<ProjectUpdate>(&ProjectUpdateParams {
            project_id: project.project_id.clone(),
            name: Some("Mine".into()),
            default_agent_id: None,
            worktree_sparse_patterns_path: None,
            tracked_folders: None,
        })
        .await
        .unwrap_err();
    assert_eq!(renamed.code, ErrorCode::InvalidParams);
    assert_eq!(renamed.params["reason"], "scratch_project");
    let tracked = h
        .client
        .request::<ProjectUpdate>(&ProjectUpdateParams {
            project_id: project.project_id.clone(),
            name: None,
            default_agent_id: None,
            worktree_sparse_patterns_path: None,
            tracked_folders: Some(vec![]),
        })
        .await
        .unwrap_err();
    assert_eq!(tracked.params["reason"], "scratch_project");
    let removed = h
        .client
        .request::<ProjectRemove>(&ProjectRef {
            project_id: project.project_id.clone(),
        })
        .await
        .unwrap_err();
    assert_eq!(removed.code, ErrorCode::InvalidParams);
    assert_eq!(h.engine.store().projects().unwrap(), vec![project]);
}
