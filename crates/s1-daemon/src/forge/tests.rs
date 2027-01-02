use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use s1_protocol::ops::{Empty, SettingsUpdate, SourceControlDiscover};
use s1_protocol::permission::PermissionMode;
use s1_protocol::pull_request::panel::PullRequestPanelTab;
use s1_protocol::pull_request::tools::{
    PullRequestReadSection, PullRequestReviewVerdict, ReadPullRequestInput, ReviewLineComment,
    ReviewPullRequestInput,
};
use s1_protocol::pull_request::{PullRequestMergeMethod, PullRequestState};

use super::pull_requests::MergeOptions;
use s1_protocol::rpc::Request;
use s1_protocol::settings::{ChatDefaults, SettingsUpdateParams};
use s1_provider::AgentRegistry;
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::{Child, Command};

use super::*;
use crate::agent::launcher::Launcher;
use crate::engine::{DaemonPaths, Engine};
use crate::settings::SettingsStore;
use crate::store::Store;
use crate::sync::LockExt;

mod app_fixture;
mod checkout_fixture;
mod created_fixture;
mod day_fixture;
mod issue_fixture;
mod listing_fixture;
mod merge_wait_fixture;
mod merged_checkout_fixture;
mod outside_fixture;
mod repository_fixture;
mod review_fixture;
mod stack_fixture;
mod watch_fixture;

const TOKEN: &str = "s1-test-github-token";

async fn open_fixture_pull(forge: &Forge, host: &GitHubHost, draft: bool) {
    forge
        .rest(
            host,
            RestRequest {
                method: Method::POST,
                body: Some(&json!({
                    "title": "Repair parser", "head": "fix/parser", "base": "main", "body": "Parser notes",
                    "draft": draft,
                })),
                ..RestRequest::get(&["repos", "s1-test", "demo", "pulls"])
            },
        )
        .await
        .unwrap();
}

async fn read_fixture_pull_request(forge: &Forge, host: &GitHubHost) -> Value {
    let repo = pull_requests::Repository::new("github.com", "s1-test/demo").unwrap();
    open_fixture_pull(forge, host, false).await;
    let status = forge
        .branch_pull_request(&repo, "fix/parser")
        .await
        .unwrap()
        .unwrap();
    assert!(
        forge
            .branch_pull_request(&repo, "main")
            .await
            .unwrap()
            .is_none()
    );
    let read = forge
        .read_pull_request(
            &repo,
            status.number,
            &ReadPullRequestInput {
                target: Default::default(),
                include: Some(vec![
                    PullRequestReadSection::Body,
                    PullRequestReadSection::Diff,
                ]),
                include_resolved: None,
                cursor: None,
            },
        )
        .await
        .unwrap();
    let value = serde_json::to_value(read).unwrap();
    assert_eq!(value["headBranch"], "fix/parser");
    assert_eq!(value["state"], "open");
    assert_eq!(value["body"], "Parser notes");
    assert!(value["diff"]["patch"].as_str().unwrap().contains("+new"));
    value
}

#[tokio::test]
async fn branch_lookup_ignores_another_forks_main_even_if_it_is_newer() {
    let temp = tempfile::tempdir().unwrap();
    let (_server, address, state) = fixture(temp.path()).await;
    let forge = Forge::new(fake_path(temp.path()), Clock::default(), None);
    forge
        .test_transport
        .set((address, crate::http::loopback().build().unwrap()))
        .unwrap();
    let repo = pull_requests::Repository::new("github.com", "s1-test/demo").unwrap();
    let node = |number, fork| {
        json!({
            "number": number, "title": "Change", "url":format!("https://github.com/s1-test/demo/pull/{number}"),
            "state":"OPEN","isDraft":false,"headRefName":"main","baseRefName":"stable","isCrossRepository":fork,
        })
    };
    let write = |nodes: Value| {
        let fixture = json!({"routes":{"POST /graphql PullRequestsByHead":{
            "body":{"data":{"repository":{"pullRequests":{"nodes":nodes}}}}
        }}});
        fs::write(&state, serde_json::to_vec(&fixture).unwrap()).unwrap();
    };
    write(json!([node(3, true)]));
    assert!(
        forge
            .branch_pull_request(&repo, "main")
            .await
            .unwrap()
            .is_none()
    );
    write(json!([node(3, true), node(4, false)]));
    let found = forge
        .branch_pull_request(&repo, "main")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(found.number.get(), 4);
    for repository in [
        Value::Null,
        json!({"pullRequests": {"nodes": [], "pageInfo": {"hasNextPage": true}}}),
    ] {
        let fixture = json!({"routes":{"POST /graphql PullRequestsByHead":{
            "body":{"data":{"repository":repository}}
        }}});
        fs::write(&state, serde_json::to_vec(&fixture).unwrap()).unwrap();
        assert!(forge.branch_pull_request(&repo, "main").await.is_err());
    }
}

#[tokio::test]
async fn a_large_patch_needs_one_panel_read_while_tool_output_remains_paged() {
    let temp = tempfile::tempdir().unwrap();
    let (_server, address, state) = fixture(temp.path()).await;
    let forge = Forge::new(fake_path(temp.path()), Clock::default(), None);
    forge
        .test_transport
        .set((address, crate::http::loopback().build().unwrap()))
        .unwrap();
    let repo = pull_requests::Repository::new("github.com", "s1-test/demo").unwrap();
    open_fixture_pull(&forge, &repo.host, false).await;
    let number = std::num::NonZeroU32::MIN;
    let mut fixture: Value = serde_json::from_slice(&fs::read(&state).unwrap()).unwrap();
    let patch = "+abcdefghijklmno".repeat(200_000);
    fixture["routes"]["GET /repos/s1-test/demo/pulls/1"] = json!({ "body": patch });
    fs::write(&state, serde_json::to_vec(&fixture).unwrap()).unwrap();
    let panel = forge
        .pull_request_panel(&repo, number, PullRequestPanelTab::Changes, None)
        .await
        .unwrap();
    assert_eq!(panel.next_cursor, None);
    assert_eq!(panel.patch.as_deref().map(str::len), Some(patch.len()));
    let read = |cursor: Option<String>| {
        let forge = &forge;
        let repo = &repo;
        async move {
            forge
                .read_pull_request(
                    repo,
                    number,
                    &ReadPullRequestInput {
                        target: Default::default(),
                        include: Some(vec![PullRequestReadSection::Diff]),
                        include_resolved: None,
                        cursor,
                    },
                )
                .await
                .map(|result| result.diff.unwrap())
        }
    };
    let tool = read(None).await.unwrap();
    assert_eq!(tool.patch.len(), 32_000);
    let cursor = tool.next_cursor.unwrap();
    assert!(cursor.starts_with("diff:32000:"));
    fixture["routes"]["GET /repos/s1-test/demo/pulls/1"] = json!({ "body": "+changed" });
    fs::write(&state, serde_json::to_vec(&fixture).unwrap()).unwrap();
    let next = read(Some(cursor)).await.unwrap();
    assert_eq!(next.patch, patch[32_000..64_000]);
    assert_eq!(
        read(Some("diff:32000:00000000".into())).await.err(),
        Some(Error::Invalid)
    );
}

#[tokio::test]
async fn pull_request_review_targets_and_merge_use_the_reviewed_head() {
    let temp = tempfile::tempdir().unwrap();
    let (_server, address, state) = fixture(temp.path()).await;
    let forge = Forge::new(fake_path(temp.path()), Clock::default(), None);
    assert!(
        forge
            .test_transport
            .set((address, crate::http::loopback().build().unwrap()))
            .is_ok()
    );
    let repo = pull_requests::Repository::new("github.com", "s1-test/demo").unwrap();
    open_fixture_pull(&forge, &repo.host, true).await;
    let number = std::num::NonZeroU32::MIN;
    let panel = forge
        .pull_request_panel(&repo, number, PullRequestPanelTab::Commits, None)
        .await
        .unwrap();
    assert_eq!(panel.commits[0].title, "Update parser");
    assert!(panel.can_mark_ready);
    let head = panel.head_sha.unwrap();
    assert_eq!(
        forge
            .merge_pull_request(&repo, number, &head, MergeOptions::default())
            .await,
        Err(Error::Invalid)
    );
    assert!(
        !forge
            .mark_pull_request_ready(&repo, number, panel.version.as_deref())
            .await
            .unwrap()
            .is_draft
    );
    let review = ReviewPullRequestInput {
        target: Default::default(),
        verdict: PullRequestReviewVerdict::Comment,
        expected_head_sha: Some(head.clone()),
        body: Some("Test the empty key.".into()),
        comments: Some(vec![ReviewLineComment {
            path: "src/parser.rs".into(),
            line: number,
            start_line: None,
            side: None,
            body: "Use an empty-key case here.".into(),
        }]),
    };
    forge
        .submit_pull_request_review(&repo, number, review)
        .await
        .unwrap();
    assert_eq!(
        forge
            .pull_request_response_subject(&repo, number, Some("other-thread"))
            .await,
        Err(Error::Invalid)
    );
    let thread = forge
        .pull_request_response_subject(&repo, number, Some("PRRT_1_0"))
        .await
        .unwrap();
    forge
        .comment_on_pull_request(&repo, &thread, true, "Added the case.")
        .await
        .unwrap();
    forge
        .set_pull_request_review_resolution(&repo, &thread, true)
        .await
        .unwrap();
    let reviews = forge
        .pull_request_panel(&repo, number, PullRequestPanelTab::Reviews, None)
        .await
        .unwrap()
        .reviews;
    assert!(
        reviews
            .iter()
            .any(|review| review.body == "Added the case.")
    );
    assert_eq!(
        forge
            .merge_pull_request(&repo, number, "stale", MergeOptions::default())
            .await,
        Err(Error::Invalid)
    );
    let mut fixture: Value = serde_json::from_slice(&fs::read(&state).unwrap()).unwrap();
    fixture["values"]["merge_message"] = json!(
        "GitHub’s proposed body\n\nCo-authored-by: Codex <codex@openai.com>\nCo-authored-by: Human <human@example.com>"
    );
    fs::write(&state, serde_json::to_vec(&fixture).unwrap()).unwrap();

    let merged = forge
        .merge_pull_request(
            &repo,
            number,
            &head,
            MergeOptions {
                default_method: Some(PullRequestMergeMethod::Squash),
                remove_agent_credits: true,
                ..Default::default()
            },
        )
        .await
        .unwrap();
    assert_eq!(merged.state, PullRequestState::Merged);
    let saved: Value = serde_json::from_slice(&fs::read(&state).unwrap()).unwrap();
    assert_eq!(
        saved["values"]["merge_input"],
        json!({
            "pullRequestId": "PR_1",
            "expectedHeadOid": head,
            "mergeMethod": "SQUASH",
            "commitBody": "GitHub’s proposed body\n\nCo-authored-by: Human <human@example.com>",
        })
    );
    assert_eq!(
        forge
            .merge_pull_request(&repo, number, &head, MergeOptions::default())
            .await
            .unwrap(),
        merged
    );
}

#[tokio::test]
async fn workbench_merge_rechecks_same_head_after_ci_review_and_base_changes() {
    use s1_client_core::pull_requests::{PullRequestFocus, panel_reasons};

    let temp = tempfile::tempdir().unwrap();
    let (_server, address, state) = fixture(temp.path()).await;
    let forge = Forge::new(fake_path(temp.path()), Clock::default(), None);
    forge
        .test_transport
        .set((address, crate::http::loopback().build().unwrap()))
        .unwrap();
    let repo = pull_requests::Repository::new("github.com", "s1-test/demo").unwrap();
    open_fixture_pull(&forge, &repo.host, false).await;
    let number = std::num::NonZeroU32::MIN;
    let mut fixture: Value = serde_json::from_slice(&fs::read(&state).unwrap()).unwrap();
    fixture["values"]["conclusion"] = json!("success");
    fixture["values"]["review_decision"] = json!("APPROVED");
    let write = |value: &Value| fs::write(&state, serde_json::to_vec(value).unwrap()).unwrap();
    write(&fixture);
    let approved = forge
        .pull_request_panel(&repo, number, PullRequestPanelTab::Checks, None)
        .await
        .unwrap();
    assert_eq!(approved.checks_complete, Some(true));
    assert_eq!(approved.checks[0].required, Some(true));
    assert!(approved.checks[0].started_at.is_some() && approved.checks[0].completed_at.is_some());
    assert_eq!(panel_reasons(&approved), [PullRequestFocus::Ready]);
    let head = approved.head_sha.unwrap();
    let merge = || {
        forge.merge_pull_request(
            &repo,
            number,
            &head,
            MergeOptions {
                expected_version: approved.version.clone(),
                ..Default::default()
            },
        )
    };
    for (key, value) in [
        ("conclusion", Value::Null),
        ("conclusion", json!("failure")),
        ("conclusion", json!("action_required")),
        ("conclusion", json!("cancelled")),
        ("review_decision", json!("CHANGES_REQUESTED")),
        ("review_decision", Value::Null),
    ] {
        let mut changed = fixture.clone();
        changed["values"][key] = value;
        write(&changed);
        assert_eq!(merge().await, Err(Error::Invalid));
    }
    let mut retargeted = fixture.clone();
    retargeted["values"]["pull"]["base"]["ref"] = json!("other");
    write(&retargeted);
    assert_eq!(merge().await, Err(Error::Invalid));
    fixture["values"]["pull"]["created_at"] = json!("2026-07-01T00:00:00Z");
    write(&fixture);
    let restarted = forge
        .pull_request_panel(&repo, number, PullRequestPanelTab::Checks, None)
        .await
        .unwrap();
    assert_ne!(
        restarted.checks[0].started_at,
        approved.checks[0].started_at
    );
    assert_eq!(restarted.version, approved.version);
    assert_eq!(merge().await.unwrap().state, PullRequestState::Merged);
}

fn scripts() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts")
}

async fn fixture(base: &Path) -> (Child, std::net::SocketAddr, PathBuf) {
    let state = base.join("github.json");
    fs::copy(scripts().join("fixtures/fake-github/state.json"), &state).unwrap();
    let mut server = Command::new("python3")
        .arg(scripts().join("fake-github.py"))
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

#[tokio::test]
async fn actions_log_storage_uses_one_anonymous_bounded_download() {
    let temp = tempfile::tempdir().unwrap();
    let (_server, address, state) = fixture(temp.path()).await;
    let forge = Forge::new(fake_path(temp.path()), Clock::default(), None);
    assert!(
        forge
            .test_transport
            .set((address, crate::http::loopback().build().unwrap()))
            .is_ok()
    );
    let host = GitHubHost::parse("github.com").unwrap();
    let job = ["repos", "s1-test", "demo", "actions", "jobs", "11", "logs"];
    let setup = |location: &str, second_status: u16, body: &str| {
        let mut stored: Value = serde_json::from_slice(&fs::read(&state).unwrap()).unwrap();
        stored["routes"] = json!({
            "GET /repos/s1-test/demo/actions/jobs/11/logs": {
                "status": 302, "headers": {
                    "Location": location, "Set-Cookie": "fixture-cookie=secret; Secure",
                },
            },
            "GET /_s1/job-log/one": {
                "status": second_status, "body": body,
                "headers": { "Location": "https://productionresultssa10.blob.core.windows.net/_s1/job-log/two" },
            },
            "GET /_s1/job-log/two": { "status": 200, "body": "Second download" },
        });
        fs::write(&state, serde_json::to_vec(&stored).unwrap()).unwrap();
    };
    let downloads = || {
        let stored: Value = serde_json::from_slice(&fs::read(&state).unwrap()).unwrap();
        stored["values"]["log_downloads"].as_u64().unwrap_or(0)
    };
    let allowed = "https://productionresultssa10.blob.core.windows.net/_s1/job-log/one?sig=private";
    setup(allowed, 200, "Build completed\n");
    assert_eq!(
        forge.job_log(&host, &job).await.unwrap().bytes,
        b"Build completed\n"
    );
    assert_eq!(downloads(), 1);
    for denied in [
        "http://productionresultssa10.blob.core.windows.net/_s1/job-log/one",
        "https://unrelated.blob.core.windows.net/_s1/job-log/one",
        "https://productionresultssa10.blob.core.windows.net.invalid/_s1/job-log/one",
        "https://results-receiver.actions.githubusercontent.com:8443/_s1/job-log/one",
    ] {
        setup(denied, 200, "Undesired request");
        assert!(matches!(
            forge.job_log(&host, &job).await,
            Err(Error::Invalid)
        ));
        assert_eq!(downloads(), 1);
    }
    setup(allowed, 302, "");
    assert!(matches!(
        forge.job_log(&host, &job).await,
        Err(Error::Invalid)
    ));
    assert_eq!(downloads(), 2);
    setup(allowed, 200, allowed);
    assert!(matches!(
        forge.job_log(&host, &job).await,
        Err(Error::Invalid)
    ));
    assert_eq!(downloads(), 3);
    let beyond_limit = "a".repeat(MAX_JOB_LOG + 1);
    setup(allowed, 200, &beyond_limit);
    let bounded = forge.job_log(&host, &job).await.unwrap();
    assert!(bounded.truncated);
    assert_eq!(bounded.bytes.len(), MAX_JOB_LOG);
    assert_eq!(downloads(), 4);
}

fn override_viewer(state: &Path, route: Option<Value>) {
    let mut document: Value = serde_json::from_slice(&fs::read(state).unwrap()).unwrap();
    let routes = document["routes"].as_object_mut().unwrap();
    if let Some(route) = route {
        routes.insert("GET /user".into(), route);
    } else {
        routes.remove("GET /user");
    }
    fs::write(state, serde_json::to_vec(&document).unwrap()).unwrap();
}

fn fake_path(base: &Path) -> Env {
    let bin = base.join("bin");
    fs::create_dir(&bin).unwrap();
    let fixture =
        s1_protocol::platform::canonicalize(scripts().join("fixtures/fake-github/bin/gh")).unwrap();
    let wrapper = r#"#!/bin/sh
if [ "$1 $2" = "auth token" ]; then
    [ -z "${GH_DEBUG:-}${GH_TOKEN:-}${GITHUB_TOKEN:-}${GH_ENTERPRISE_TOKEN:-}${GITHUB_ENTERPRISE_TOKEN:-}" ] || exit 2
    printf '%s\n' call >> "$GH_CONFIG_DIR/calls"
fi
exec "FIXTURE" "$@"
"#.replace("FIXTURE", fixture.to_str().unwrap());
    s1_provider::testing::install_script(&bin, "gh", &wrapper);
    [
        ("HOME".into(), base.display().to_string()),
        ("PATH".into(), format!("{}:/usr/bin:/bin", bin.display())),
        ("GH_CONFIG_DIR".into(), base.display().to_string()),
        ("GH_DEBUG".into(), "api".into()),
    ]
    .into()
}

struct LogWriter(Arc<Mutex<fs::File>>);

impl Write for LogWriter {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.locked().write(bytes)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.0.locked().flush()
    }
}

fn assert_clean(path: &Path) {
    for entry in fs::read_dir(path).unwrap() {
        let entry = entry.unwrap();
        if entry.file_type().unwrap().is_dir() {
            assert_clean(&entry.path());
        } else {
            assert_no_token(&fs::read(entry.path()).unwrap());
        }
    }
}

fn assert_no_token(bytes: &[u8]) {
    assert!(
        !bytes
            .windows(TOKEN.len())
            .any(|window| window == TOKEN.as_bytes())
    );
}

#[test]
fn only_bare_dns_hosts_and_github_cloud_environment_tokens() {
    for bad in [
        "https://github.com",
        "github.com:443",
        "x@github.com",
        "github.com/path",
        "github.com?x=1",
        "127.0.0.1",
        "[::1]",
        ".github.com",
        "github.com.",
        "a.-b",
    ] {
        assert_eq!(GitHubHost::parse(bad), Err(Error::Invalid), "{bad}");
    }
    let env = [
        ("GH_TOKEN".into(), " first ".into()),
        ("GITHUB_TOKEN".into(), "second".into()),
    ]
    .into();
    for host in [" GitHub.com ", "example.ghe.com"] {
        let host = GitHubHost::parse(host).unwrap();
        assert_eq!(
            credentials::environment_token(&host, &env),
            Some(("GH_TOKEN", "first"))
        );
    }
    let host = GitHubHost::parse("github.example.com").unwrap();
    assert!(credentials::environment_token(&host, &env).is_none());
    assert_eq!(
        host.url(Resource::Rest).unwrap().as_str(),
        "https://github.example.com/api/v3"
    );
    assert_eq!(
        host.url(Resource::GraphQl).unwrap().as_str(),
        "https://github.example.com/api/graphql"
    );
}

#[test]
fn primary_quota_and_secondary_backoff_preserve_newer_observations() {
    let key = (GitHubHost::parse("github.com").unwrap(), [0; 32]);
    let limits = Limits::default();
    let mut headers = header::HeaderMap::new();
    headers.insert(
        "x-ratelimit-remaining",
        header::HeaderValue::from_static("3"),
    );
    headers.insert("x-ratelimit-limit", header::HeaderValue::from_static("100"));
    headers.insert("x-ratelimit-reset", header::HeaderValue::from_static("10"));
    limits.observe(&key, Resource::Rest, &headers, 1_000);
    let admit = |resource, priority, now| limits.admit(&key, resource, priority, now);
    assert_eq!(
        admit(Resource::Rest, Priority::Background, 1_000),
        Err(Error::RateLimited { retry_at: 10_000 })
    );
    assert_eq!(admit(Resource::Rest, Priority::Interactive, 1_000), Ok(0));
    assert_eq!(admit(Resource::GraphQl, Priority::Background, 1_000), Ok(0));
    assert_eq!(limits.pause(&key, 0, None, 1_000), 31_000);
    limits.success(&key, 0, 2_000);
    assert_eq!(
        admit(Resource::GraphQl, Priority::Background, 2_000),
        Err(Error::RateLimited { retry_at: 31_000 })
    );
    assert_eq!(
        admit(Resource::GraphQl, Priority::Background, 31_000),
        Ok(1)
    );
    assert_eq!(limits.pause(&key, 1, None, 31_000), 91_000);
}

#[tokio::test]
async fn daemon_forge_flow_keeps_credentials_out_of_data_logs_and_events() {
    let temp = tempfile::tempdir().unwrap();
    let data = temp.path().join("daemon");
    fs::create_dir(&data).unwrap();
    let log = data.join("daemon.log");
    let log_file = Arc::new(Mutex::new(fs::File::create(&log).unwrap()));
    let _subscriber = tracing::subscriber::set_default(
        tracing_subscriber::fmt()
            .with_max_level(tracing::Level::TRACE)
            .with_writer(move || LogWriter(log_file.clone()))
            .finish(),
    );
    let (mut server, address, state) = fixture(temp.path()).await;
    assert!(address.ip().is_loopback());
    let env = fake_path(temp.path());
    let launcher = Arc::new(
        Launcher::new(AgentRegistry::empty(), env)
            .with_settings(Arc::new(SettingsStore::load(&data.join("settings.json")))),
    );
    let database = data.join("daemon.db");
    let engine = Engine::new(
        Arc::new(Store::open(&database).unwrap()),
        launcher,
        "forge-test",
    );
    engine.set_paths(DaemonPaths {
        home: data.clone(),
        database,
        log: Some(log),
        ..Default::default()
    });
    let forge = engine.forge();
    assert!(
        forge
            .test_transport
            .set((address, crate::http::loopback().build().unwrap()))
            .is_ok()
    );
    let mut events = engine.hub().subscribe_env();
    let change = Request::new::<SettingsUpdate>(
        "settings",
        &SettingsUpdateParams {
            defaults: Some(ChatDefaults {
                permission_mode: Some(PermissionMode::AutoAcceptEdits),
                ..Default::default()
            }),
            ..Default::default()
        },
    )
    .unwrap();
    let updated = engine.handle(&change).await.unwrap();
    let discovery = Request::new::<SourceControlDiscover>("discovery", &Empty {}).unwrap();
    let discovered = engine.handle(&discovery).await.unwrap();
    assert_eq!(
        discovered["source_control_providers"][0]["auth"]["account"],
        "s1-test"
    );
    let calls = temp.path().join("calls");
    assert!(
        !calls.exists(),
        "CLI discovery must not request a credential"
    );

    let host = GitHubHost::parse("github.com").unwrap();
    let viewer = || forge.rest(&host, RestRequest::get(&["user"]));
    assert_eq!(
        serde_json::from_slice::<Value>(&viewer().await.unwrap()).unwrap()["login"],
        "s1-test"
    );
    let graph: Value = forge
        .graphql(
            &host,
            Priority::Interactive,
            &GraphQlRequest {
                query: "query RoutingIdentityViewer { viewer { login databaseId } }",
                operation_name: "RoutingIdentityViewer",
                variables: json!({}),
            },
        )
        .await
        .unwrap();
    assert_eq!(graph["viewer"]["login"], "s1-test");
    let pull_request = read_fixture_pull_request(forge, &host).await;
    assert_eq!(fs::read_to_string(&calls).unwrap().lines().count(), 1);

    override_viewer(
        &state,
        Some(json!({"status":401, "body":{"message":TOKEN}})),
    );
    assert_eq!(viewer().await, Err(Error::Authentication));
    override_viewer(&state, None);
    assert!(viewer().await.is_ok());
    assert_eq!(fs::read_to_string(&calls).unwrap().lines().count(), 2);

    override_viewer(
        &state,
        Some(json!({"status":302, "headers":{"Location":"/graphql"}, "body":TOKEN})),
    );
    assert_eq!(viewer().await, Err(Error::Invalid));
    override_viewer(&state, Some(json!({"status":200, "body":{"login":TOKEN}})));
    assert_eq!(viewer().await, Err(Error::Invalid));
    let frame = tokio::time::timeout(Duration::from_secs(5), events.recv())
        .await
        .unwrap()
        .unwrap();
    for payload in [
        updated,
        discovered,
        graph,
        pull_request,
        serde_json::to_value(frame).unwrap(),
    ] {
        assert_no_token(&serde_json::to_vec(&payload).unwrap());
    }
    assert_clean(&data);
    server.kill().await.unwrap();
}
