use s1_protocol::ErrorCode;
use s1_protocol::ids::ThreadId;
use s1_protocol::pull_request::panel::{
    PullRequestPanelAction, PullRequestPanelActionRequest, PullRequestPanelActionResult,
    PullRequestPanelTarget,
};
use s1_protocol::pull_request::{
    PullRequestMergeStop, PullRequestMergeWait, PullRequestUpdateMethod, ThreadPullRequestLink,
    ThreadPullRequestLinkSource,
};

use super::watch_fixture::{thread, watched_engine};
use super::*;
use crate::pull_requests::merge_wait::poll_once;

struct Fixture {
    _temp: tempfile::TempDir,
    _server: Child,
    address: std::net::SocketAddr,
    state: PathBuf,
    env: Env,
    engine: Arc<Engine>,
    thread: ThreadId,
    head: String,
}

impl Fixture {
    async fn new() -> Self {
        let temp = tempfile::tempdir().unwrap();
        let (server, address, state) = fixture(temp.path()).await;
        let env = fake_path(temp.path());
        let engine = watched_engine(temp.path(), address, &env).await;
        let thread = thread(&engine, temp.path());
        let repo = pull_requests::Repository::new("github.com", "s1-test/demo").unwrap();
        open_fixture_pull(engine.forge(), &repo.host, false).await;
        engine
            .link_pull_requests(
                &thread,
                &[repo.identity(std::num::NonZeroU32::MIN)],
                ThreadPullRequestLinkSource::Manual,
            )
            .unwrap();
        let fixture = Self {
            _temp: temp,
            _server: server,
            address,
            state,
            env,
            engine,
            thread,
            head: String::new(),
        };
        let head = fixture.document()["values"]["pull"]["head"]["sha"]
            .as_str()
            .unwrap()
            .to_owned();
        Self { head, ..fixture }
    }

    fn document(&self) -> Value {
        serde_json::from_slice(&fs::read(&self.state).unwrap()).unwrap()
    }

    fn set(&self, key: &str, value: Value) {
        let mut document = self.document();
        document["values"][key] = value;
        fs::write(&self.state, serde_json::to_vec(&document).unwrap()).unwrap();
    }

    async fn act(
        &self,
        action: PullRequestPanelAction,
    ) -> Result<PullRequestPanelActionResult, s1_protocol::RpcError> {
        let link = self.link();
        self.engine
            .act_on_pull_request(PullRequestPanelActionRequest {
                target: PullRequestPanelTarget {
                    thread_id: self.thread.clone(),
                    key: link.identity.key,
                },
                action,
                expected_version: None,
            })
            .await
    }

    async fn wait(&self, delete_branch: bool) {
        self.act(PullRequestPanelAction::MergeWhenReady {
            method: PullRequestMergeMethod::Squash,
            expected_head_sha: self.head.clone(),
            delete_branch,
        })
        .await
        .unwrap();
    }

    fn link(&self) -> ThreadPullRequestLink {
        let thread = self.engine.store().thread(&self.thread).unwrap();
        thread.pull_requests[0].clone()
    }

    fn waiting(&self) -> Option<PullRequestMergeWait> {
        self.link().merge_wait
    }

    fn merged(&self) -> bool {
        self.document()["values"]["pull"]["merged"] == true
    }
}

#[tokio::test]
async fn a_waiting_merge_survives_restart_and_lands_only_after_checks_pass() {
    let mut fixture = Fixture::new().await;
    fixture.wait(true).await;
    poll_once(&fixture.engine).await.unwrap();
    assert!(!fixture.merged());
    let saved = fixture.waiting().unwrap();
    assert_eq!((saved.stopped, saved.delete_branch), (None, true));

    fixture.engine.shutdown().await;
    fixture.engine =
        watched_engine(fixture._temp.path(), fixture.address, &fixture.env.clone()).await;
    assert_eq!(fixture.waiting(), Some(saved));
    fixture.set("conclusion", json!("success"));
    poll_once(&fixture.engine).await.unwrap();
    assert!(fixture.merged());
    let link = fixture.link();
    assert_eq!(link.merge_wait, None);
    assert_eq!(link.snapshot.unwrap().state, PullRequestState::Merged);
    let removed = &fixture.document()["values"]["deleted"]["refUpdates"][0];
    assert_eq!(removed["name"], "refs/heads/fix/parser");
    fixture.engine.shutdown().await;
}

#[tokio::test]
async fn a_waiting_merge_never_lands_commits_nobody_agreed_to() {
    let fixture = Fixture::new().await;
    fixture.wait(false).await;
    let mut pull = fixture.document()["values"]["pull"].clone();
    pull["head"]["sha"] = json!("d".repeat(40));
    fixture.set("pull", pull);
    fixture.set("conclusion", json!("success"));
    for _ in 0..2 {
        poll_once(&fixture.engine).await.unwrap();
        assert!(!fixture.merged());
        let stopped = fixture.waiting().unwrap().stopped;
        assert_eq!(stopped, Some(PullRequestMergeStop::HeadChanged));
    }

    fixture
        .act(PullRequestPanelAction::CancelMergeWait)
        .await
        .unwrap();
    assert_eq!(fixture.waiting(), None);
    fixture.engine.shutdown().await;
}

#[tokio::test]
async fn failed_checks_and_cancelling_both_end_the_wait() {
    let fixture = Fixture::new().await;
    fixture.wait(false).await;
    fixture.set("conclusion", json!("failure"));
    poll_once(&fixture.engine).await.unwrap();
    let stopped = fixture.waiting().unwrap().stopped;
    assert_eq!(stopped, Some(PullRequestMergeStop::ChecksFailed));

    fixture.wait(false).await;
    assert_eq!(fixture.waiting().unwrap().stopped, None);
    fixture
        .act(PullRequestPanelAction::CancelMergeWait)
        .await
        .unwrap();
    fixture.set("conclusion", json!("success"));
    poll_once(&fixture.engine).await.unwrap();
    assert!(!fixture.merged());
    fixture.engine.shutdown().await;
}

#[tokio::test]
async fn updating_the_branch_reports_the_gap_and_needs_the_reviewed_head() {
    let fixture = Fixture::new().await;
    fixture.set("conclusion", json!("success"));
    fixture.set("behind", json!(3));
    let repo = pull_requests::Repository::new("github.com", "s1-test/demo").unwrap();
    let read = || {
        fixture.engine.forge().pull_request_panel(
            &repo,
            std::num::NonZeroU32::MIN,
            PullRequestPanelTab::Checks,
            None,
        )
    };
    let behind = read().await.unwrap();
    assert_eq!(
        (behind.update_required, behind.behind_by),
        (Some(true), Some(3))
    );
    assert_eq!(behind.can_update_branch, Some(true));

    let update = |head: &str| {
        fixture.act(PullRequestPanelAction::UpdateBranch {
            method: PullRequestUpdateMethod::Rebase,
            expected_head_sha: head.to_owned(),
        })
    };
    let refused = update("stale").await.unwrap_err();
    assert_eq!(refused.code, ErrorCode::InvalidParams);
    update(&fixture.head).await.unwrap();
    assert_eq!(fixture.document()["values"]["updated_with"], "REBASE");
    assert_eq!(read().await.unwrap().update_required, Some(false));
    fixture.engine.shutdown().await;
}
