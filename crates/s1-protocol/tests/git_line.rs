use s1_protocol::event::{EnvEvent, ThreadEvent};
use s1_protocol::git_action::{GitRunStackedActionResult, GitStackedAction};
use s1_protocol::ops::{
    EnvSnapshot, GitRunStackedAction, ProjectCloneCancel, ProjectCloneRetry, ProjectCloneStart,
    ProjectCreateNew, ProjectUpdateParams, SourceControlLookupRepository,
    SourceControlPublishPreviewGet, SourceControlPublishRepository, VcsInit,
};
use s1_protocol::project_clone::{ProjectCloneSnapshot, ProjectCloneStartResult};
use s1_protocol::settings::{Settings, SettingsUpdateParams, WorktreeSubmodules};
use s1_protocol::source_control::SourceControlPublishRepositoryResult;
use s1_protocol::{Op, Request};
use serde::{Serialize, de::DeserializeOwned};
use serde_json::{Value, json};

fn round_trip<T: Serialize + DeserializeOwned>(json: Value) -> T {
    let decoded = T::deserialize(&json).unwrap();
    assert_eq!(serde_json::to_value(&decoded).unwrap(), json);
    decoded
}

fn operation<O: Op>(name: &str, params: Value) {
    let body = round_trip::<O::Params>(params.clone());
    let request = Request::new::<O>("req_1", &body).unwrap();
    assert_eq!(request.op, name);
    assert_eq!(request.params, params);
}

fn stacked_result() -> Value {
    json!({
        "action": "commit_push",
        "branch": {"status": "created", "name": "topic"},
        "commit": {"status": "created", "commitSha": "abc123", "subject": "Update tests"},
        "push": {"status": "pushed", "branch": "topic", "setUpstream": true}
    })
}

#[test]
fn stacked_actions_preserve_step_status_and_reserved_actions() {
    operation::<GitRunStackedAction>(
        "git.runStackedAction",
        json!({
            "actionId": "action-1", "cwd": "/repo", "action": "commit_push",
            "expectedBranch": "main", "featureBranch": true, "filePaths": ["README.md"],
            "commitMessage": "Update tests", "threadId": "thr_1", "projectId": "prj_1"
        }),
    );
    round_trip::<GitRunStackedActionResult>(stacked_result());
    round_trip::<GitRunStackedActionResult>(json!({
        "action": "commit_push",
        "branch": {"status": "skipped_not_requested"},
        "commit": {"status": "skipped_no_changes"},
        "push": {"status": "skipped_up_to_date", "branch": "topic", "upstreamBranch": "upstream/topic"}
    }));
    assert_eq!(
        round_trip::<GitStackedAction>(json!("create_pr")),
        GitStackedAction::CreatePr
    );
    assert_eq!(
        round_trip::<GitStackedAction>(json!("commit_push_pr")),
        GitStackedAction::CommitPushPr
    );
    operation::<VcsInit>("vcs.init", json!({"cwd": "/repo"}));
}

#[test]
fn thread_git_progress_round_trips_each_payload() {
    for event in [
        json!({"kind": "action_started", "phases": ["branch", "commit", "push"]}),
        json!({"kind": "phase_started", "phase": "commit", "label": "generating_commit_message"}),
        json!({"kind": "hook_started", "hookName": "pre-commit"}),
        json!({"kind": "hook_output", "hookName": null, "stream": "stderr", "text": "checking"}),
        json!({"kind": "hook_finished", "hookName": "pre-commit", "exitCode": null, "durationMs": 14}),
        json!({"kind": "action_finished", "result": stacked_result()}),
        json!({
            "kind": "action_failed", "phase": "push", "createdBranch": "topic",
            "error": {"code": "checkout_busy"}
        }),
    ] {
        let mut payload = json!({"actionId": "action-1", "cwd": "/repo", "action": "commit_push"});
        payload
            .as_object_mut()
            .unwrap()
            .extend(event.as_object().unwrap().clone());
        let decoded =
            round_trip::<ThreadEvent>(json!({"type": "git_action_progress", "progress": payload}));
        assert_eq!(decoded.event_type(), "git_action_progress");
    }
}

#[test]
fn stacked_actions_round_trip_push_confirmation() {
    operation::<GitRunStackedAction>(
        "git.runStackedAction",
        json!({
            "actionId": "action-1", "cwd": "/repo", "action": "push",
            "confirmDefault": true, "confirmDestination": "origin:refs/heads/release"
        }),
    );
}

#[test]
fn clone_operations_and_env_clone_snapshots_round_trip() {
    operation::<ProjectCloneStart>(
        "projectClone.start",
        json!({
            "projectId": "prj_1", "title": "Example", "createdAt": 100,
            "remoteUrl": "file:///repo.git", "destinationPath": "/repo", "protocol": "auto"
        }),
    );
    operation::<ProjectCloneCancel>("projectClone.cancel", json!({"projectId": "prj_1"}));
    operation::<ProjectCloneRetry>("projectClone.retry", json!({"projectId": "prj_1"}));
    operation::<ProjectCreateNew>("projects.createNew", json!({"name": "Example"}));
    round_trip::<ProjectCloneStartResult>(
        json!({"projectId": "prj_1", "cwd": "/repo", "remoteUrl": "file:///repo.git"}),
    );

    let mut snapshot = json!({
        "projectId": "prj_1", "remoteUrl": "file:///repo.git", "destinationPath": "/repo",
        "phase": "running", "stage": "receiving", "percent": 42, "detail": "Receiving objects",
        "error": null, "startedAt": 100, "endedAt": null, "sequence": 4
    });
    assert_eq!(
        round_trip::<ProjectCloneSnapshot>(snapshot.clone()).stalled,
        None
    );
    snapshot["stalled"] = json!(true);
    round_trip::<EnvEvent>(json!({"type": "project_clones_changed", "clones": [snapshot.clone()]}));
    let mut env = json!({
        "env_seq": 5, "projects": [], "threads": [], "permissions": [], "agents": [],
        "settings": {"defaults": {}, "maintenance": {}},
        "worktree_cleanup": null, "host_pressure": {"memory": "none", "cpu": "none", "io": "none", "disk": "none"}
    });
    assert!(
        round_trip::<EnvSnapshot>(env.clone())
            .project_clones
            .is_empty()
    );
    env["project_clones"] = json!([snapshot]);
    assert_eq!(
        round_trip::<EnvSnapshot>(env).project_clones[0].stalled,
        Some(true)
    );
}

#[test]
fn repository_operations_match_the_source_control_contract() {
    operation::<SourceControlLookupRepository>(
        "sourceControl.lookupRepository",
        json!({
            "repository": "owner/repo", "provider": "github"
        }),
    );
    operation::<SourceControlPublishPreviewGet>(
        "sourceControl.publishPreview",
        json!({ "repository": "owner/repo" }),
    );
    operation::<SourceControlPublishRepository>(
        "sourceControl.publishRepository",
        json!({
            "cwd": "/repo", "provider": "github", "repository": "owner/repo", "visibility": "private",
            "remoteName": "origin", "protocol": "auto"
        }),
    );
    round_trip::<SourceControlPublishRepositoryResult>(json!({
        "repository": {"provider": "github", "nameWithOwner": "owner/repo", "url": "https://github.com/owner/repo", "sshUrl": "git@github.com:owner/repo.git"},
        "remoteName": "origin", "remoteUrl": "git@github.com:owner/repo.git", "branch": "main", "status": "remote_added"
    }));
}

#[test]
fn git_settings_are_additive_and_nullable_updates_distinguish_clear_from_omit() {
    let defaults = round_trip::<Settings>(json!({"defaults": {}, "maintenance": {}}));
    assert_eq!(defaults.worktree_submodules, WorktreeSubmodules::Recursive);
    let settings = json!({
        "defaults": {}, "maintenance": {},
        "source_control_writing_style": {"mode": "custom", "custom_instructions": "Use short subjects"},
        "source_control_writer_model_selection": {"agent_id": "codex", "model_id": "writer", "effort": "low"},
        "text_generation_model_selection": {"agent_id": "claude", "model_id": "haiku"},
        "add_project_base_directory": "/repos", "ghq_clone_layout": true,
        "worktree_submodules": "top-level"
    });
    assert_eq!(
        round_trip::<Settings>(settings).worktree_submodules,
        WorktreeSubmodules::TopLevel
    );
    assert!(serde_json::from_value::<Settings>(json!({"worktree_submodules": "unknown"})).is_err());
    assert_eq!(
        round_trip::<SettingsUpdateParams>(json!({})).source_control_writer_model_selection,
        None
    );
    assert_eq!(
        round_trip::<SettingsUpdateParams>(json!({"source_control_writer_model_selection": null}))
            .source_control_writer_model_selection,
        Some(None)
    );
    assert_eq!(
        round_trip::<SettingsUpdateParams>(json!({})).text_generation_model_selection,
        None
    );
    assert_eq!(
        round_trip::<SettingsUpdateParams>(json!({"text_generation_model_selection": null}))
            .text_generation_model_selection,
        Some(None)
    );
    round_trip::<SettingsUpdateParams>(json!({
        "source_control_writing_style": {"custom_instructions": "Use short subjects"},
        "text_generation_model_selection": {"agent_id": "claude", "model_id": "haiku"}
    }));
    assert_eq!(
        round_trip::<ProjectUpdateParams>(json!({"project_id": "prj_1"}))
            .worktree_sparse_patterns_path,
        None
    );
    assert_eq!(
        round_trip::<ProjectUpdateParams>(
            json!({"project_id": "prj_1", "worktree_sparse_patterns_path": null})
        )
        .worktree_sparse_patterns_path,
        Some(None)
    );
    assert_eq!(
        round_trip::<ProjectUpdateParams>(
            json!({"project_id": "prj_1", "worktree_sparse_patterns_path": ".s1/sparse"})
        )
        .worktree_sparse_patterns_path,
        Some(Some(".s1/sparse".into()))
    );
}
