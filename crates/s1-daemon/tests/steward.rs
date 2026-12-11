#![cfg(unix)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use s1_daemon::agent::launcher::Launcher;
use s1_daemon::clock::{Clock, ManualClock};
use s1_daemon::engine::{DaemonPaths, Engine};
use s1_daemon::store::Store;
use s1_protocol::event::{EnvEvent, StopReason, ThreadEvent};
use s1_protocol::ids::{ClientMsgId, ProjectId, ThreadId};
use s1_protocol::model::{Actor, AgentKind, Capabilities, CreationSource, ThreadStatus};
use s1_protocol::ops::{
    Empty, MessageSend, MessageSendParams, StewardAsk, StewardConfigure, StewardGet,
    StewardMemoryUpdate, StewardPatrolRun, StewardProposalAct, ThreadCreate, ThreadCreateParams,
    WorkspaceStrategy, WorktreeRefresh,
};
use s1_protocol::permission::PermissionMode;
use s1_protocol::rpc::{EventFrame, Request};
use s1_protocol::steward::{
    Proposal, ProposalActionKind, ProposalPayload, ProposalStatus, StewardAskParams,
    StewardConfigureParams, StewardGetParams, StewardMemoryTarget, StewardMemoryUpdateParams,
    StewardPatrolReport, StewardPatrolRunParams, StewardProposalActParams, StewardProposalAction,
    StewardStatus, TriagePriority,
};
use s1_protocol::{ErrorCode, Op};
use s1_provider::fake::FakeProvider;
use s1_provider::{
    AgentRegistry, AgentSpec, BoxFuture, DriverCommand, DriverEvent, DriverHandle, Env,
    LaunchCommand, Provider, ProviderStatus, SessionConfig, StartError,
};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::{Child, Command};
use tokio::sync::broadcast;

const BASE_TIME_MS: i64 = 1_783_000_000_000;

fn scripts_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts")
}

async fn run_git(cwd: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .current_dir(cwd)
        .args(args)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_TERMINAL_PROMPT", "0")
        .output()
        .await
        .unwrap();
    assert!(
        output.status.success(),
        "git {:?} failed: {}",
        args,
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).trim().to_owned()
}

async fn create_sandbox_repo(root: &Path) -> PathBuf {
    let origin = root.join("origin.git");
    let repo = root.join("repo");
    fs::create_dir_all(&origin).unwrap();
    fs::create_dir_all(&repo).unwrap();
    run_git(
        &origin,
        &["init", "--quiet", "--bare", "--initial-branch=main"],
    )
    .await;
    run_git(&repo, &["init", "--quiet", "--initial-branch=main"]).await;
    run_git(&repo, &["config", "user.name", "Steward Test"]).await;
    run_git(&repo, &["config", "user.email", "steward@example.invalid"]).await;
    run_git(&repo, &["config", "core.hooksPath", "/dev/null"]).await;
    fs::write(repo.join(".gitignore"), "target/\nnode_modules/\n").unwrap();
    fs::write(repo.join("README.md"), "sandbox repo\n").unwrap();
    run_git(&repo, &["add", "."]).await;
    run_git(&repo, &["commit", "--quiet", "-m", "Initial commit"]).await;
    run_git(
        &repo,
        &[
            "remote",
            "add",
            "origin",
            "https://github.com/s1-test/demo.git",
        ],
    )
    .await;
    run_git(
        &repo,
        &[
            "config",
            &format!("url.{}.insteadOf", origin.display()),
            "https://github.com/s1-test/demo.git",
        ],
    )
    .await;
    run_git(&repo, &["branch", "feat/merged"]).await;
    run_git(&repo, &["checkout", "--quiet", "feat/merged"]).await;
    fs::write(repo.join("merged.txt"), "done\n").unwrap();
    run_git(&repo, &["add", "merged.txt"]).await;
    run_git(&repo, &["commit", "--quiet", "-m", "Merged work"]).await;
    run_git(&repo, &["checkout", "--quiet", "main"]).await;
    run_git(
        &repo,
        &[
            "merge",
            "--quiet",
            "--no-ff",
            "feat/merged",
            "-m",
            "Merge feat/merged",
        ],
    )
    .await;
    run_git(&repo, &["push", "--quiet", "origin", "main"]).await;
    repo
}

fn fake_gh_env(base: &Path, address: Option<std::net::SocketAddr>) -> Env {
    let bin = scripts_dir()
        .join("fixtures/fake-github/bin")
        .canonicalize()
        .unwrap();
    let mut vars: Vec<(String, String)> = vec![
        ("HOME".into(), base.display().to_string()),
        (
            "PATH".into(),
            format!("{}:/usr/local/bin:/usr/bin:/bin", bin.display()),
        ),
        ("GH_CONFIG_DIR".into(), base.display().to_string()),
    ];
    if let Some(addr) = address {
        vars.push(("S1_FAKE_GITHUB_URL".into(), format!("http://{addr}/")));
    }
    vars.into_iter().collect()
}

async fn start_fake_github(base: &Path) -> (Child, std::net::SocketAddr, PathBuf) {
    let state = base.join("github.json");
    fs::copy(
        scripts_dir().join("fixtures/fake-github/state.json"),
        &state,
    )
    .unwrap();
    let mut server = Command::new("python3")
        .arg(scripts_dir().join("fake-github.py"))
        .arg(&state)
        .stdout(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    let mut stdout = BufReader::new(server.stdout.take().unwrap()).lines();
    let origin = tokio::time::timeout(Duration::from_secs(5), stdout.next_line())
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    let address = origin.strip_prefix("http://").unwrap().parse().unwrap();
    (server, address, state)
}

fn write_github_routes(
    state_path: &Path,
    ci_conclusion: &str,
    stale_pr_open: bool,
    pr_review_open: bool,
) {
    let mut prs = vec![
        json!({
            "__typename": "PullRequest",
            "id": "PR_1",
            "number": 1,
            "title": "Fix parser regression",
            "url": "https://github.com/s1-test/demo/pull/1",
            "state": "OPEN",
            "isDraft": false,
            "baseRefName": "main",
            "headRefName": "fix/ci",
            "createdAt": "2026-07-01T00:00:00Z",
            "updatedAt": "2026-07-01T00:00:00Z",
            "closedAt": null,
            "mergedAt": null,
            "author": { "login": "s1-test" },
            "additions": 2,
            "deletions": 1,
            "changedFiles": 1,
            "mergeable": "MERGEABLE",
            "reviewDecision": null,
            "labels": { "nodes": [] },
            "reviewRequests": { "nodes": [] },
            "listCommits": { "nodes": [{ "commit": { "statusCheckRollup": { "state": ci_conclusion } } }] }
        }),
        json!({
            "__typename": "PullRequest",
            "id": "PR_3",
            "number": 3,
            "title": "Refactor lexer",
            "url": "https://github.com/s1-test/demo/pull/3",
            "state": "OPEN",
            "isDraft": false,
            "baseRefName": "main",
            "headRefName": "feat/conflict",
            "createdAt": "2026-07-01T00:00:00Z",
            "updatedAt": "2026-07-01T00:00:00Z",
            "closedAt": null,
            "mergedAt": null,
            "author": { "login": "s1-test" },
            "additions": 5,
            "deletions": 3,
            "changedFiles": 2,
            "mergeable": "CONFLICTING",
            "reviewDecision": null,
            "labels": { "nodes": [] },
            "reviewRequests": { "nodes": [] },
            "listCommits": { "nodes": [{ "commit": { "statusCheckRollup": { "state": "SUCCESS" } } }] }
        }),
    ];
    if stale_pr_open {
        prs.push(json!({
            "__typename": "PullRequest",
            "id": "PR_2",
            "number": 2,
            "title": "Old dormant branch",
            "url": "https://github.com/s1-test/demo/pull/2",
            "state": "OPEN",
            "isDraft": false,
            "baseRefName": "main",
            "headRefName": "feat/old",
            "createdAt": "2026-05-01T00:00:00Z",
            "updatedAt": "2026-05-10T00:00:00Z",
            "closedAt": null,
            "mergedAt": null,
            "author": { "login": "s1-test" },
            "additions": 1,
            "deletions": 0,
            "changedFiles": 1,
            "mergeable": "MERGEABLE",
            "reviewDecision": null,
            "labels": { "nodes": [] },
            "reviewRequests": { "nodes": [] },
            "listCommits": { "nodes": [{ "commit": { "statusCheckRollup": { "state": "SUCCESS" } } }] }
        }));
    }
    if pr_review_open {
        prs.push(json!({
            "__typename": "PullRequest",
            "id": "PR_4",
            "number": 4,
            "title": "Review requested PR",
            "url": "https://github.com/s1-test/demo/pull/4",
            "state": "OPEN",
            "isDraft": false,
            "baseRefName": "main",
            "headRefName": "feat/review",
            "createdAt": "2026-07-01T00:00:00Z",
            "updatedAt": "2026-07-01T00:00:00Z",
            "closedAt": null,
            "mergedAt": null,
            "author": { "login": "teammate" },
            "additions": 4,
            "deletions": 2,
            "changedFiles": 1,
            "mergeable": "MERGEABLE",
            "reviewDecision": "REVIEW_REQUIRED",
            "labels": { "nodes": [] },
            "reviewRequests": { "nodes": [{ "requestedReviewer": { "login": "s1-test" } }] },
            "listCommits": { "nodes": [{ "commit": { "statusCheckRollup": { "state": "SUCCESS" } } }] }
        }));
    }

    let check_conclusion = if ci_conclusion == "FAILURE" {
        "FAILURE"
    } else {
        "SUCCESS"
    };
    let commits = json!({
        "nodes": [{
            "commit": {
                "statusCheckRollup": {
                    "contexts": {
                        "pageInfo": { "hasNextPage": false },
                        "nodes": [{
                            "__typename": "CheckRun",
                            "name": "cargo-test",
                            "status": "COMPLETED",
                            "conclusion": check_conclusion,
                            "detailsUrl": "https://github.com/s1-test/demo/actions/runs/10/job/11",
                            "isRequired": true
                        }]
                    }
                }
            }
        }]
    });
    let empty_conn =
        json!({ "nodes": [], "pageInfo": { "hasNextPage": false, "endCursor": null } });
    let pr1_node = json!({
        "id": "PR_1",
        "number": 1,
        "title": "Fix parser regression",
        "url": "https://github.com/s1-test/demo/pull/1",
        "body": "Fixes parser",
        "state": "OPEN",
        "isDraft": false,
        "baseRefName": "main",
        "headRefName": "fix/ci",
        "headRefOid": "deadbeef1234",
        "updatedAt": "2026-07-01T00:00:00Z",
        "closedAt": null,
        "mergedAt": null,
        "viewerCanUpdate": true,
        "viewerDidAuthor": true,
        "isCrossRepository": false,
        "headRepositoryOwner": { "login": "s1-test" },
        "author": { "login": "s1-test", "name": null, "avatarUrl": null },
        "additions": 2,
        "deletions": 1,
        "changedFiles": 1,
        "mergeable": "MERGEABLE",
        "reviewDecision": null,
        "autoMergeRequest": null,
        "baseRef": { "compare": { "behindBy": 0 } },
        "reviewThreads": empty_conn,
        "comments": empty_conn,
        "reviews": empty_conn,
        "commits": commits
    });
    let pr1_detail = json!({
        "viewer": { "login": "s1-test" },
        "repository": {
            "mergeCommitAllowed": true,
            "squashMergeAllowed": true,
            "rebaseMergeAllowed": true,
            "viewerPermission": "WRITE",
            "defaultBranchRef": { "name": "main" },
            "pullRequest": pr1_node
        }
    });

    let issues_resp = json!({
        "search": {
            "pageInfo": { "hasNextPage": false, "endCursor": null },
            "nodes": [{
                "__typename": "Issue",
                "id": "I_5",
                "number": 5,
                "title": "Crash on malformed config",
                "url": "https://github.com/s1-test/demo/issues/5",
                "state": "OPEN",
                "stateReason": null,
                "updatedAt": "2026-07-01T00:00:00Z",
                "closedAt": null,
                "listCreatedAt": "2026-07-01T00:00:00Z",
                "author": { "login": "contributor" },
                "labels": { "nodes": [{ "name": "bug" }] },
                "assignees": { "nodes": [] },
                "comments": { "totalCount": 0 }
            }]
        }
    });

    let pr_search = json!({
        "viewer": { "login": "s1-test" },
        "search": {
            "pageInfo": { "hasNextPage": false, "endCursor": null },
            "nodes": prs
        }
    });

    let mut state: Value = serde_json::from_slice(&fs::read(state_path).unwrap()).unwrap();
    state["routes"] = json!({
        "POST /graphql PullRequestSearch": { "status": 200, "body": { "data": pr_search } },
        "POST /graphql PullRequestCore": { "status": 200, "body": { "data": pr1_detail } },
        "POST /graphql IssueSearch": { "status": 200, "body": { "data": issues_resp } },
        "POST /graphql IssueSearchWithStatus": { "status": 200, "body": { "data": issues_resp } },
        "PATCH /repos/s1-test/demo/pulls/2": {
            "status": 200,
            "set": { "closed_pr_2": true },
            "body": { "id": 2, "number": 2, "state": "closed" }
        }
    });
    fs::write(state_path, serde_json::to_vec_pretty(&state).unwrap()).unwrap();
}

async fn rpc<O: Op>(engine: &Arc<Engine>, params: &O::Params) -> Result<O::Output, ErrorCode>
where
    O::Params: serde::Serialize,
    O::Output: DeserializeOwned,
{
    let req = Request::new::<O>("req", params).unwrap();
    match engine.handle(&req).await {
        Ok(val) => Ok(serde_json::from_value(val).unwrap()),
        Err(err) => Err(err.code),
    }
}

struct SpyProvider {
    mcp: bool,
    seen_configs: Arc<Mutex<Vec<SessionConfig>>>,
}

impl Provider for SpyProvider {
    fn capabilities(&self) -> Capabilities {
        Capabilities {
            mcp: self.mcp,
            ..Capabilities::native()
        }
    }

    fn start(&self, config: SessionConfig) -> BoxFuture<Result<DriverHandle, StartError>> {
        self.seen_configs.lock().unwrap().push(config);
        Box::pin(async move {
            let (handle, events, mut commands) = DriverHandle::channel();
            tokio::spawn(async move {
                events.ready("spy-session-1");
                while let Some(cmd) = commands.recv().await {
                    match cmd {
                        DriverCommand::Prompt { .. } => {
                            events.emit(DriverEvent::TextDone {
                                key: "msg-1".into(),
                                channel: s1_protocol::event::DeltaChannel::Message,
                                text: Some("Spy steward reply.".into()),
                            });
                            events.emit(DriverEvent::turn_ended(
                                StopReason::EndTurn,
                                None,
                                Default::default(),
                            ));
                        }
                        DriverCommand::Shutdown => break,
                        _ => {}
                    }
                }
            });
            Ok(handle)
        })
    }

    fn probe(&self, _command: LaunchCommand) -> BoxFuture<ProviderStatus> {
        Box::pin(async {
            ProviderStatus {
                authenticated: Some(true),
                ..ProviderStatus::installed(Some("1.0.0".into()))
            }
        })
    }
}

struct TestHarness {
    _temp: tempfile::TempDir,
    _server: Child,
    github_state: PathBuf,
    repo: PathBuf,
    daemon_home: PathBuf,
    clock: ManualClock,
    engine: Arc<Engine>,
    project_id: ProjectId,
    events: broadcast::Receiver<s1_protocol::rpc::EventFrame>,
}

impl TestHarness {
    async fn new(spy: Option<(String, Arc<SpyProvider>)>) -> Self {
        let temp = tempfile::tempdir().unwrap();
        let repo = create_sandbox_repo(temp.path()).await;
        let (_server, address, github_state) = start_fake_github(temp.path()).await;
        write_github_routes(&github_state, "FAILURE", true, true);

        let daemon_home = temp.path().join("daemon");
        fs::create_dir_all(&daemon_home).unwrap();
        let env = fake_gh_env(temp.path(), Some(address));
        let mut registry =
            AgentRegistry::empty().with(AgentSpec::new("fake", "Fake", AgentKind::Fake, "fake"));
        if let Some((ref id, _)) = spy {
            registry.upsert(AgentSpec::new(id, id, AgentKind::Acp, id));
        }
        let mut launcher = Launcher::new(registry, env)
            .with_provider(AgentKind::Fake, Arc::new(FakeProvider::new(Duration::ZERO)));
        if let Some((id, provider)) = spy {
            launcher =
                launcher.with_instance(AgentSpec::new(&id, &id, AgentKind::Acp, &id), provider);
        }
        let (clock, manual_clock) = Clock::manual(BASE_TIME_MS);
        let store = Arc::new(Store::open(&daemon_home.join("daemon.db")).unwrap());
        let engine = Engine::with_clock(store.clone(), Arc::new(launcher), "steward-test", clock);
        engine.set_paths(DaemonPaths {
            home: daemon_home.clone(),
            database: daemon_home.join("daemon.db"),
            ..Default::default()
        });
        engine.refresh_agents().await;
        engine.start_mcp().await.unwrap();
        let project = store
            .create_project(repo.to_str().unwrap(), "demo", Some("fake"), BASE_TIME_MS)
            .unwrap();
        let events = engine.hub().subscribe_env();

        Self {
            _temp: temp,
            _server,
            github_state,
            repo,
            daemon_home,
            clock: manual_clock,
            engine,
            project_id: project.project_id,
            events,
        }
    }

    async fn create_stale_worktree_with_cache(&self) -> PathBuf {
        let stale_thread = rpc::<ThreadCreate>(
            &self.engine,
            &ThreadCreateParams {
                workspace_strategy: Some(WorkspaceStrategy::Worktree {
                    base_ref: "main".into(),
                    branch: Some("wt-stale".into()),
                    start_from_origin: Some(false),
                }),
                project_id: self.project_id.clone(),
                agent_id: "fake".into(),
                title: Some("Old worktree".into()),
                permission_mode: None,
                model_id: None,
                effort: None,
                service_tier: None,
                interaction_mode: None,
            },
        )
        .await
        .unwrap();
        let wt_path = PathBuf::from(stale_thread.worktree_path.unwrap());
        let cache_dir = wt_path.join("target");
        fs::create_dir_all(&cache_dir).unwrap();
        fs::write(cache_dir.join("artifact.bin"), vec![42u8; 8192]).unwrap();
        let _ = rpc::<WorktreeRefresh>(&self.engine, &Empty {})
            .await
            .unwrap();
        wt_path
    }
}

fn find_proposal(proposals: &[Proposal], kind: ProposalActionKind) -> &Proposal {
    proposals
        .iter()
        .find(|proposal| proposal.action_kind == kind)
        .unwrap_or_else(|| panic!("missing proposal of kind {kind}"))
}

#[tokio::test]
async fn patrol_discovers_deduplicates_executes_and_manages_lifecycle() {
    let mut h = TestHarness::new(None).await;
    let wt_path = h.create_stale_worktree_with_cache().await;

    let state = rpc::<StewardConfigure>(
        &h.engine,
        &StewardConfigureParams {
            project_id: h.project_id.clone(),
            enabled: Some(true),
            agent_id: Some(Some("fake".into())),
            patrol_interval_minutes: Some(60),
            weekdays: Some(vec![0, 1, 2, 3, 4, 5, 6]),
            triage_enabled: Some(false),
            auto_approve: Some(vec![]),
        },
    )
    .await
    .unwrap();
    assert!(state.record.enabled);
    let steward_thread_id = state.record.thread_id.clone().unwrap();
    let steward_thread = h.engine.store().thread(&steward_thread_id).unwrap();
    assert!(steward_thread.organization.pinned_at.is_some());
    assert_eq!(steward_thread.creation_source, CreationSource::Server);
    assert_eq!(steward_thread.created_by, Actor::System);

    let report1: StewardPatrolReport = rpc::<StewardPatrolRun>(
        &h.engine,
        &StewardPatrolRunParams {
            project_id: h.project_id.clone(),
        },
    )
    .await
    .unwrap();
    assert!(report1.discovered >= 8);
    assert!(report1.digest.is_some(), "first patrol should emit digest");

    let mut digest_events = 0u32;
    while let Ok(frame) = h.events.try_recv() {
        if matches!(frame.env_event(), Some(EnvEvent::StewardDigestReady { .. })) {
            digest_events += 1;
        }
    }
    assert_eq!(digest_events, 1);

    let state1 = rpc::<StewardGet>(
        &h.engine,
        &StewardGetParams {
            project_id: h.project_id.clone(),
        },
    )
    .await
    .unwrap();
    assert_eq!(state1.record.status, StewardStatus::NeedsAttention);
    for expected in [
        ProposalActionKind::DeleteMergedBranch,
        ProposalActionKind::RemoveStaleWorktree,
        ProposalActionKind::ClearBuildCaches,
        ProposalActionKind::FixFailedCi,
        ProposalActionKind::CloseStalePullRequest,
        ProposalActionKind::RebaseConflictingPullRequest,
        ProposalActionKind::ReviewRequestedPullRequest,
        ProposalActionKind::TriageNewIssue,
    ] {
        find_proposal(&state1.proposals, expected);
    }

    h.clock.advance(Duration::from_millis(3_600_000));
    let report2 = rpc::<StewardPatrolRun>(
        &h.engine,
        &StewardPatrolRunParams {
            project_id: h.project_id.clone(),
        },
    )
    .await
    .unwrap();
    assert_eq!(report2.discovered, 0);
    assert!(
        report2.digest.is_none(),
        "digest must not re-fire within 24 hours"
    );
    let state2 = rpc::<StewardGet>(
        &h.engine,
        &StewardGetParams {
            project_id: h.project_id.clone(),
        },
    )
    .await
    .unwrap();
    assert_eq!(state2.proposals.len(), state1.proposals.len());

    h.clock.advance(Duration::from_millis(23 * 3_600_000 + 1));
    let report3 = rpc::<StewardPatrolRun>(
        &h.engine,
        &StewardPatrolRunParams {
            project_id: h.project_id.clone(),
        },
    )
    .await
    .unwrap();
    assert!(
        report3.digest.is_some(),
        "digest should fire again after 24 hours"
    );

    let cache_prop = find_proposal(&state2.proposals, ProposalActionKind::ClearBuildCaches);
    let cache_done = rpc::<StewardProposalAct>(
        &h.engine,
        &StewardProposalActParams {
            proposal_id: cache_prop.proposal_id.clone(),
            action: StewardProposalAction::Approve,
        },
    )
    .await
    .unwrap();
    assert_eq!(cache_done.status, ProposalStatus::Executed);
    assert!(!wt_path.join("target").exists());

    let wt_prop = find_proposal(&state2.proposals, ProposalActionKind::RemoveStaleWorktree);
    let wt_done = rpc::<StewardProposalAct>(
        &h.engine,
        &StewardProposalActParams {
            proposal_id: wt_prop.proposal_id.clone(),
            action: StewardProposalAction::Approve,
        },
    )
    .await
    .unwrap();
    assert_eq!(wt_done.status, ProposalStatus::Executed);
    assert!(!wt_path.exists());

    let branch_prop = state2
        .proposals
        .iter()
        .find(|proposal| {
            matches!(
                &proposal.payload,
                ProposalPayload::MergedBranch { branch, .. } if branch == "feat/merged"
            )
        })
        .expect("missing DeleteMergedBranch proposal for feat/merged");
    let branch_done = rpc::<StewardProposalAct>(
        &h.engine,
        &StewardProposalActParams {
            proposal_id: branch_prop.proposal_id.clone(),
            action: StewardProposalAction::Approve,
        },
    )
    .await
    .unwrap();
    assert_eq!(branch_done.status, ProposalStatus::Executed);
    let branches = run_git(&h.repo, &["branch", "--list", "feat/merged"]).await;
    assert!(branches.is_empty());

    let stale_pr_prop = find_proposal(&state2.proposals, ProposalActionKind::CloseStalePullRequest);
    let stale_pr_done = rpc::<StewardProposalAct>(
        &h.engine,
        &StewardProposalActParams {
            proposal_id: stale_pr_prop.proposal_id.clone(),
            action: StewardProposalAction::Approve,
        },
    )
    .await
    .unwrap();
    assert_eq!(stale_pr_done.status, ProposalStatus::Executed);
    let gh_state: Value = serde_json::from_slice(&fs::read(&h.github_state).unwrap()).unwrap();
    assert_eq!(gh_state["values"]["closed_pr_2"], true);

    let ci_prop = find_proposal(&state2.proposals, ProposalActionKind::FixFailedCi);
    let ci_done = rpc::<StewardProposalAct>(
        &h.engine,
        &StewardProposalActParams {
            proposal_id: ci_prop.proposal_id.clone(),
            action: StewardProposalAction::Approve,
        },
    )
    .await
    .unwrap();
    assert_eq!(ci_done.status, ProposalStatus::Executed);
    let child_id = ci_done.child_thread_id.clone().unwrap();
    let child_thread = h.engine.store().thread(&child_id).unwrap();
    assert_eq!(child_thread.parent_thread_id, Some(steward_thread_id));
    assert!(child_thread.worktree_path.is_some());

    let review_prop = find_proposal(
        &state2.proposals,
        ProposalActionKind::ReviewRequestedPullRequest,
    );
    let dismissed = rpc::<StewardProposalAct>(
        &h.engine,
        &StewardProposalActParams {
            proposal_id: review_prop.proposal_id.clone(),
            action: StewardProposalAction::Dismiss {
                reason: Some("Already reviewed offline".into()),
            },
        },
    )
    .await
    .unwrap();
    assert_eq!(dismissed.status, ProposalStatus::Dismissed);
    let mem_path = h
        .daemon_home
        .join("stewards")
        .join(h.project_id.as_str())
        .join("MEMORY.md");
    let mem_text = fs::read_to_string(&mem_path).unwrap();
    assert!(mem_text.contains("dismissed"));
    assert!(mem_text.contains("Already reviewed offline"));
    assert!(
        run_git(&h.repo, &["status", "--porcelain"])
            .await
            .is_empty()
    );

    let conflict_prop = find_proposal(
        &state2.proposals,
        ProposalActionKind::RebaseConflictingPullRequest,
    );
    let snooze_until = h.clock.now_ms() + 3_600_000;
    let snoozed = rpc::<StewardProposalAct>(
        &h.engine,
        &StewardProposalActParams {
            proposal_id: conflict_prop.proposal_id.clone(),
            action: StewardProposalAction::Snooze {
                until: snooze_until,
            },
        },
    )
    .await
    .unwrap();
    assert_eq!(snoozed.status, ProposalStatus::Snoozed);

    write_github_routes(&h.github_state, "SUCCESS", false, true);
    h.clock.advance(Duration::from_millis(60_000));
    rpc::<StewardPatrolRun>(
        &h.engine,
        &StewardPatrolRunParams {
            project_id: h.project_id.clone(),
        },
    )
    .await
    .unwrap();
    let mid_state = rpc::<StewardGet>(
        &h.engine,
        &StewardGetParams {
            project_id: h.project_id.clone(),
        },
    )
    .await
    .unwrap();
    assert_eq!(
        find_proposal(
            &mid_state.proposals,
            ProposalActionKind::ReviewRequestedPullRequest
        )
        .status,
        ProposalStatus::Dismissed
    );
    assert_eq!(
        find_proposal(
            &mid_state.proposals,
            ProposalActionKind::RebaseConflictingPullRequest
        )
        .status,
        ProposalStatus::Snoozed
    );

    h.clock.advance(Duration::from_millis(3_600_000));
    rpc::<StewardPatrolRun>(
        &h.engine,
        &StewardPatrolRunParams {
            project_id: h.project_id.clone(),
        },
    )
    .await
    .unwrap();
    let woken_state = rpc::<StewardGet>(
        &h.engine,
        &StewardGetParams {
            project_id: h.project_id.clone(),
        },
    )
    .await
    .unwrap();
    assert_eq!(
        find_proposal(
            &woken_state.proposals,
            ProposalActionKind::RebaseConflictingPullRequest
        )
        .status,
        ProposalStatus::Open
    );

    run_git(&h.repo, &["branch", "feat/external"]).await;
    rpc::<StewardPatrolRun>(
        &h.engine,
        &StewardPatrolRunParams {
            project_id: h.project_id.clone(),
        },
    )
    .await
    .unwrap();
    let ext_before = rpc::<StewardGet>(
        &h.engine,
        &StewardGetParams {
            project_id: h.project_id.clone(),
        },
    )
    .await
    .unwrap();
    let ext_prop = ext_before
        .proposals
        .iter()
        .find(|p| p.fingerprint == "merged_branch:feat/external")
        .unwrap()
        .clone();
    assert_eq!(ext_prop.status, ProposalStatus::Open);

    run_git(&h.repo, &["branch", "-d", "feat/external"]).await;
    let ext_report = rpc::<StewardPatrolRun>(
        &h.engine,
        &StewardPatrolRunParams {
            project_id: h.project_id.clone(),
        },
    )
    .await
    .unwrap();
    assert!(ext_report.resolved >= 1);
    let ext_after = rpc::<StewardGet>(
        &h.engine,
        &StewardGetParams {
            project_id: h.project_id.clone(),
        },
    )
    .await
    .unwrap();
    let ext_resolved = ext_after
        .proposals
        .iter()
        .find(|p| p.proposal_id == ext_prop.proposal_id)
        .unwrap();
    assert_eq!(ext_resolved.status, ProposalStatus::Resolved);
}

#[tokio::test]
async fn auto_approve_validation_whitelist_and_l2_triage() {
    let h = TestHarness::new(None).await;

    for bad_kind in [
        ProposalActionKind::FixFailedCi,
        ProposalActionKind::CloseStalePullRequest,
    ] {
        let err = rpc::<StewardConfigure>(
            &h.engine,
            &StewardConfigureParams {
                project_id: h.project_id.clone(),
                enabled: Some(true),
                agent_id: None,
                patrol_interval_minutes: None,
                weekdays: None,
                triage_enabled: None,
                auto_approve: Some(vec![bad_kind]),
            },
        )
        .await
        .unwrap_err();
        assert_eq!(err, ErrorCode::InvalidParams);
    }

    let err = rpc::<StewardConfigure>(
        &h.engine,
        &StewardConfigureParams {
            project_id: h.project_id.clone(),
            enabled: Some(true),
            agent_id: None,
            patrol_interval_minutes: Some(4),
            weekdays: None,
            triage_enabled: None,
            auto_approve: None,
        },
    )
    .await
    .unwrap_err();
    assert_eq!(err, ErrorCode::InvalidParams);

    rpc::<StewardConfigure>(
        &h.engine,
        &StewardConfigureParams {
            project_id: h.project_id.clone(),
            enabled: Some(true),
            agent_id: Some(Some("fake".into())),
            patrol_interval_minutes: Some(60),
            weekdays: Some(vec![0, 1, 2, 3, 4, 5, 6]),
            triage_enabled: Some(false),
            auto_approve: Some(vec![ProposalActionKind::DeleteMergedBranch]),
        },
    )
    .await
    .unwrap();

    let report_no_triage = rpc::<StewardPatrolRun>(
        &h.engine,
        &StewardPatrolRunParams {
            project_id: h.project_id.clone(),
        },
    )
    .await
    .unwrap();
    assert_eq!(report_no_triage.triaged, 0);
    assert!(report_no_triage.auto_executed >= 1);

    let state_no_triage = rpc::<StewardGet>(
        &h.engine,
        &StewardGetParams {
            project_id: h.project_id.clone(),
        },
    )
    .await
    .unwrap();
    let branch_auto = find_proposal(
        &state_no_triage.proposals,
        ProposalActionKind::DeleteMergedBranch,
    );
    assert_eq!(branch_auto.status, ProposalStatus::AutoExecuted);
    assert!(
        run_git(&h.repo, &["branch", "--list", "feat/merged"])
            .await
            .is_empty()
    );
    let issue_untriaged = find_proposal(
        &state_no_triage.proposals,
        ProposalActionKind::TriageNewIssue,
    );
    match &issue_untriaged.payload {
        ProposalPayload::NewIssue { triage, .. } => assert!(triage.is_none()),
        other => panic!("unexpected payload: {other:?}"),
    }

    rpc::<StewardConfigure>(
        &h.engine,
        &StewardConfigureParams {
            project_id: h.project_id.clone(),
            enabled: None,
            agent_id: None,
            patrol_interval_minutes: None,
            weekdays: None,
            triage_enabled: Some(true),
            auto_approve: None,
        },
    )
    .await
    .unwrap();

    let report_triage = rpc::<StewardPatrolRun>(
        &h.engine,
        &StewardPatrolRunParams {
            project_id: h.project_id.clone(),
        },
    )
    .await
    .unwrap();
    assert_eq!(report_triage.triaged, 1);

    let state_triaged = rpc::<StewardGet>(
        &h.engine,
        &StewardGetParams {
            project_id: h.project_id.clone(),
        },
    )
    .await
    .unwrap();
    let issue_triaged = find_proposal(&state_triaged.proposals, ProposalActionKind::TriageNewIssue);
    match &issue_triaged.payload {
        ProposalPayload::NewIssue {
            triage: Some(triage),
            ..
        } => {
            assert_eq!(triage.priority, TriagePriority::High);
            assert!(!triage.summary.is_empty());
        }
        other => panic!("expected triaged issue, got {other:?}"),
    }
    assert!(state_triaged.memory.memory.contains("triaged issue #5"));
}

async fn wait_for_turn_ended(
    engine: &Engine,
    thread_id: &ThreadId,
    rx: &mut broadcast::Receiver<EventFrame>,
    expected_stop: Option<StopReason>,
) {
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            if let Some(last) = engine
                .store()
                .runs(thread_id)
                .unwrap()
                .last()
                .filter(|r| r.ended_at.is_some())
            {
                if let Some(expected) = expected_stop {
                    assert_eq!(last.stop_reason, Some(expected));
                }
                break;
            }
            match rx.recv().await {
                Ok(frame) => {
                    if let Some((_, ThreadEvent::TurnEnded { stop_reason, .. })) =
                        frame.thread_event()
                    {
                        if let Some(expected) = expected_stop {
                            assert_eq!(stop_reason, expected);
                        }
                        break;
                    }
                }
                Err(broadcast::error::RecvError::Lagged(_)) => continue,
                Err(broadcast::error::RecvError::Closed) => {
                    panic!("thread event stream closed")
                }
            }
        }
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn steward_thread_injects_bounded_memory_supports_fake_patrol_and_handles_non_mcp() {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let spy = Arc::new(SpyProvider {
        mcp: true,
        seen_configs: seen.clone(),
    });
    let h = TestHarness::new(Some(("spy-mcp".into(), spy))).await;

    let long_soul = (1..=110)
        .map(|i| format!("soul rule {i}"))
        .collect::<Vec<_>>()
        .join("\n");
    let long_memory = (1..=150)
        .map(|i| format!("memory fact {i}"))
        .collect::<Vec<_>>()
        .join("\n");
    rpc::<StewardMemoryUpdate>(
        &h.engine,
        &StewardMemoryUpdateParams {
            project_id: h.project_id.clone(),
            target: StewardMemoryTarget::Soul,
            content: long_soul,
        },
    )
    .await
    .unwrap();
    rpc::<StewardMemoryUpdate>(
        &h.engine,
        &StewardMemoryUpdateParams {
            project_id: h.project_id.clone(),
            target: StewardMemoryTarget::Memory,
            content: long_memory,
        },
    )
    .await
    .unwrap();

    let configured = rpc::<StewardConfigure>(
        &h.engine,
        &StewardConfigureParams {
            project_id: h.project_id.clone(),
            enabled: Some(true),
            agent_id: Some(Some("spy-mcp".into())),
            patrol_interval_minutes: Some(60),
            weekdays: Some(vec![0, 1, 2, 3, 4, 5, 6]),
            triage_enabled: Some(false),
            auto_approve: Some(vec![]),
        },
    )
    .await
    .unwrap();
    let steward_thread_id = configured.record.thread_id.expect("steward thread");
    let mut rx = h.engine.hub().subscribe_thread(&steward_thread_id);

    let thread = rpc::<StewardAsk>(
        &h.engine,
        &StewardAskParams {
            project_id: h.project_id.clone(),
            prompt: Some("Check status".into()),
        },
    )
    .await
    .unwrap();
    assert_eq!(thread.thread_id, steward_thread_id);
    wait_for_turn_ended(&h.engine, &thread.thread_id, &mut rx, None).await;
    {
        let configs = seen.lock().unwrap();
        assert_eq!(configs.len(), 1);
        let soul_instr = configs[0]
            .instructions
            .iter()
            .find(|i| i.key == "steward_soul")
            .unwrap();
        let memory_instr = configs[0]
            .instructions
            .iter()
            .find(|i| i.key == "steward_memory")
            .unwrap();
        assert!(soul_instr.text.starts_with("<steward_soul>\n"));
        assert!(soul_instr.text.lines().count() <= 82);
        assert!(memory_instr.text.starts_with("<steward_memory>\n"));
        assert!(memory_instr.text.lines().count() <= 122);
    }

    let fake_thread = rpc::<ThreadCreate>(
        &h.engine,
        &ThreadCreateParams {
            workspace_strategy: None,
            project_id: h.project_id.clone(),
            agent_id: "fake".into(),
            title: Some("Patrol test".into()),
            permission_mode: Some(PermissionMode::ApprovalRequired),
            model_id: None,
            effort: None,
            service_tier: None,
            interaction_mode: None,
        },
    )
    .await
    .unwrap();
    let mut fake_rx = h.engine.hub().subscribe_thread(&fake_thread.thread_id);
    rpc::<MessageSend>(
        &h.engine,
        &MessageSendParams {
            thread_id: fake_thread.thread_id.clone(),
            client_msg_id: ClientMsgId::new(),
            text: "/patrol".into(),
            fresh_context: false,
            context: None,
        },
    )
    .await
    .unwrap();
    wait_for_turn_ended(
        &h.engine,
        &fake_thread.thread_id,
        &mut fake_rx,
        Some(StopReason::EndTurn),
    )
    .await;
    let settled = h.engine.store().thread(&fake_thread.thread_id).unwrap();
    assert_eq!(settled.status, ThreadStatus::Completed);
    assert!(
        run_git(&h.repo, &["status", "--porcelain"])
            .await
            .is_empty()
    );

    let non_mcp_seen = Arc::new(Mutex::new(Vec::new()));
    let non_mcp = Arc::new(SpyProvider {
        mcp: false,
        seen_configs: non_mcp_seen,
    });
    let temp2 = tempfile::tempdir().unwrap();
    let repo2 = create_sandbox_repo(temp2.path()).await;
    let home2 = temp2.path().join("daemon");
    fs::create_dir_all(&home2).unwrap();
    let mut registry2 = AgentRegistry::empty();
    registry2.upsert(AgentSpec::new("no-mcp", "No MCP", AgentKind::Acp, "no-mcp"));
    let launcher2 = Launcher::new(registry2, fake_gh_env(temp2.path(), None)).with_instance(
        AgentSpec::new("no-mcp", "No MCP", AgentKind::Acp, "no-mcp"),
        non_mcp,
    );
    let store2 = Arc::new(Store::open(&home2.join("daemon.db")).unwrap());
    let (clock2, _manual2) = Clock::manual(BASE_TIME_MS);
    let engine2 = Engine::with_clock(store2.clone(), Arc::new(launcher2), "no-mcp-test", clock2);
    engine2.set_paths(DaemonPaths {
        home: home2.clone(),
        database: home2.join("daemon.db"),
        ..Default::default()
    });
    engine2.refresh_agents().await;
    let project2 = store2
        .create_project(
            repo2.to_str().unwrap(),
            "demo2",
            Some("no-mcp"),
            BASE_TIME_MS,
        )
        .unwrap();

    let state_non_mcp = rpc::<StewardConfigure>(
        &engine2,
        &StewardConfigureParams {
            project_id: project2.project_id.clone(),
            enabled: Some(true),
            agent_id: Some(Some("no-mcp".into())),
            patrol_interval_minutes: Some(60),
            weekdays: Some(vec![0, 1, 2, 3, 4, 5, 6]),
            triage_enabled: Some(true),
            auto_approve: Some(vec![]),
        },
    )
    .await
    .unwrap();
    assert_eq!(state_non_mcp.record.status, StewardStatus::McpUnsupported);

    let report_non_mcp = rpc::<StewardPatrolRun>(
        &engine2,
        &StewardPatrolRunParams {
            project_id: project2.project_id.clone(),
        },
    )
    .await
    .unwrap();
    assert_eq!(report_non_mcp.triaged, 0);
    assert!(report_non_mcp.discovered >= 1);

    let after_patrol = rpc::<StewardGet>(
        &engine2,
        &StewardGetParams {
            project_id: project2.project_id.clone(),
        },
    )
    .await
    .unwrap();
    assert_eq!(after_patrol.record.status, StewardStatus::McpUnsupported);
    let branch_prop = find_proposal(
        &after_patrol.proposals,
        ProposalActionKind::DeleteMergedBranch,
    );
    let executed = rpc::<StewardProposalAct>(
        &engine2,
        &StewardProposalActParams {
            proposal_id: branch_prop.proposal_id.clone(),
            action: StewardProposalAction::Approve,
        },
    )
    .await
    .unwrap();
    assert_eq!(executed.status, ProposalStatus::Executed);
}

#[tokio::test]
async fn shared_scheduler_triggers_due_steward_patrol_end_to_end() {
    let h = TestHarness::new(None).await;
    run_git(&h.repo, &["branch", "merged-via-scheduler"]).await;

    let configured = rpc::<StewardConfigure>(
        &h.engine,
        &StewardConfigureParams {
            project_id: h.project_id.clone(),
            enabled: Some(true),
            agent_id: Some(Some("fake".into())),
            patrol_interval_minutes: Some(15),
            weekdays: Some(vec![0, 1, 2, 3, 4, 5, 6]),
            triage_enabled: Some(false),
            auto_approve: Some(vec![]),
        },
    )
    .await
    .unwrap();
    assert_eq!(configured.record.last_patrol_at, None);
    let first_due_at = configured.record.next_patrol_at.unwrap();

    h.engine.start_steward_patrol();
    h.engine.start_steward_patrol();

    s1_daemon::scheduler::tick_once(&h.engine).await.unwrap();
    let before = rpc::<StewardGet>(
        &h.engine,
        &StewardGetParams {
            project_id: h.project_id.clone(),
        },
    )
    .await
    .unwrap();
    assert_eq!(before.record.last_patrol_at, None);

    let delta_ms = (first_due_at - h.clock.now_ms()).max(60_000) as u64;
    h.clock.advance(Duration::from_millis(delta_ms));
    s1_daemon::scheduler::tick_once(&h.engine).await.unwrap();

    let after = rpc::<StewardGet>(
        &h.engine,
        &StewardGetParams {
            project_id: h.project_id.clone(),
        },
    )
    .await
    .unwrap();
    assert_eq!(after.record.last_patrol_at, Some(h.clock.now_ms()));
    assert!(after.record.next_patrol_at.unwrap() > h.clock.now_ms());
    find_proposal(&after.proposals, ProposalActionKind::DeleteMergedBranch);
}
