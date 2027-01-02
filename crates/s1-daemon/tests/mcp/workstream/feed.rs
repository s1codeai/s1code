use s1_protocol::asset::{AssetPurpose, AssetSubject, AssetUrlParams};
use s1_protocol::event::StopReason;
use s1_protocol::ops::{
    AssetCover, WorkstreamChat, WorkstreamFeedGet, WorkstreamFeedSeen, WorkstreamPostEdit,
    WorkstreamRoutineEdit, WorkstreamRoutinesGet,
};
use s1_protocol::workstream::WorkstreamChatParams;
use s1_protocol::workstream::card::Topic;
use s1_protocol::workstream::feed::{
    FEED_PAGE, FeedParams, FeedSeenParams, NeedKind, PostEdit, PostEditParams, PostKind,
    WorkstreamFeed,
};
use s1_protocol::workstream::routine::{
    RoutineEdit, RoutineEditParams, RoutinePatch, RoutineRunStatus, RoutineSchedule,
    WorkstreamRoutine, WorkstreamRoutines,
};

use super::*;

const DAY_MS: i64 = 24 * 60 * 60 * 1_000;

impl Project {
    pub(super) async fn feed(&self) -> WorkstreamFeed {
        let params = FeedParams {
            thread_id: self.id().clone(),
            limit: FEED_PAGE,
        };
        ask::<WorkstreamFeedGet>(&self.h.engine, &params)
            .await
            .unwrap()
    }

    async fn until_feed(&self, reached: impl Fn(&WorkstreamFeed) -> bool) -> WorkstreamFeed {
        let mut events = self.h.engine.hub().subscribe_env();
        tokio::time::timeout(EVENT_WAIT, async {
            loop {
                let feed = self.feed().await;
                if reached(&feed) {
                    return feed;
                }
                events.recv().await.unwrap();
            }
        })
        .await
        .expect("the feed never reached the condition")
    }

    async fn edit_post(&self, id: &str, edit: PostEdit) -> Result<WorkstreamFeed, ErrorCode> {
        let params = PostEditParams {
            thread_id: self.id().clone(),
            post_id: id.into(),
            edit,
            limit: FEED_PAGE,
        };
        ask::<WorkstreamPostEdit>(&self.h.engine, &params).await
    }

    async fn chat(&self, text: &str) -> ThreadSummary {
        let params = WorkstreamChatParams {
            command_id: ClientMsgId::new(),
            thread_id: self.id().clone(),
            text: text.into(),
        };
        ask::<WorkstreamChat>(&self.h.engine, &params)
            .await
            .unwrap()
    }

    async fn use_models(&self, chats: &str, fallback: Option<&str>) {
        let model = |id: &str| ModelSelection {
            agent_id: "fake".into(),
            model_id: id.into(),
            ..Default::default()
        };
        self.change(WorkstreamChange::ChildModel(Some(model(chats))))
            .await
            .unwrap();
        self.change(WorkstreamChange::FallbackModel(fallback.map(model)))
            .await
            .unwrap();
    }

    async fn until_routine(
        &self,
        reached: impl Fn(&WorkstreamRoutine) -> bool,
    ) -> WorkstreamRoutine {
        let mut events = self.h.engine.hub().subscribe_env();
        let project = ThreadRef {
            thread_id: self.id().clone(),
        };
        tokio::time::timeout(EVENT_WAIT, async {
            loop {
                let shown = ask::<WorkstreamRoutinesGet>(&self.h.engine, &project)
                    .await
                    .unwrap();
                if let Some(routine) = shown.routines.into_iter().find(&reached) {
                    return routine;
                }
                events.recv().await.unwrap();
            }
        })
        .await
        .expect("no routine reached the condition")
    }

    async fn edit_routine(&self, edit: RoutineEdit) -> Result<WorkstreamRoutines, ErrorCode> {
        let params = RoutineEditParams {
            thread_id: self.id().clone(),
            edit,
        };
        ask::<WorkstreamRoutineEdit>(&self.h.engine, &params).await
    }
}

#[tokio::test]
async fn updates_of_one_chat_become_one_post_until_someone_replies() {
    let p = Project::new(PermissionMode::FullAccess).await;
    let (_, chat) = p.send_out("review").await;
    let token = token_for(&p.h, &p.thread(&chat));
    let post = async |title: &str| {
        let args = json!({ "action": "post", "title": title });
        let posted = call(&p.h, &token, "project_post", args).await;
        posted["id"].as_str().unwrap().to_owned()
    };
    let first = post("The installer is 2 MB smaller.").await;
    let same = post("The installer is 4 MB smaller").await;
    assert_eq!(first, same);
    let feed = p.feed().await;
    assert_eq!(feed.posts.len(), 1);
    assert_eq!(feed.posts[0].title, "The installer is 4 MB smaller");
    assert_eq!(p.thread(p.id()).workstream.unwrap().unread, 1);
    let seen = FeedSeenParams {
        thread_id: p.id().clone(),
        at: feed.posts[0].at,
    };
    ask::<WorkstreamFeedSeen>(&p.h.engine, &seen).await.unwrap();
    assert_eq!(p.thread(p.id()).workstream.unwrap().unread, 0);

    let reply = PostEdit::Reply {
        text: "Which files?".into(),
    };
    let feed = p.edit_post(&first, reply).await.unwrap();
    assert!(!feed.posts[0].answered);
    assert_ne!(post("The installer is 5 MB smaller").await, first);

    let long = json!({ "action": "post", "title": "x".repeat(121) });
    let long = call(&p.h, &token, "project_post", long).await;
    assert!(long.to_string().contains("120"), "{long}");
    let other = json!({ "action": "remove", "id": first });
    let (_, second) = p.send_out("review").await;
    let stranger = token_for(&p.h, &p.thread(&second));
    let refused = call(&p.h, &stranger, "project_post", other).await;
    assert_eq!(p.feed().await.posts.len(), 2, "{refused}");
}

#[tokio::test]
async fn a_pull_request_has_one_post_however_its_link_arrives() {
    let p = Project::new(PermissionMode::FullAccess).await;
    let url = "https://github.com/example/repo/pull/7";
    let send = async |args: Value| call(&p.h, &p.token, "project_post", args).await;
    let id = |sent: &Value| sent["id"].as_str().unwrap().to_owned();
    let titles = async || -> Vec<String> {
        let posts = p.feed().await.posts.into_iter();
        posts.map(|post| post.title).collect()
    };
    let first =
        send(json!({ "action": "post", "title": "Settings are read once", "pullRequest": url }))
            .await;
    let first = id(&first);
    let second = send(json!({ "action": "post", "title": "The start takes half as long", "body": "Measured ten times" })).await;
    let second = id(&second);
    assert_ne!(first, second);
    let linked =
        send(json!({ "action": "edit", "id": second, "pullRequest": format!("{url}/files") }))
            .await;
    assert_eq!(id(&linked), first, "{linked}");
    let feed = p.feed().await;
    let [post] = &feed.posts[..] else {
        panic!("one post, got {:?}", feed.posts);
    };
    assert_eq!(post.post_id.as_str(), first);
    assert_eq!(post.title, "The start takes half as long");
    assert_eq!(post.body.as_deref(), Some("Measured ten times"));
    assert_eq!(post.pull_request.as_deref(), Some(url));

    let page = json!({ "type": "page", "url": url, "title": "Read the settings once" });
    let again =
        send(json!({ "action": "post", "title": "The settings change is ready", "card": page }))
            .await;
    assert_eq!(id(&again), first, "{again}");
    let third = send(json!({ "action": "post", "title": "The build is smaller" })).await;
    let carded = send(json!({ "action": "edit", "id": id(&third), "card": page })).await;
    assert_eq!(id(&carded), first, "{carded}");
    assert_eq!(titles().await, ["The build is smaller"]);

    let idea = json!({ "action": "post", "kind": "idea", "title": "Read them lazily", "pullRequest": url });
    let refused = send(idea).await;
    assert!(refused.to_string().contains("pullRequest"), "{refused}");
    let idea = send(json!({ "action": "post", "kind": "idea", "title": "Read them lazily" })).await;
    let refused = send(json!({ "action": "edit", "id": id(&idea), "pullRequest": url })).await;
    assert!(refused.to_string().contains("pullRequest"), "{refused}");
    assert_eq!(titles().await, ["Read them lazily", "The build is smaller"]);

    let kept = send(json!({ "action": "edit", "id": first, "title": "The build is 2 MB smaller", "pullRequest": url })).await;
    assert!(kept.get("id").is_none(), "{kept}");
    assert_eq!(
        titles().await,
        ["Read them lazily", "The build is 2 MB smaller"]
    );
}

#[tokio::test]
async fn the_project_changes_what_it_watches_when_the_user_says_so() {
    let p = Project::new(PermissionMode::FullAccess).await;
    let watch = async |token: &str, args: Value| call(&p.h, token, "project_watch", args).await;
    let listed = watch(&p.token, json!({ "action": "list" })).await;
    let of = |shown: &Value, kind: &str| {
        let watches = shown["watches"].as_array().unwrap().iter();
        watches.clone().find(|watch| watch["kind"] == kind).cloned()
    };
    let findings = of(&listed, "findings").unwrap();
    assert_eq!(findings["enabled"], true);
    let off = json!({ "action": "switch", "id": findings["id"], "enabled": false });
    let shown = watch(&p.token, off).await;
    assert_eq!(of(&shown, "findings").unwrap()["enabled"], false);
    let unnamed = watch(&p.token, json!({ "action": "add" })).await;
    assert!(unnamed.to_string().contains("repository"), "{unnamed}");
    let (_, chat) = p.send_out("review").await;
    let child = token_for(&p.h, &p.thread(&chat));
    let refused = watch(&child, json!({ "action": "list" })).await;
    assert!(refused.get("watches").is_none(), "{refused}");
}

#[tokio::test]
async fn news_shows_its_card_until_its_topic_is_switched_off() {
    let p = Project::new(PermissionMode::FullAccess).await;
    let news = |url: &str| {
        json!({
            "action": "post", "title": "A peer runs chats side by side", "topic": "peers",
            "card": { "type": "page", "url": url, "title": "Side by side" }
        })
    };
    let refused = call(&p.h, &p.token, "project_post", news("http://example.com/a")).await;
    assert!(refused.to_string().contains("https"), "{refused}");
    let address = "https://example.com/a";
    call(&p.h, &p.token, "project_post", news(address)).await;
    let feed = p.feed().await;
    let [post] = &feed.posts[..] else {
        panic!("one post");
    };
    assert_eq!(post.context.topic, Some(Topic::peers()));
    assert_eq!(post.context.address(), Some(address));
    assert!(post.context.is_outside());

    let logo = |url: &str| AssetUrlParams {
        subject: AssetSubject::Source {
            thread_id: p.id().clone(),
            url: url.into(),
        },
        purpose: AssetPurpose::Logo,
    };
    let unposted = ask::<AssetCover>(&p.h.engine, &logo("https://example.org")).await;
    assert_eq!(unposted.unwrap_err(), ErrorCode::NotFound);

    let switch = async |enabled: bool| {
        let args = json!({ "action": "switch", "topic": "peers", "enabled": enabled });
        call(&p.h, &p.token, "project_watch", args).await
    };
    let unread = || p.thread(p.id()).workstream.unwrap().unread;
    let before = unread();
    assert_eq!(switch(false).await["offTopics"], json!(["peers"]));
    assert!(p.feed().await.posts.is_empty());
    assert_eq!(unread(), before - 1);
    assert!(switch(true).await.get("offTopics").is_none());
    assert_eq!(p.feed().await.posts.len(), 1);
    assert_eq!(unread(), before);
}

#[tokio::test]
async fn an_answer_reaches_the_chat_and_its_question_leaves_the_message_box() {
    let p = Project::new(PermissionMode::FullAccess).await;
    let chat = p.chat("Look at the cache").await.thread_id;
    until_run_ended(&p.h, &chat).await;
    let asks = json!({
        "title": "Delete the old cache?",
        "options": [{ "label": "Delete it", "detail": "It is rebuilt once" }, { "label": "Keep it" }]
    });
    let token = token_for(&p.h, &p.thread(&chat));
    let old_way = json!({ "action": "post", "kind": "ask", "title": "Delete the old cache?" });
    let refused = call(&p.h, &token, "project_post", old_way).await;
    assert!(refused.to_string().contains("project_ask"), "{refused}");
    let asked = call(&p.h, &token, "project_ask", asks).await;
    let id = asked["id"].as_str().unwrap();
    let asking = p.thread(p.id()).workstream.unwrap().asking;
    assert_eq!(asking.first(), Some(&chat));
    let feed = p.feed().await;
    assert_eq!(feed.asks[0].post_id.as_str(), id);
    assert!(feed.posts.iter().all(|post| post.post_id.as_str() != id));
    let missing = p.edit_post(id, PostEdit::Pick { option: 2 }).await;
    assert_eq!(missing.unwrap_err(), ErrorCode::InvalidParams);

    let feed = p.edit_post(id, PostEdit::Pick { option: 0 }).await.unwrap();
    assert!(feed.asks.is_empty());
    assert!(p.thread(p.id()).workstream.unwrap().asking.is_empty());
    p.until_shown(|store| {
        let runs = store.runs(&chat).unwrap();
        runs.len() == 2 && runs[1].ended_at.is_some()
    })
    .await;
    let late = PostEdit::Pick { option: 1 };
    p.edit_post(id, late).await.unwrap();
    assert_eq!(p.h.engine.store().runs(&chat).unwrap().len(), 2);
}

#[tokio::test]
async fn an_attachment_never_changes_what_an_older_post_shows() {
    let p = Project::new(PermissionMode::FullAccess).await;
    let shot = p.workspace().join("shot.png");
    let post = async |bytes: &str| {
        std::fs::write(&shot, bytes).unwrap();
        let args = json!({ "action": "post", "title": format!("Shows {bytes}"), "files": [shot] });
        call(&p.h, &p.token, "project_post", args).await
    };
    for bytes in ["before", "before", "after"] {
        post(bytes).await;
    }
    let shown: Vec<_> = p
        .feed()
        .await
        .posts
        .iter()
        .map(|post| {
            let text = std::fs::read_to_string(&post.files[0].file).unwrap();
            (post.title.clone(), post.files[0].path.clone(), text)
        })
        .collect();
    let of = |title: &str, path: &str, text: &str| (title.into(), path.into(), text.into());
    assert_eq!(
        shown,
        [
            of("Shows after", "shot 2.png", "after"),
            of("Shows before", "shot.png", "before"),
            of("Shows before", "shot.png", "before"),
        ]
    );
}

#[tokio::test]
async fn a_finished_chat_posts_its_result_and_what_the_user_decided() {
    let p = Project::new(PermissionMode::FullAccess).await;
    let chat = p.chat("From now on measure the median").await;
    assert_eq!(chat.parent_thread_id.as_ref(), Some(p.id()));
    let feed = p.until_feed(|feed| !feed.posts.is_empty()).await;
    assert_eq!(feed.posts[0].thread_id, chat.thread_id);
    assert_eq!(feed.posts[0].kind, PostKind::Update);
    let folder = p.home.path().join("workstreams").join(p.id().as_str());
    let index = folder.join("memory/MEMORY.md");
    p.until_shown(|_| index.exists()).await;
    let index = std::fs::read_to_string(index).unwrap();
    assert!(index.contains("- Rule: measure the median ("), "{index}");
    assert!(!index.contains("Made up"));

    p.change(WorkstreamChange::AutoMemory(false)).await.unwrap();
    let quiet = p.chat("From now on use pnpm").await.thread_id;
    p.until_feed(|feed| feed.posts.iter().any(|post| post.thread_id == quiet))
        .await;
    let after = std::fs::read_to_string(folder.join("memory/MEMORY.md")).unwrap();
    assert_eq!(after, index);
}

#[tokio::test]
async fn blocked_and_failed_chats_come_first() {
    let p = Project::new(PermissionMode::FullAccess).await;
    let (_, asking) = p.send_out("review").await;
    p.until_asking(&asking).await;
    p.use_models("auth", None).await;
    let failed = p.chat("Try this").await.thread_id;
    let feed = p.until_feed(|feed| feed.needs.len() == 2).await;
    for need in &feed.needs {
        match &need.need {
            NeedKind::Question { item } => {
                assert_eq!(need.thread_id, asking);
                assert!(matches!(item.body, ItemBody::Question { .. }));
            }
            NeedKind::Stopped { text, .. } => {
                assert_eq!(need.thread_id, failed);
                assert_eq!(text.as_deref(), Some("Sign in to continue"));
            }
        }
    }
    assert!(feed.posts.is_empty());
}

#[tokio::test]
async fn a_chat_moves_to_the_fallback_model_and_back() {
    let p = Project::new(PermissionMode::FullAccess).await;
    p.use_models("auth", Some("parser")).await;
    let chat = p.chat("Measure the launch").await.thread_id;
    let feed = p.until_feed(|feed| !feed.posts.is_empty()).await;
    assert_eq!(feed.posts[0].thread_id, chat);
    assert!(feed.needs.is_empty());
    assert_eq!(p.thread(&chat).model_id.as_deref(), Some("parser"));
    assert_eq!(p.h.engine.store().runs(&chat).unwrap().len(), 2);

    let store = p.h.engine.store().clone();
    let later = Clock::fixed(UNIX_EPOCH + Duration::from_millis(now_ms() as u64 + 7_200_000));
    let engine = Engine::with_clock(
        store.clone(),
        common::fake_launcher(Duration::ZERO),
        "test",
        later,
    );
    engine.refresh_agents().await;
    engine.start_mcp().await.unwrap();
    let mut events = engine.hub().subscribe_thread(&chat);
    ask::<MessageSend>(&engine, &message(&chat, "Once more"))
        .await
        .unwrap();
    until_published(&mut events, || {
        let runs = store.runs(&chat).unwrap();
        runs.len() == 4 && runs[3].ended_at.is_some()
    })
    .await;
    let stops: Vec<_> = store
        .runs(&chat)
        .unwrap()
        .into_iter()
        .map(|run| run.stop_reason.unwrap() == StopReason::Failed)
        .collect();
    assert_eq!(stops, [true, false, true, false]);
    assert_eq!(p.thread(&chat).model_id.as_deref(), Some("parser"));
}

#[tokio::test]
async fn a_cloud_chat_never_falls_back_to_this_machine() {
    let p = Project::new(PermissionMode::FullAccess).await;
    p.use_models("auth", Some("parser")).await;
    let task = json!({ "task": "Measure on Windows", "isolation": "cloud" });
    let started = call(&p.h, &p.token, "delegate_task", task).await;
    let chat = ThreadId::from_raw(started["childThreadId"].as_str().unwrap());
    p.until_feed(|feed| feed.needs.iter().any(|need| need.thread_id == chat))
        .await;
    assert_eq!(p.thread(&chat).model_id.as_deref(), Some("auth"));
    assert_eq!(p.h.engine.store().runs(&chat).unwrap().len(), 1);
}

#[tokio::test]
async fn a_routine_runs_in_its_own_chat_at_its_time() {
    let p = Project::new(PermissionMode::FullAccess).await;
    let patch = RoutinePatch {
        name: Some("Measure startup".into()),
        prompt: Some("Measure the launch".into()),
        schedule: Some(RoutineSchedule::Every {
            minutes: 60,
            weekdays: Vec::new(),
        }),
        ..Default::default()
    };
    let bad = RoutinePatch {
        schedule: Some(RoutineSchedule::Every {
            minutes: 1,
            weekdays: Vec::new(),
        }),
        ..patch.clone()
    };
    let refused = p.edit_routine(RoutineEdit::Create { patch: bad }).await;
    assert_eq!(refused.unwrap_err(), ErrorCode::WorkstreamRefused);
    let made = p.edit_routine(RoutineEdit::Create { patch }).await.unwrap();
    let routine = made.routines[0].clone();
    let due = routine.next_at.unwrap();
    assert!(due > now_ms());

    let engine = &p.h.engine;
    engine.run_due_routines(due - 1).await.unwrap();
    p.until_routine(|routine| routine.runs.is_empty()).await;
    engine.run_due_routines(due).await.unwrap();
    let done = |routine: &WorkstreamRoutine| {
        let last = routine.runs.first();
        last.is_some_and(|run| run.status == RoutineRunStatus::Done)
    };
    let ran = p.until_routine(done).await;
    assert!(ran.next_at.unwrap() > due);
    assert!(ran.runs[0].summary.is_some());
    let chat = p.thread(&ran.thread_id.unwrap());
    assert_eq!(chat.title, "Measure startup");
    assert_eq!(chat.parent_thread_id.as_ref(), Some(p.id()));

    let late = ran.next_at.unwrap() + 2 * DAY_MS;
    engine.run_due_routines(late).await.unwrap();
    p.until_routine(|routine| routine.runs[0].status == RoutineRunStatus::Skipped)
        .await;
    let off = RoutineEdit::Change {
        routine_id: routine.routine_id.clone(),
        patch: RoutinePatch {
            enabled: Some(false),
            ..Default::default()
        },
    };
    let off = p.edit_routine(off).await.unwrap();
    assert_eq!(off.routines[0].next_at, None);
    let gone = RoutineEdit::Remove {
        routine_id: routine.routine_id,
    };
    assert!(p.edit_routine(gone).await.unwrap().routines.is_empty());
}
