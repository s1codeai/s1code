use std::net::SocketAddr;

use s1_protocol::event::{EnvEvent, ThreadEvent};
use s1_protocol::ids::{ClientMsgId, ThreadId};
use s1_protocol::item::ItemBody;
use s1_protocol::model::{AgentKind, now_ms};
use s1_provider::AgentSpec;
use s1_provider::fake::FakeProvider;

use super::*;
use crate::mcp::{Capability, Scope, tools};
use crate::pull_requests::watch::poll_once;
use crate::store::{NewMessage, NewThread};

pub(super) async fn watched_engine(temp: &Path, address: SocketAddr, env: &Env) -> Arc<Engine> {
    let fake = Arc::new(FakeProvider::new(Duration::ZERO));
    engine_with(temp, address, env, fake).await
}

pub(super) async fn engine_with(
    temp: &Path,
    address: SocketAddr,
    env: &Env,
    provider: Arc<dyn s1_provider::Provider>,
) -> Arc<Engine> {
    let store = Arc::new(Store::open(&temp.join("watch.db")).unwrap());
    let registry =
        AgentRegistry::empty().with(AgentSpec::new("fake", "Fake", AgentKind::Fake, "fake"));
    let launcher =
        Arc::new(Launcher::new(registry, env.clone()).with_provider(AgentKind::Fake, provider));
    let engine = Engine::new(store, launcher, "watch-fixture");
    assert!(
        engine
            .forge()
            .test_transport
            .set((address, crate::http::loopback().build().unwrap()))
            .is_ok()
    );
    engine.refresh_agents().await;
    engine
}

async fn sandbox(temp: &Path) -> PathBuf {
    let output = std::process::Command::new(scripts().join("sandbox-repo.sh"))
        .arg(temp)
        .output()
        .unwrap();
    assert!(output.status.success());
    let root = PathBuf::from(String::from_utf8(output.stdout).unwrap().trim());
    for args in [
        ["switch", "alternate"].as_slice(),
        [
            "remote",
            "set-url",
            "origin",
            "https://github.com/s1-test/demo.git",
        ]
        .as_slice(),
    ] {
        let status = crate::git::process::GitCommand::new(&root)
            .args(args)
            .run()
            .await
            .unwrap();
        assert!(status.success());
    }
    root
}

pub(super) fn thread(engine: &Engine, root: &Path) -> ThreadId {
    let store = engine.store();
    let project = store
        .create_project(root.to_str().unwrap(), "Watch fixture", None, now_ms())
        .unwrap();
    store
        .create_thread(
            NewThread {
                project_id: project.project_id,
                parent_thread_id: None,
                title: "Watch fixture".into(),
                agent_id: "fake".into(),
                model_id: None,
                effort: None,
                service_tier: None,
                permission_mode: PermissionMode::FullAccess,
                interaction_mode: Default::default(),
                created_by: Default::default(),
                creation_source: Default::default(),
            },
            now_ms(),
        )
        .unwrap()
        .thread_id
}

pub(super) async fn drive(engine: &Engine, thread: &ThreadId, prompt: &str) {
    let mut frames = engine.hub().subscribe_thread(thread);
    let (_, entry) = engine
        .enqueue_message(thread, &ClientMsgId::new(), NewMessage::text(prompt))
        .unwrap();
    let turn = entry.unwrap().turn_id;
    engine.wake(thread);
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            let frame = frames.recv().await.unwrap();
            if let Some((_, ThreadEvent::TurnEnded { turn_id, .. })) = frame.thread_event()
                && turn_id == turn
            {
                return;
            }
        }
    })
    .await
    .unwrap();
}

fn notices(engine: &Engine, thread: &ThreadId, text: &str) -> usize {
    let store = engine.store();
    let delivered = store.timeline(thread).unwrap().into_iter().filter(|item| {
        matches!(&item.body, ItemBody::UserMsg { text: body, .. } if body.contains(text))
    }).count();
    delivered
        + store
            .queued(thread)
            .unwrap()
            .iter()
            .filter(|entry| entry.text.contains(text))
            .count()
}

#[tokio::test]
async fn auto_done_refreshes_an_unwatched_link_and_survives_restart() {
    let temp = tempfile::tempdir().unwrap();
    let (_server, address, _state) = fixture(temp.path()).await;
    let env = fake_path(temp.path());
    let engine = watched_engine(temp.path(), address, &env).await;
    let id = thread(&engine, temp.path());
    let repo = pull_requests::Repository::new("github.com", "s1-test/demo").unwrap();
    let forge = engine.forge();
    open_fixture_pull(forge, &repo.host, false).await;
    let pr = forge
        .branch_pull_request(&repo, "fix/parser")
        .await
        .unwrap()
        .unwrap();
    let link = pr.branch_link().unwrap();
    engine
        .store()
        .update_pull_requests(&id, |row| row.pull_requests.push(link))
        .unwrap();
    forge
        .rest(
            &repo.host,
            RestRequest {
                method: Method::PUT,
                body: Some(&json!({})),
                ..RestRequest::get(&["repos", "s1-test", "demo", "pulls", "1", "merge"])
            },
        )
        .await
        .unwrap();
    let mut events = engine.hub().subscribe_env();
    engine.start_auto_done();
    engine
        .update_settings(SettingsUpdateParams {
            sidebar_auto_done_on_merge: Some(true),
            ..Default::default()
        })
        .await
        .unwrap();
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            if matches!(
                events.recv().await.unwrap().env_event(),
                Some(EnvEvent::ThreadUpserted { .. })
            ) && engine.store().thread(&id).unwrap().organization.is_done()
            {
                break;
            }
        }
    })
    .await
    .unwrap();
    engine.shutdown().await;
    drop(engine);
    let restarted = watched_engine(temp.path(), address, &env).await;
    let saved = restarted.store().thread(&id).unwrap();
    assert!(saved.organization.is_done());
    let snapshot = saved.pull_requests[0].snapshot.as_ref().unwrap();
    assert_eq!(snapshot.state, PullRequestState::Merged);
    assert!(snapshot.merged_at.is_some());
    assert!(restarted.store().queued(&id).unwrap().is_empty());
    restarted.shutdown().await;
}

#[tokio::test]
async fn fake_ci_failure_wakes_once_and_changes_while_offline_survive_restart() {
    let temp = tempfile::tempdir().unwrap();
    let (_server, address, state) = fixture(temp.path()).await;
    let root = sandbox(temp.path()).await;
    let mut env = fake_path(temp.path());
    env.insert("S1_FAKE_GITHUB_URL".into(), format!("http://{address}"));
    let engine = watched_engine(temp.path(), address, &env).await;
    let thread = thread(&engine, &root);
    drive(&engine, &thread, "/pr").await;
    let repo = pull_requests::Repository::new("github.com", "s1-test/demo").unwrap();
    let number = std::num::NonZeroU32::MIN;
    let identity = repo.identity(number);
    let baseline = engine
        .forge()
        .watch_observation(&repo, number, Priority::Interactive)
        .await
        .unwrap();
    engine
        .set_pull_request_watch(&thread, identity, true, None, Some(&baseline))
        .unwrap();

    drive(&engine, &thread, "/ci fail").await;
    for _ in 0..2 {
        poll_once(&engine).await.unwrap();
    }
    assert_eq!(notices(&engine, &thread, "Checks failed:\n  - build"), 1);
    let scope = Scope {
        thread_id: thread.clone(),
        provider_session_id: "fixture".into(),
        agent_id: "fake".into(),
        subagent: false,
        role: crate::mcp::Role::Chat,
        capabilities: [Capability::PullRequests].into(),
    };
    let context = tools::Context::new(&engine, &scope);
    let args = json!({"number": 1, "tailLines": 1})
        .as_object()
        .unwrap()
        .clone();
    let logs = tools::call(&context, tools::ToolName::CiLogs, args)
        .await
        .unwrap();
    assert_eq!(logs["checks"][0]["log"], "error: parser regression");
    assert_eq!(logs["checks"][0]["truncated"], true);
    let failures = engine
        .forge()
        .selected_checks(&repo, number, Some("build"))
        .await
        .unwrap();
    let results = engine.forge().rerun_checks(&repo, failures).await.unwrap();
    assert!(results[0].rerun);
    engine.shutdown().await;
    drop(engine);

    let mut document: Value = serde_json::from_slice(&fs::read(&state).unwrap()).unwrap();
    document["values"]["conclusion"] = json!("success");
    document["values"]["reviews"] = json!([{
        "id": "PRR_offline", "body": "The parser fix looks good.",
        "submittedAt": pull_requests::timestamp(now_ms()), "author": {"login": "reviewer"},
        "state": "APPROVED",
    }]);
    fs::write(&state, serde_json::to_vec(&document).unwrap()).unwrap();
    let restarted = watched_engine(temp.path(), address, &env).await;
    restarted.recover().unwrap();
    for _ in 0..2 {
        poll_once(&restarted).await.unwrap();
    }
    assert_eq!(notices(&restarted, &thread, "Checks failed:\n  - build"), 1);
    assert_eq!(notices(&restarted, &thread, "checks passed."), 1);
    assert_eq!(
        notices(
            &restarted,
            &thread,
            "checks passed.\n- 1 new comments or reviews:"
        ),
        1
    );

    drive(&restarted, &thread, "/merge").await;
    poll_once(&restarted).await.unwrap();
    assert_eq!(notices(&restarted, &thread, "was merged."), 0);
    assert!(
        restarted.store().thread(&thread).unwrap().pull_requests[0]
            .watch
            .is_none()
    );
    restarted.shutdown().await;
}
