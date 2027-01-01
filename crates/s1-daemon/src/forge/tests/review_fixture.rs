use super::*;

struct ReviewFixture {
    engine: Arc<Engine>,
    state: PathBuf,
    project_id: s1_protocol::ProjectId,
    _server: Child,
    _home: tempfile::TempDir,
}

impl ReviewFixture {
    async fn new() -> Self {
        Self::with_launcher(false).await
    }

    async fn with_launcher(fake: bool) -> Self {
        use s1_protocol::model::AgentKind;
        use s1_provider::{AgentSpec, fake::FakeProvider};
        let temp = tempfile::tempdir().unwrap();
        let (server, address, state) = fixture(temp.path()).await;
        let registry = AgentRegistry::empty();
        let launcher = if fake {
            let registry = registry.with(AgentSpec::new("fake", "Fake", AgentKind::Fake, "fake"));
            Launcher::new(registry, fake_path(temp.path()))
                .with_provider(AgentKind::Fake, Arc::new(FakeProvider::new(Duration::ZERO)))
        } else {
            Launcher::new(registry, fake_path(temp.path()))
        };
        let engine = Engine::new(
            Arc::new(Store::open(&temp.path().join("daemon.db")).unwrap()),
            Arc::new(launcher),
            "review-test",
        );
        if fake {
            engine.refresh_agents().await;
        }
        engine
            .forge()
            .test_transport
            .set((address, crate::http::loopback().build().unwrap()))
            .unwrap();
        let id = super::listing_fixture::add_workspace(
            &engine,
            temp.path(),
            "demo",
            "git@github.com:s1-test/demo.git",
        )
        .await;
        open_fixture_pull(
            engine.forge(),
            &GitHubHost::parse("github.com").unwrap(),
            false,
        )
        .await;

        Self {
            engine,
            state,
            project_id: id,
            _server: server,
            _home: temp,
        }
    }

    fn target(&self, number: u32) -> Value {
        json!({"host":"github.com","repository":"s1-test/demo","project_id":self.project_id,"number":number})
    }

    fn write(&self, mut params: Value) -> Value {
        params["target"] = self.target(1);
        params["expected_head_sha"] = json!("a".repeat(40));
        params
    }

    async fn call(&self, op: &str, params: Value) -> Result<Value, s1_protocol::RpcError> {
        let request = Request {
            id: "test".into(),
            op: format!("sourceControl.{op}"),
            params,
        };
        Box::pin(crate::rpc::dispatch::handle(&self.engine, &request)).await
    }
}

#[tokio::test]
async fn target_review_checks_head_subject_and_line_comment_ownership() {
    let fixture = ReviewFixture::new().await;
    let mut stale = fixture.write(json!({"title":"wrong"}));
    stale["expected_head_sha"] = json!("b".repeat(40));
    let err = fixture.call("pullRequest.update", stale).await.unwrap_err();
    assert_eq!(err.params.get("reason"), Some(&json!("head_changed")));
    assert!(
        fixture
            .call(
                "pullRequest.runAction",
                fixture.write(json!({"action":"delete-branch"}))
            )
            .await
            .is_err()
    );
    assert!(
        fixture
            .call(
                "pullRequest.submitReview",
                fixture.write(json!({"verdict":"approve","body":"","comments":[]}))
            )
            .await
            .is_err()
    );
    assert!(
        fixture
            .call(
                "pullRequest.setReaction",
                fixture.write(json!({"subject_id":"wrong","content":"eyes","reacted":true}))
            )
            .await
            .is_err()
    );
    let line = json!({"path":"src/parser.rs","line":3,"startLine":2,"side":"new","body":"test"});
    fixture
        .call(
            "pullRequest.submitReview",
            fixture.write(json!({"verdict":"comment","body":"","comments":[line]})),
        )
        .await
        .unwrap();
    let activity = fixture
        .call("pullRequest.activity", json!({"target":fixture.target(1)}))
        .await
        .unwrap();
    let thread = &activity["threads"][0]["id"];
    assert_eq!(thread, "PRRT_1_0");
    let first = &activity["threads"][0]["comments"][0];
    assert_eq!(
        first["avatar_url"],
        format!(
            "https://avatars.invalid/{}.png",
            first["author"].as_str().unwrap()
        )
    );
    assert!(
        fixture
            .call(
                "pullRequest.replyToThread",
                fixture.write(json!({"thread_id":"elsewhere","body":"no"}))
            )
            .await
            .is_err()
    );
    fixture
        .call(
            "pullRequest.replyToThread",
            fixture.write(json!({"thread_id":thread,"body":"reply"})),
        )
        .await
        .unwrap();
    for resolved in [true, false] {
        fixture
            .call(
                "pullRequest.setThreadResolution",
                fixture.write(json!({"thread_id":thread,"resolved":resolved})),
            )
            .await
            .unwrap();
    }
}

#[tokio::test]
async fn target_actions_follow_the_viewer_and_pin_the_merge_queue() {
    let fixture = ReviewFixture::new().await;
    for action in [
        "draft",
        "ready",
        "enable-auto-merge",
        "disable-auto-merge",
        "close",
        "reopen",
    ] {
        fixture
            .call(
                "pullRequest.runAction",
                fixture.write(json!({"action":action,"merge_method":"squash"})),
            )
            .await
            .unwrap();
    }
    let mut stored: Value = serde_json::from_slice(&fs::read(&fixture.state).unwrap()).unwrap();
    stored["values"]["fork"] = json!(true);
    fs::write(&fixture.state, serde_json::to_vec(&stored).unwrap()).unwrap();
    fixture
        .call(
            "pullRequest.update",
            fixture.write(json!({"maintainer_can_modify":false})),
        )
        .await
        .unwrap();
    let panel = fixture
        .call(
            "pullRequest.get",
            json!({"target":fixture.target(1),"tab":"description"}),
        )
        .await
        .unwrap();
    assert_eq!(panel["permissions"]["maintainer_can_modify"], false);
    stored["values"]["other_author"] = json!(true);
    fs::write(&fixture.state, serde_json::to_vec(&stored).unwrap()).unwrap();
    for (verdict, body) in [("approve", ""), ("request-changes", "Revise this")] {
        fixture
            .call(
                "pullRequest.submitReview",
                fixture.write(json!({"verdict":verdict,"body":body,"comments":[]})),
            )
            .await
            .unwrap();
    }
    let mut stored: Value = serde_json::from_slice(&fs::read(&fixture.state).unwrap()).unwrap();
    stored["values"]["merge_queue"] = json!(true);
    stored["values"]["conclusion"] = json!("success");
    fs::write(&fixture.state, serde_json::to_vec(&stored).unwrap()).unwrap();
    fixture
        .call(
            "pullRequest.runAction",
            fixture.write(json!({"action":"merge","merge_method":"squash"})),
        )
        .await
        .unwrap();
    let queued: Value = serde_json::from_slice(&fs::read(&fixture.state).unwrap()).unwrap();
    assert_eq!(queued["values"]["queued"], "a".repeat(40));
    fixture
        .call(
            "pullRequest.runAction",
            fixture.write(json!({"action":"disable-auto-merge"})),
        )
        .await
        .unwrap();
    let panel = fixture
        .call(
            "pullRequest.get",
            json!({"target":fixture.target(1),"tab":"description"}),
        )
        .await
        .unwrap();
    assert_eq!(panel["permissions"]["auto_merge_enabled"], false);
}

#[tokio::test]
async fn target_changes_are_reversible_and_commit_diffs_are_scoped() {
    let fixture = ReviewFixture::new().await;
    for flag in [true, false] {
        fixture.call("pullRequest.setFilesViewed",
            fixture.write(json!({"files":[{"path":"src/parser.rs","viewed":flag},{"path":"src/lib.rs","viewed":!flag}]})),
        )
        .await
        .unwrap();
        let viewed = fixture
            .call("pullRequest.filesViewed", fixture.target(1))
            .await
            .unwrap();
        assert_eq!(
            viewed["files"][1]["state"],
            if flag { "unviewed" } else { "viewed" }
        );
        assert_eq!(
            viewed["files"][0]["state"],
            if flag { "viewed" } else { "unviewed" }
        );
        fixture
            .call(
                "pullRequest.setReaction",
                fixture.write(json!({"content":"eyes","reacted":flag})),
            )
            .await
            .unwrap();
        fixture
            .call(
                "pullRequest.requestReviewers",
                fixture.write(json!({"reviewers":["other","s1-test/team"],"requested":flag})),
            )
            .await
            .unwrap();
        fixture
            .call(
                "pullRequest.setLabels",
                fixture.write(json!({"labels":["bug"],"applied":flag})),
            )
            .await
            .unwrap();
        let panel = fixture
            .call(
                "pullRequest.get",
                json!({"target":fixture.target(1),"tab":"description"}),
            )
            .await
            .unwrap();
        assert_eq!(
            panel["permissions"]["labels"],
            if flag { json!(["bug"]) } else { json!([]) }
        );
        assert_eq!(
            panel["permissions"]["reviewers"],
            if flag {
                json!(["other", "s1-test/team"])
            } else {
                json!([])
            }
        );
        let activity = fixture
            .call("pullRequest.activity", json!({"target":fixture.target(1)}))
            .await
            .unwrap();
        assert_eq!(!activity["reactions"].as_array().unwrap().is_empty(), flag);
        let requests = activity["review_requests"].as_array().unwrap();
        for reviewer in ["other", "s1-test/team"] {
            assert!(requests.iter().any(|event| event["actor"] == "s1-test"
                && event["reviewer"] == reviewer
                && event["requested"] == flag
                && event["created_at"].is_string()));
        }
        assert!(requests.iter().any(|event| event["requested"] == true));
    }
    let files = fixture
        .call(
            "pullRequest.diff",
            json!({"target":fixture.target(1),"commit":"aaaaaaa"}),
        )
        .await
        .unwrap();
    assert_eq!(files["files"][0]["path"], "src/parser.rs");
    assert!(
        fixture
            .call(
                "pullRequest.diff",
                json!({"target":fixture.target(1),"commit":"eeeeeee"})
            )
            .await
            .is_err()
    );
}

#[tokio::test]
async fn closing_with_a_comment_protects_the_source_branch() {
    let fixture = ReviewFixture::new().await;
    fixture
        .call(
            "pullRequest.update",
            fixture.write(json!({"title":"Edited","body":""})),
        )
        .await
        .unwrap();
    fixture
        .call(
            "pullRequest.comment",
            fixture.write(json!({"body":"done","state":"closed"})),
        )
        .await
        .unwrap();
    fixture
        .call(
            "pullRequest.runAction",
            fixture.write(json!({"action":"delete-branch"})),
        )
        .await
        .unwrap();
    let stored: Value = serde_json::from_slice(&fs::read(&fixture.state).unwrap()).unwrap();
    assert_eq!(stored["values"]["pull"]["title"], "Edited");
    assert_eq!(
        stored["values"]["deleted"]["refUpdates"][0]["beforeOid"],
        "a".repeat(40)
    );
}

#[tokio::test]
async fn filter_candidates_search_the_repository_without_a_pull_request() {
    let fixture = ReviewFixture::new().await;
    let input = |kind: &str, query: &str| {
        json!({
            "project_id":fixture.project_id, "host":"github.com", "repository":"s1-test/demo", "kind":kind, "query":query
        })
    };
    let authors = fixture
        .call("filterCandidates", input("authors", "guest"))
        .await
        .unwrap();
    assert_eq!(authors["people"][0]["login"], "guest");
    assert_eq!(authors["labels"], json!([]));
    let labels = fixture
        .call("filterCandidates", input("labels", "bug"))
        .await
        .unwrap();
    assert_eq!(labels["labels"][0]["color"], "cc0000");
    assert_eq!(labels["people"], json!([]));
    let mut wrong = input("assignees", "");
    wrong["repository"] = json!("s1-test/other");
    assert!(fixture.call("filterCandidates", wrong).await.is_err());
}

#[tokio::test]
async fn issue_edits_are_scoped_to_issues_and_timeline_reads_reflect_the_state() {
    let fixture = ReviewFixture::new().await;
    for op in [
        "pullRequest.reviewerCandidates",
        "pullRequest.labelCandidates",
        "issue.candidates",
    ] {
        let n = if op.starts_with("issue.") { 2 } else { 1 };
        let answer = fixture
            .call(op, json!({"target":fixture.target(n)}))
            .await
            .unwrap();
        assert!(
            !answer["labels"].as_array().unwrap().is_empty()
                || !answer["people"].as_array().unwrap().is_empty()
        );
    }
    fixture
        .call(
            "issue.comment",
            json!({"target":fixture.target(2),"body":"posted"}),
        )
        .await
        .unwrap();
    fixture.call("issue.update",
        json!({"target":fixture.target(2),"title":"Retitled","labels":[],"assignees":["other"]}),
    )
    .await
    .unwrap();
    fixture
        .call(
            "issue.setState",
            json!({"target":fixture.target(2),"state":"Completed"}),
        )
        .await
        .unwrap();
    fixture
        .call(
            "issue.setReaction",
            json!({"target":fixture.target(2),"content":"heart","reacted":true}),
        )
        .await
        .unwrap();
    let issue = fixture.call("issue.get", fixture.target(2)).await.unwrap();
    assert_eq!(issue["title"], "Retitled");
    assert_eq!(issue["state"]["category"], "closed");
    assert_eq!(issue["assignees"], json!(["other"]));
    assert!(
        fixture
            .call(
                "issue.update",
                json!({"target":fixture.target(1),"body":"not an issue"})
            )
            .await
            .is_err()
    );
    let activity = fixture
        .call("issue.timeline", fixture.target(2))
        .await
        .unwrap();
    assert_eq!(activity["events"][0]["kind"], "closed");
    assert_eq!(activity["reactions"][0]["content"], "heart");
    fixture
        .call(
            "issue.setState",
            json!({"target":fixture.target(2),"state":"Open"}),
        )
        .await
        .unwrap();
    assert_eq!(
        fixture.call("issue.get", fixture.target(2)).await.unwrap()["state"]["category"],
        "open"
    );
    for (kind, n) in [("issue", 2), ("pullRequest", 1)] {
        assert_eq!(
            fixture
                .call(&format!("{kind}.linkedThreads"), fixture.target(n))
                .await
                .unwrap()["threads"],
            json!([])
        );
    }
}

impl ReviewFixture {
    async fn enable_guides(&self) {
        let settings = self
            .engine
            .handle(&Request {
                id: "enable".into(),
                op: "settings.update".into(),
                params: json!({"review_guides_enabled":true}),
            })
            .await
            .unwrap();
        assert_eq!(settings["review_guides_enabled"], true);
    }
}

#[tokio::test]
async fn review_guide_requires_opt_in_and_a_capable_agent() {
    let fixture = ReviewFixture::new().await;
    let generate = || fixture.call("pullRequest.generateReviewGuide", fixture.target(1));
    assert_eq!(
        generate().await.unwrap_err().params["reason"],
        "guides_disabled"
    );
    fixture.enable_guides().await;
    assert_eq!(
        generate().await.unwrap_err().params["reason"],
        "no_text_generator"
    );
}

#[tokio::test]
async fn review_guide_runs_in_background_and_reloads_the_pinned_excerpt() {
    let fixture = ReviewFixture::with_launcher(true).await;
    fixture.enable_guides().await;
    let read = || fixture.call("pullRequest.reviewGuide", fixture.target(1));
    assert!(read().await.unwrap()["guide"].is_null());
    let mut events = fixture.engine.hub().subscribe_env();
    let answer = fixture
        .call("pullRequest.generateReviewGuide", fixture.target(1))
        .await
        .unwrap();
    assert_eq!(answer["run"]["status"], "running");
    let started = events.recv().await.unwrap().event;
    assert_eq!(started["type"], "review_guide_changed");
    assert_eq!(started["run"], answer["run"]);
    let done = events.recv().await.unwrap().event;
    assert_eq!(done["run"]["status"], "ready");
    assert_eq!(done["run"]["target"], fixture.target(1));
    let loaded = read().await.unwrap();
    assert_eq!(loaded["guide"]["head_sha"], "a".repeat(40));
    assert_eq!(loaded["guide"]["agent_id"], "fake");
    let excerpt = &loaded["guide"]["stops"][0]["excerpts"][0];
    assert_eq!(excerpt["path"], "src/parser.rs");
    assert_eq!(excerpt["start"], 1);
    assert_eq!(excerpt["end"], 1);
    assert_eq!(excerpt["lines"], json!(["new"]));
    let snapshot = serde_json::to_value(fixture.engine.env_snapshot(0).await.unwrap()).unwrap();
    assert_eq!(snapshot["review_guide_runs"][0], done["run"]);
    let rewrite = fixture
        .call("pullRequest.generateReviewGuide", fixture.target(1))
        .await
        .unwrap();
    assert_eq!(rewrite["guide"], loaded["guide"]);
    assert_eq!(
        events.recv().await.unwrap().event["run"]["status"],
        "running"
    );
    assert_eq!(events.recv().await.unwrap().event["run"]["status"], "ready");
}

#[tokio::test]
async fn review_guide_joins_a_running_head_and_keeps_old_guides_after_a_push() {
    use s1_protocol::review_guide::{GuideRun, ReviewGuide};
    let fixture = ReviewFixture::with_launcher(true).await;
    fixture.enable_guides().await;
    let target = fixture.target(1);
    let run: GuideRun = serde_json::from_value(json!({
        "target":target, "head_sha":"a".repeat(40), "started_at":1, "status":"running"
    }))
    .unwrap();
    fixture.engine.review_guides.locked().push(run.clone());
    let joined = fixture
        .call("pullRequest.generateReviewGuide", target.clone())
        .await
        .unwrap();
    assert_eq!(joined["run"], json!(run));
    let guide = ReviewGuide {
        head_sha: run.head_sha,
        generated_at: 1,
        agent_id: "fake".into(),
        model_id: "fake-text".into(),
        stops: vec![],
    };
    fixture
        .engine
        .store()
        .save_review_guide(&run.target, &guide)
        .unwrap();
    let mut state: Value = serde_json::from_slice(&fs::read(&fixture.state).unwrap()).unwrap();
    state["values"]["pull"]["head"]["sha"] = json!("b".repeat(40));
    fs::write(&fixture.state, serde_json::to_vec(&state).unwrap()).unwrap();
    let current = fixture
        .call("pullRequest.reviewGuide", target.clone())
        .await
        .unwrap();
    assert_eq!(current["current_head_sha"], "b".repeat(40));
    assert_eq!(current["guide"], json!(guide));
    let mut events = fixture.engine.hub().subscribe_env();
    let next = fixture
        .call("pullRequest.generateReviewGuide", target)
        .await
        .unwrap();
    assert_eq!(next["run"]["head_sha"], "b".repeat(40));
    assert_eq!(
        events.recv().await.unwrap().event["run"]["status"],
        "running"
    );
    assert_eq!(events.recv().await.unwrap().event["run"]["status"], "ready");
}

#[tokio::test]
async fn activity_keeps_check_attempts_and_only_returns_history_on_the_first_page() {
    let fixture = ReviewFixture::new().await;
    let mut state: Value = serde_json::from_slice(&fs::read(&fixture.state).unwrap()).unwrap();
    state["values"]["review_events"] = (0..101)
        .map(|index| {
            json!({
                "id":format!("RR_{index}"),"__typename":"ReviewRequestedEvent",
                "createdAt":"2026-12-07T01:00:00Z","actor":null,"requestedReviewer":null
            })
        })
        .collect::<Vec<_>>()
        .into();
    state["values"]["check_runs"] = json!([
        {"id":"a","name":"build","status":"COMPLETED","conclusion":"FAILURE",
         "startedAt":"2026-12-07T01:00:00Z","completedAt":"2026-12-07T01:02:00Z"},
        {"id":"b","name":"build","status":"COMPLETED","conclusion":"SUCCESS",
         "startedAt":"2026-12-07T01:03:00Z","completedAt":"2026-12-07T01:04:00Z"},
        {"id":"c","name":"tests","status":"IN_PROGRESS","startedAt":"2026-12-07T01:03:00Z"}
    ]);
    fs::write(&fixture.state, serde_json::to_vec(&state).unwrap()).unwrap();
    let activity = fixture
        .call("pullRequest.activity", json!({"target":fixture.target(1)}))
        .await
        .unwrap();
    assert_eq!(activity["events_truncated"], true);
    assert_eq!(activity["review_requests"][0]["id"], "RR_1");
    assert_eq!(activity["review_requests"][99]["id"], "RR_100");
    let runs = &activity["check_runs"];
    assert_eq!(runs[0]["status"], "failure");
    assert_eq!(runs[1]["status"], "success");
    assert_eq!(runs[1]["head_sha"], activity["commits"][0]["sha"]);
    assert_eq!(runs[1]["suite_id"], "CS_1");
    assert_eq!(runs[1]["completed_at"], "2026-12-07T01:04:00Z");
    assert_eq!(runs[2]["status"], "pending");
    assert_eq!(runs[2]["started_at"], "2026-12-07T01:03:00Z");
    assert!(runs[2]["completed_at"].is_null());
    let next = fixture
        .call(
            "pullRequest.activity",
            json!({
                "target":fixture.target(1),"cursor":r#"conversation:{"comments":"next"}"#
            }),
        )
        .await
        .unwrap();
    assert!(next.get("check_runs").is_none());
    assert!(next.get("review_requests").is_none());
}

#[test]
fn rate_limited_reads_preserve_the_reset_time() {
    let error = Error::RateLimited {
        retry_at: 1_900_000_000_000,
    }
    .rpc("get");
    assert_eq!(error.params["retry_at"], 1_900_000_000_000_i64);
}

#[tokio::test]
async fn check_logs_require_a_matching_repository_and_reviewed_head() {
    let fixture = ReviewFixture::new().await;
    let mut params = fixture.write(json!({}));
    let logs = fixture
        .call("pullRequest.checkLogs", params.clone())
        .await
        .unwrap();
    assert!(logs["checks"].is_array());
    params["expected_head_sha"] = json!("b".repeat(40));
    let stale = fixture
        .call("pullRequest.checkLogs", params.clone())
        .await
        .unwrap_err();
    assert_eq!(stale.params["reason"], "head_changed");
    params["target"]["repository"] = json!("different/project");
    assert!(fixture.call("pullRequest.checkLogs", params).await.is_err());
}

#[tokio::test]
async fn global_stack_finds_branch_neighbors_without_a_linked_thread() {
    let fixture = ReviewFixture::new().await;
    let mut state: Value = serde_json::from_slice(&fs::read(&fixture.state).unwrap()).unwrap();
    state["values"]["pull"]["base"]["ref"] = json!("lab/clean");
    state["values"]["related_pulls"] = json!([
        {"number":7,"title":"Parent","url":"https://github.com/s1-test/demo/pull/7",
         "state":"OPEN","isDraft":false,"baseRefName":"main","headRefName":"lab/clean"},
        {"number":10,"title":"Child","url":"https://github.com/s1-test/demo/pull/10",
         "state":"OPEN","isDraft":false,"baseRefName":"fix/parser","headRefName":"lab/child"}
    ]);
    fs::write(&fixture.state, serde_json::to_vec(&state).unwrap()).unwrap();
    let mut target = fixture.target(1);
    target["head_branch"] = json!("fix/parser");
    target["base_branch"] = json!("lab/clean");
    let result = crate::rpc::dispatch::handle(
        &fixture.engine,
        &Request {
            id: "neighbors".into(),
            op: "pull_request.panel_stack".into(),
            params: target,
        },
    )
    .await
    .unwrap();
    assert_eq!(result["kind"], "derived");
    assert_eq!(result["base"], "main");
    assert_eq!(result["layers"][0]["number"], 7);
    assert_eq!(result["layers"][2]["number"], 10);
}

impl ReviewFixture {
    fn live_caller(&self) -> crate::mcp::Scope {
        use crate::store::NewThread;
        use s1_protocol::event::TurnTrigger;
        let thread = self
            .engine
            .store()
            .create_thread(
                NewThread {
                    project_id: self.project_id.clone(),
                    parent_thread_id: None,
                    title: "Guides".into(),
                    agent_id: "fake".into(),
                    model_id: None,
                    effort: None,
                    service_tier: None,
                    permission_mode: PermissionMode::FullAccess,
                    interaction_mode: Default::default(),
                    created_by: Default::default(),
                    creation_source: Default::default(),
                },
                s1_protocol::model::now_ms(),
            )
            .unwrap();
        self.engine
            .store()
            .start_turn(
                &thread.thread_id,
                &s1_protocol::ids::TurnId::new(),
                TurnTrigger::User,
                s1_protocol::model::now_ms(),
            )
            .unwrap();
        crate::mcp::Scope {
            thread_id: thread.thread_id,
            provider_session_id: "fixture".into(),
            agent_id: "fake".into(),
            subagent: false,
            role: crate::mcp::Role::Chat,
            capabilities: [crate::mcp::Capability::Orchestration].into(),
        }
    }

    async fn tool(&self, scope: &crate::mcp::Scope, tool: &str, args: Value) -> Value {
        use crate::mcp::tools;
        let context = tools::Context::new(&self.engine, scope);
        let name = tools::ToolName::parse(tool).unwrap();
        match tools::call(&context, name, args.as_object().unwrap().clone()).await {
            Ok(value) => value,
            Err(tools::CallError::Failed(error)) => json!({"message": error.message}),
            Err(other) => panic!("{other:?}"),
        }
    }
}

#[tokio::test]
async fn review_guide_tools_start_join_and_read_the_ui_guide() {
    use s1_protocol::review_guide::{GuideFailure, GuideRun, GuideStatus};
    let fixture = ReviewFixture::with_launcher(true).await;
    let scope = fixture.live_caller();
    let url = "https://github.com/s1-test/demo/pull/1";
    let write = json!({"pullRequests":[{"url":url}]});
    let off = fixture
        .tool(&scope, "write_pull_request_guides", write.clone())
        .await;
    assert_eq!(off["guides"][0]["outcome"], "failed", "{off}");
    let empty = fixture
        .tool(&scope, "read_pull_request_guide", json!({"url":url}))
        .await;
    assert_eq!(
        empty,
        json!({"host":"github.com","repository":"s1-test/demo","number":1,"url":url,
            "guide":null,"run":null,"currentHeadSha":"a".repeat(40),"stale":false})
    );

    fixture.enable_guides().await;
    let mut events = fixture.engine.hub().subscribe_env();
    let started = fixture
        .tool(&scope, "write_pull_request_guides", write.clone())
        .await;
    assert_eq!(
        started,
        json!({"guides":[{"host":"github.com","repository":"s1-test/demo","number":1,"url":url,
            "outcome":"started","detail":null}]})
    );
    assert_eq!(
        events.recv().await.unwrap().event["run"]["status"],
        "running"
    );
    assert_eq!(events.recv().await.unwrap().event["run"]["status"], "ready");
    let read = fixture
        .tool(
            &scope,
            "read_pull_request_guide",
            json!({"repository":"s1-test/demo","number":1}),
        )
        .await;
    assert_eq!(read["run"], Value::Null, "{read}");
    assert_eq!(read["stale"], false);
    let guide = &read["guide"];
    assert_eq!(guide["headSha"], "a".repeat(40));
    assert_eq!(guide["modelSelection"]["instanceId"], "fake");
    assert!(guide["modelSelection"]["model"].is_string());
    assert!(guide["generatedAt"].as_str().unwrap().ends_with('Z'));
    let excerpt = &guide["stops"][0]["excerpts"][0];
    assert_eq!(excerpt["path"], "src/parser.rs");
    assert_eq!(excerpt["side"], "new");
    assert!(excerpt.get("lines").is_none());
    assert!(guide["stops"][0].get("otherFiles").is_none());

    let target: s1_protocol::forge_list::ForgeListTarget =
        serde_json::from_value(fixture.target(1)).unwrap();
    let running = GuideRun {
        target: target.clone(),
        head_sha: "a".repeat(40),
        started_at: 1,
        status: GuideStatus::Running,
        failure: None,
        finished_at: None,
    };
    {
        let mut runs = fixture.engine.review_guides.locked();
        runs.clear();
        runs.push(running);
    }
    let joined = fixture
        .tool(&scope, "write_pull_request_guides", write.clone())
        .await;
    assert_eq!(joined["guides"][0]["outcome"], "running", "{joined}");
    let reading = fixture
        .tool(&scope, "read_pull_request_guide", json!({"url":url}))
        .await;
    assert_eq!(
        reading["run"],
        json!({"_tag":"Running","headSha":"a".repeat(40),"startedAt":"1970-01-01T00:00:00.001Z"})
    );
    {
        let mut runs = fixture.engine.review_guides.locked();
        runs[0].status = GuideStatus::Failed;
        runs[0].failure = Some(GuideFailure::Generation);
        runs[0].finished_at = Some(2);
    }
    let failed = fixture
        .tool(&scope, "read_pull_request_guide", json!({"url":url}))
        .await;
    assert_eq!(
        failed["run"],
        json!({"_tag":"Failed","headSha":"a".repeat(40),"failedAt":"1970-01-01T00:00:00.002Z",
            "detail":"The text generation model could not write the guide."})
    );

    let mut state: Value = serde_json::from_slice(&fs::read(&fixture.state).unwrap()).unwrap();
    state["values"]["pull"]["head"]["sha"] = json!("b".repeat(40));
    fs::write(&fixture.state, serde_json::to_vec(&state).unwrap()).unwrap();
    let moved = fixture
        .tool(&scope, "read_pull_request_guide", json!({"url":url}))
        .await;
    assert_eq!(moved["currentHeadSha"], "b".repeat(40));
    assert_eq!(moved["guide"]["headSha"], "a".repeat(40));
    assert_eq!(moved["stale"], true);
}
