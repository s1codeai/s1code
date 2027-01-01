use super::lead::captured;
use super::*;
use s1_protocol::model::Actor;
use s1_protocol::ops::{
    AttachmentUpload, AttachmentUploadParams, WorkspaceFileParams, WorkspaceFileRead,
    WorkstreamBriefWrite, WorkstreamContentsGet, WorkstreamFileAdd, WorkstreamFileEdit,
    WorkstreamMemoryEdit, WorkstreamMemoryRead,
};
use s1_protocol::workstream::folder::{
    BriefWriteParams, FileAddParams, FileEdit, FileEditParams, MemoryEdit, MemoryEditParams,
    MemoryFileParams, WorkstreamContents,
};

async fn edit_memory(h: &Harness, edit: MemoryEdit) -> Result<WorkstreamContents, ErrorCode> {
    let params = MemoryEditParams {
        thread_id: h.thread.thread_id.clone(),
        edit,
    };
    ask::<WorkstreamMemoryEdit>(&h.engine, &params).await
}

pub(super) async fn remember(h: &Harness, text: &str) -> Result<WorkstreamContents, ErrorCode> {
    edit_memory(h, MemoryEdit::Remember { text: text.into() }).await
}

impl Project {
    async fn contents(&self) -> WorkstreamContents {
        let project = ThreadRef {
            thread_id: self.id().clone(),
        };
        ask::<WorkstreamContentsGet>(&self.h.engine, &project)
            .await
            .unwrap()
    }

    async fn memory(&self, name: &str) -> String {
        let params = MemoryFileParams {
            thread_id: self.id().clone(),
            name: name.into(),
        };
        ask::<WorkstreamMemoryRead>(&self.h.engine, &params)
            .await
            .unwrap()
            .text
    }

    async fn edit_file(&self, edit: FileEdit) -> Result<WorkstreamContents, ErrorCode> {
        let params = FileEditParams {
            thread_id: self.id().clone(),
            edit,
        };
        ask::<WorkstreamFileEdit>(&self.h.engine, &params).await
    }

    pub(super) fn workspace(&self) -> std::path::PathBuf {
        let project = self.h.thread.project_id.clone();
        let project = self.h.engine.store().project(&project).unwrap();
        project.workspace_root.into()
    }
}

fn paths(contents: &WorkstreamContents) -> Vec<&str> {
    let files = contents.files.iter();
    files.map(|file| file.path.as_str()).collect()
}

#[tokio::test]
async fn memory_is_one_file_for_the_user_the_project_and_its_chats() {
    let p = Project::new(PermissionMode::FullAccess).await;
    remember(&p.h, "Ship on\nFridays").await.unwrap();
    let (_, chat) = p.send_out("review").await;
    let child = token_for(&p.h, &p.thread(&chat));
    let read = json!({ "action": "read" });
    let read = call(&p.h, &child, "project_memory", read).await;
    let index = read["memory"].as_str().unwrap();
    assert!(index.contains("- Ship on Fridays ("), "{index}");
    let saved = json!({
        "action": "save", "text": "The cold start test is flaky",
        "topic": "tests", "detail": "It needs ten runs."
    });
    call(&p.h, &child, "project_memory", saved).await;
    assert_eq!(p.memory("tests.md").await, "It needs ten runs.\n");

    let contents = p.contents().await;
    let names: Vec<_> = contents.memory.iter().map(|f| f.name.as_str()).collect();
    assert_eq!(names, ["MEMORY.md", "tests.md"]);
    assert_eq!(contents.memory[0].lines, 2);
    let [theirs, mine] = &contents.changes[..] else {
        panic!("{contents:?}");
    };
    assert_eq!(mine.source.author, Actor::User);
    assert_eq!(theirs.source.thread_id.as_ref(), Some(&chat));

    let left = edit_memory(&p.h, MemoryEdit::Undo { id: theirs.id })
        .await
        .unwrap();
    assert_eq!(left.changes.len(), 1);
    let index = p.memory("MEMORY.md").await;
    assert!(index.contains("Fridays") && !index.contains("flaky"));
    let again = edit_memory(&p.h, MemoryEdit::Undo { id: theirs.id }).await;
    assert_eq!(again.unwrap_err(), ErrorCode::NotFound);

    let stale = MemoryEdit::Write {
        name: "MEMORY.md".into(),
        before: "older".into(),
        text: "newer".into(),
    };
    let stale = edit_memory(&p.h, stale).await;
    assert_eq!(stale.unwrap_err(), ErrorCode::WorkstreamRefused);
    let long = remember(&p.h, &"x".repeat(401)).await;
    assert_eq!(long.unwrap_err(), ErrorCode::WorkstreamRefused);

    for (thread, brief, memory) in [
        (p.thread(p.id()), true, true),
        (p.thread(&chat), false, true),
        (sibling(&p.h), false, false),
    ] {
        let listed = rpc(&p.h, &token_for(&p.h, &thread), "tools/list", json!({})).await;
        let listed = listed.to_string();
        assert_eq!(listed.contains("project_brief"), brief, "{}", thread.title);
        assert_eq!(
            listed.contains("project_memory"),
            memory,
            "{}",
            thread.title
        );
    }
}

#[tokio::test]
async fn an_agent_corrects_and_forgets_lines_by_their_words() {
    let p = Project::new(PermissionMode::FullAccess).await;
    let run = async |args: Value| call(&p.h, &p.token, "project_memory", args).await;
    for text in ["Ship on Fridays", "Ship from main"] {
        run(json!({ "action": "save", "text": text })).await;
    }
    let vague = run(json!({ "action": "replace", "old": "Ship", "text": "x" })).await;
    assert!(vague.to_string().contains("More than one"), "{vague}");
    run(json!({ "action": "replace", "old": "Fridays", "text": "Ship on Mondays" })).await;
    run(json!({ "action": "forget", "text": "from main" })).await;
    let index = p.memory("MEMORY.md").await;
    assert!(index.contains("Mondays") && !index.contains("main"));

    let mut saved = 0;
    let refused = loop {
        let text = format!("{saved:03}{}", "x".repeat(380));
        let reply = run(json!({ "action": "save", "text": text })).await;
        if reply["message"] != "Saved. The user sees it." {
            break reply;
        }
        saved += 1;
        assert!(saved < 60);
    };
    assert!(refused.to_string().contains("full"), "{refused}");
}

#[tokio::test]
async fn files_are_shared_moved_pinned_and_deleted_with_the_project() {
    let p = Project::new(PermissionMode::FullAccess).await;
    let source = p.workspace().join("timings.md");
    for text in ["first", "second"] {
        std::fs::write(&source, text).unwrap();
        let save = json!({ "action": "save", "path": source, "to": "reports/timings.md" });
        let saved = call(&p.h, &p.token, "project_files", save).await;
        assert_eq!(saved["saved"], "reports/timings.md", "{saved}");
    }
    let page = json!({ "action": "save", "html": "<p>Slower</p>", "to": "Launch report" });
    let saved = call(&p.h, &p.token, "project_files", page).await;
    assert_eq!(saved["saved"], "Launch report.html", "{saved}");

    let upload = AttachmentUploadParams {
        name: "spec.txt".into(),
        mime_type: "text/plain".into(),
        data_base64: "aGVsbG8=".into(),
    };
    let attachment = ask::<AttachmentUpload>(&p.h.engine, &upload).await.unwrap();
    let addition = FileAddParams {
        thread_id: p.id().clone(),
        attachment,
        folder: Some("reports".into()),
    };
    let contents = ask::<WorkstreamFileAdd>(&p.h.engine, &addition)
        .await
        .unwrap();
    let again = ask::<WorkstreamFileAdd>(&p.h.engine, &addition).await;
    assert_eq!(again.unwrap_err(), ErrorCode::AttachmentRejected);
    let mut names = paths(&contents);
    names.sort_unstable();
    assert_eq!(
        names,
        [
            "Launch report.html",
            "reports",
            "reports/spec.txt",
            "reports/timings.md"
        ]
    );
    let timings = contents
        .files
        .iter()
        .find(|file| file.path == "reports/timings.md")
        .unwrap();
    assert_eq!(timings.source.as_ref().unwrap().author, Actor::Agent);
    let read = async |path: &str| {
        let params = WorkspaceFileParams {
            thread_id: p.id().clone(),
            path: path.into(),
        };
        ask::<WorkspaceFileRead>(&p.h.engine, &params).await
    };
    let text = format!("{:?}", read(&timings.file).await.unwrap());
    assert!(text.contains("second"), "{text}");

    let pin = FileEdit::Pin {
        path: "reports/timings.md".into(),
        pinned: true,
    };
    p.edit_file(pin).await.unwrap();
    let moved = FileEdit::Move {
        path: "reports".into(),
        to: "2026/december".into(),
    };
    let contents = p.edit_file(moved).await.unwrap();
    let kept = contents
        .files
        .iter()
        .find(|file| file.path == "2026/december/timings.md")
        .unwrap();
    assert!(kept.pinned && kept.source.is_some());
    for outside in ["../AGENTS.md", "2026/../../memory/MEMORY.md"] {
        let path = outside.to_owned();
        let refused = p.edit_file(FileEdit::Remove { path }).await;
        assert_eq!(refused.unwrap_err(), ErrorCode::WorkstreamRefused);
    }
    let removed = FileEdit::Remove {
        path: "2026".into(),
    };
    let left = p.edit_file(removed).await.unwrap();
    assert_eq!(paths(&left), ["Launch report.html"]);

    let folder = p.home.path().join("workstreams").join(p.id().as_str());
    assert!(folder.is_dir());
    let gone = ThreadRef {
        thread_id: p.id().clone(),
    };
    ask::<ThreadDelete>(&p.h.engine, &gone).await.unwrap();
    assert!(!folder.exists());
}

#[tokio::test]
async fn a_saved_file_is_one_card_that_outlives_a_new_name() {
    let p = Project::new(PermissionMode::FullAccess).await;
    let files = async |args: Value| call(&p.h, &p.token, "project_files", args).await;
    let save = async |html: &str| {
        let page = json!({ "action": "save", "html": html, "to": "Cold start.html" });
        files(page).await
    };
    for html in ["<p>1.9 s</p>", "<p>0.8 s</p>"] {
        let saved = save(html).await;
        let message = saved["message"].as_str().unwrap();
        assert!(message.contains("card in this chat"), "{saved}");
    }
    let post = json!({ "action": "post", "title": "Twice as fast", "files": ["Cold start.html"] });
    call(&p.h, &p.token, "project_post", post).await;
    p.edit_file(FileEdit::Move {
        path: "Cold start.html".into(),
        to: "reports/Start.html".into(),
    })
    .await
    .unwrap();
    files(json!({ "action": "show", "path": "reports/Start.html" })).await;

    let contents = p.contents().await;
    let kept = contents.files.iter().find(|file| !file.folder).unwrap();
    assert_eq!(kept.path, "reports/Start.html");
    let cards: Vec<_> =
        p.h.engine
            .store()
            .timeline(p.id())
            .unwrap()
            .into_iter()
            .filter_map(|item| match item.body {
                ItemBody::ProjectFile { file_id, path } => Some((Some(file_id), path)),
                _ => None,
            })
            .collect();
    assert_eq!(
        cards,
        ["Cold start.html", "Cold start.html", "reports/Start.html"]
            .map(|path| (kept.id.clone(), path.to_owned()))
    );
    let feed = p.feed().await;
    let attached = &feed.posts[0].files[0];
    assert_eq!(attached.path, "reports/Start.html");
    assert!(!attached.missing);

    let twice = json!({ "action": "save", "path": "/tmp/a", "html": "<p>", "to": "a" });
    assert_eq!(files(twice).await["code"], "invalid_request");
    let gone = files(json!({ "action": "show", "path": "Cold start.html" })).await;
    assert!(gone["saved"].is_null(), "{gone}");
}

#[tokio::test]
async fn limited_chats_cannot_copy_files_from_outside_their_workspace() {
    let p = Project::new(PermissionMode::AutoAcceptEdits).await;
    let outside = tempfile::tempdir().unwrap();
    let secret = outside.path().join("id_rsa");
    std::fs::write(&secret, "key").unwrap();
    for (tool, args) in [
        ("project_files", json!({ "action": "save", "path": secret })),
        (
            "project_post",
            json!({ "action": "post", "title": "Look", "files": [secret] }),
        ),
    ] {
        let refused = call(&p.h, &p.token, tool, args).await;
        assert_eq!(refused["code"], "capability_denied", "{refused}");
    }
    assert!(p.contents().await.files.is_empty());
}

#[tokio::test]
async fn each_role_keeps_to_its_own_tools() {
    let p = Project::new(PermissionMode::FullAccess).await;
    let (_, chat) = p.send_out("review").await;
    let child = token_for(&p.h, &p.thread(&chat));
    let listed = async |token: &str| {
        let listed = rpc(&p.h, token, "tools/list", json!({})).await;
        listed["result"]["tools"].to_string()
    };
    for (token, tool) in [
        (&p.token, "s1_thread_launch"),
        (&p.token, "s1_thread_wait"),
        (&p.token, "s1_worktree_handoff"),
        (&p.token, "s1_workspace_delete"),
        (&p.token, "send_to_user"),
        (&p.token, "html_render"),
        (&child, "html_render"),
        (&child, "delegate_task"),
        (&child, "task_status"),
        (&child, "create_threads"),
        (&child, "project_brief"),
    ] {
        let named = format!("\"name\":\"{tool}\"");
        assert!(!listed(token).await.contains(&named), "{tool}");
        let refused = call(&p.h, token, tool, json!({})).await;
        assert_eq!(refused["code"], "capability_denied", "{tool}: {refused}");
    }
    let proxied = json!({ "name": "delegate_task", "arguments": { "task": "More" } });
    let refused = call(&p.h, &child, "tool_call", proxied).await;
    assert_eq!(refused["code"], "capability_denied", "{refused}");
    let plain = sibling(&p.h);
    let plain = token_for(&p.h, &plain);
    let refused = call(&p.h, &plain, "project_ask", json!({ "title": "Now?" })).await;
    assert_eq!(refused["code"], "capability_denied", "{refused}");
}

#[tokio::test]
async fn a_project_finds_its_own_chats_first() {
    let p = Project::new(PermissionMode::FullAccess).await;
    let (_, chat) = p.send_out("review").await;
    let other = sibling(&p.h);
    let found = |result: &Value, key: &str| -> Vec<String> {
        let found = result[key].as_array().unwrap().iter();
        found
            .map(|thread| thread["threadId"].as_str().unwrap().to_owned())
            .collect()
    };
    let child = token_for(&p.h, &p.thread(&chat));
    for token in [&p.token, &child] {
        let mut own = found(
            &call(&p.h, token, "s1_thread_list", json!({})).await,
            "threads",
        );
        own.sort();
        let mut expected = [p.id().to_string(), chat.to_string()];
        expected.sort();
        assert_eq!(own, expected);
    }
    let all = json!({ "allProjects": true });
    let all = found(
        &call(&p.h, &p.token, "s1_thread_list", all).await,
        "threads",
    );
    for id in [&chat, &other.thread_id] {
        assert!(all.contains(&id.to_string()), "{all:?}");
    }
    let title = p.thread(&chat).title;
    let query = json!({ "query": title });
    let hits = call(&p.h, &p.token, "s1_thread_search", query.clone()).await;
    assert_eq!(found(&hits, "matches"), [chat.to_string()], "{hits}");
    let plain = token_for(&p.h, &other);
    let hits = call(&p.h, &plain, "s1_thread_search", query).await;
    assert!(
        !found(&hits, "matches").contains(&chat.to_string()),
        "{hits}"
    );
}

#[tokio::test]
async fn a_project_cannot_put_itself_away() {
    let p = Project::new(PermissionMode::FullAccess).await;
    for action in ["archive", "mark_done"] {
        let args = json!({ "action": action });
        let refused = call(&p.h, &p.token, "s1_thread_organize", args).await;
        assert!(refused.to_string().contains("threadId"), "{refused}");
        let named = json!({ "action": action, "threadId": p.id() });
        let refused = call(&p.h, &p.token, "s1_thread_organize", named).await;
        assert!(refused.to_string().contains("Only the user"), "{refused}");
    }
    assert!(!p.thread(p.id()).organization.is_done());
    assert!(!p.thread(p.id()).archived);
}

#[tokio::test]
async fn instructions_belong_to_the_user_and_the_project() {
    let p = Project::new(PermissionMode::FullAccess).await;
    let mine = BriefWriteParams {
        thread_id: p.id().clone(),
        text: "Always measure".into(),
    };
    let contents = ask::<WorkstreamBriefWrite>(&p.h.engine, &mine)
        .await
        .unwrap();
    assert_eq!(contents.brief, "Always measure");
    let (_, chat) = p.send_out("review").await;
    let text = json!({ "text": "Never measure" });
    let child = token_for(&p.h, &p.thread(&chat));
    let refused = call(&p.h, &child, "project_brief", text.clone()).await;
    assert_eq!(refused["code"], "capability_denied", "{refused}");
    assert_eq!(p.contents().await.brief, "Always measure");
    call(&p.h, &p.token, "project_brief", text).await;
    assert_eq!(p.contents().await.brief, "Never measure");
}

#[tokio::test]
async fn agents_start_with_the_memory_and_hear_about_later_changes_once() {
    let (mut h, mut started) = captured().await;
    let home = with_project_home(&h);
    let plain = h.thread.clone();
    h.thread = create(&h, PermissionMode::Auto, "one").await.unwrap();
    let id = h.thread.thread_id.clone();
    let folder = canonicalize(home.path())
        .unwrap()
        .join("workstreams")
        .join(id.as_str());
    std::fs::write(folder.join("AGENTS.md"), "Be brief").unwrap();
    std::fs::write(folder.join("files/Launch timings.md"), "250 ms").unwrap();
    remember(&h, "Ship on Fridays").await.unwrap();
    let send = async |thread: &ThreadId, text: &str| {
        ask::<MessageSend>(&h.engine, &message(thread, text))
            .await
            .unwrap();
    };
    send(&id, "Look after launch speed").await;
    let mut session = started.recv().await.unwrap();
    for part in [
        "You lead a Project",
        "How you talk",
        "Be brief",
        "- Ship on Fridays (",
        "Launch timings.md",
    ] {
        assert!(session.instructions.contains(part), "{part}");
    }
    assert!(
        !session
            .instructions
            .contains("Subagents: use your native tool")
    );
    assert!(session.leads && session.instructions_change);
    assert_eq!(session.extra_roots, [folder]);
    let first = session.turn().await;
    assert!(
        first.starts_with("[s1code, not the user]\nNow: "),
        "{first}"
    );
    assert!(first.ends_with(".\n\nLook after launch speed"), "{first}");
    assert!(!first.contains("last wrote"), "{first}");
    until_run_ended(&h, &id).await;

    remember(&h, "Ship from main").await.unwrap();
    send(&id, "Go on").await;
    let told = session.turn().await;
    assert!(told.contains("- Memory: Ship from main"), "{told}");
    assert!(told.ends_with("Go on"));
    until_run_ended(&h, &id).await;
    send(&id, "And then?").await;
    let told = session.turn().await;
    assert!(!told.contains("Changed since"), "{told}");

    send(&plain.thread_id, "Hello").await;
    let ordinary = started.recv().await.unwrap();
    assert!(!ordinary.instructions.contains("Project memory"));
    assert!(
        ordinary
            .instructions
            .contains("Subagents: use your native tool")
    );
    assert!(!ordinary.leads && !ordinary.instructions_change);
    assert!(ordinary.extra_roots.is_empty());
}
