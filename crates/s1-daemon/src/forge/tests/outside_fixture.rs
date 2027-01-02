use s1_protocol::context::{ContextRecord, MessageContext, ProjectItemKind};
use s1_protocol::ids::{ClientMsgId, PostId, ThreadId};
use s1_protocol::model::{Actor, ThreadSummary, Timestamp};
use s1_protocol::ops::{
    MessageSend, MessageSendParams, ThreadCreateParams, WorkstreamCreate, WorkstreamPostEdit,
    WorkstreamWatchEdit,
};
use s1_protocol::pull_request::{
    PullRequestChecksState, ThreadPullRequestLink, ThreadPullRequestSnapshot,
};
use s1_protocol::rpc::Op;
use s1_protocol::workstream::card::PostCard;
use s1_protocol::workstream::event::{Event, PullPhase};
use s1_protocol::workstream::feed::{
    Basis, FEED_MOST, FeedParams, PostContext, PostEdit, PostEditParams, PostKind, PostLink,
    PostStep, Vote, WorkstreamFeed, WorkstreamPost,
};
use s1_protocol::workstream::routine::RoutineSchedule;
use s1_protocol::workstream::task::TaskStage;
use s1_protocol::workstream::watch::{
    WatchBlock, WatchEdit, WatchEditParams, WatchKind, WatchOrigin, WorkstreamWatch,
    WorkstreamWatches,
};
use s1_protocol::workstream::{WorkstreamCreateParams, WorkstreamLook};
use s1_protocol::{ErrorCode, RpcError};

use super::watch_fixture::engine_with;
use super::*;
use crate::store::{NewPost, Writer};
use crate::workstream::clock;
use crate::workstream::feed::Draft;
use crate::workstream::folder::Book;

const HOUR: Timestamp = 60 * 60 * 1_000;
const DAY: Timestamp = 24 * HOUR;

pub(super) struct Outside {
    pub engine: Arc<Engine>,
    pub project: ThreadId,
    state: PathBuf,
    pub now: Timestamp,
    _server: Child,
    _temp: tempfile::TempDir,
}

fn iso(at: Timestamp) -> String {
    pull_requests::timestamp(at)
}

fn repository(name: &str, about: &str) -> Value {
    json!({ "full_name": name, "description": about, "stargazers_count": 900, "default_branch": "main" })
}

fn pull(number: u64, title: &str, merged: Timestamp) -> Value {
    json!({
        "number": number, "title": title, "body": format!("{title}, in detail"),
        "html_url": format!("https://github.com/acme/peer/pull/{number}"), "merged_at": iso(merged),
    })
}

async fn ask<O: Op>(engine: &Arc<Engine>, params: &O::Params) -> Result<O::Output, RpcError> {
    let request = Request::new::<O>("1", params).unwrap();
    engine
        .handle(&request)
        .await
        .map(|value| serde_json::from_value(value).unwrap())
}

fn noon_after(at: Timestamp) -> Timestamp {
    let noon = RoutineSchedule::At {
        time: "12:00".into(),
        weekdays: Vec::new(),
    };
    clock::next_run(&noon, at).unwrap()
}

async fn commit(root: &Path, message: &str) {
    for args in [vec!["add", "-A"], vec!["commit", "-q", "-m", message]] {
        let run = crate::git::process::GitCommand::new(root)
            .args(["-c", "user.name=Test", "-c", "user.email=test@example.com"])
            .args(args)
            .run()
            .await
            .unwrap();
        assert!(run.success(), "{}", run.stderr_text());
    }
}

async fn repo(root: &Path, readme: &str) {
    fs::create_dir(root).unwrap();
    for args in [
        vec!["init", "-q", "-b", "main"],
        vec![
            "remote",
            "add",
            "origin",
            "https://github.com/s1-test/demo.git",
        ],
    ] {
        let run = crate::git::process::GitCommand::new(root)
            .args(args)
            .run()
            .await
            .unwrap();
        assert!(run.success());
    }
    fs::write(
        root.join("AGENTS.md"),
        "Compare with `acme/peer`.\nWe use https://github.com/acme/font.\n",
    )
    .unwrap();
    fs::write(
        root.join("list.rs"),
        "until https://github.com/acme/shell/issues/7 ships\n",
    )
    .unwrap();
    fs::write(root.join("README.md"), readme).unwrap();
    commit(root, "Start").await;
}

impl Outside {
    async fn new() -> Self {
        let fake = s1_provider::fake::FakeProvider::new(Duration::ZERO);
        Self::with(Arc::new(fake), "").await
    }

    pub async fn with(provider: Arc<dyn s1_provider::Provider>, readme: &str) -> Self {
        let temp = tempfile::tempdir().unwrap();
        let (server, address, state) = fixture(temp.path()).await;
        let env = fake_path(temp.path());
        let engine = engine_with(temp.path(), address, &env, provider).await;
        engine.internet.serve(&[]);
        let root = temp.path().join("repo");
        repo(&root, readme).await;
        engine.set_paths(DaemonPaths {
            home: temp.path().join("home"),
            ..Default::default()
        });
        let place = engine
            .store()
            .create_project(root.to_str().unwrap(), "Demo", None, 1)
            .unwrap();
        let create = WorkstreamCreateParams {
            command_id: ClientMsgId::from_raw("project-1"),
            create: ThreadCreateParams {
                workspace_strategy: None,
                project_id: place.project_id,
                agent_id: "fake".into(),
                title: Some("Speed up launch".into()),
                permission_mode: None,
                model_id: None,
                effort: None,
                service_tier: None,
                interaction_mode: None,
            },
            look: WorkstreamLook::default(),
            fallback_model: None,
            goal: None,
            opening: None,
        };
        let project = ask::<WorkstreamCreate>(&engine, &create).await.unwrap();
        let outside = Self {
            now: noon_after(project.updated_at - DAY),
            engine,
            project: project.thread_id,
            state,
            _server: server,
            _temp: temp,
        };
        outside.answers(json!({}));
        outside
    }

    pub fn answers(&self, more: Value) {
        let mut routes = json!({
            "GET /user": { "body": { "login": "s1-test" } },
            "GET /repos/s1-test/demo": { "body": repository("s1-test/demo", "Ours") },
            "GET /repos/s1-test/demo/issues": { "body": [] },
            "GET /repos/s1-test/demo/actions/runs": { "body": { "workflow_runs": [] } },
            "GET /repos/acme/peer": { "body": repository("acme/peer", "An editor for agents") },
            "GET /repos/acme/peer/pulls": { "body": [] },
            "GET /repos/acme/peer/releases": { "body": [] },
            "GET /repos/acme/font": { "body": repository("acme/font", "A font") },
            "GET /repos/acme/shell": { "body": repository("acme/shell", "A shell") },
            "GET /repos/acme/shell/issues/7": { "body": {
                "title": "The list rests past its end", "state": "open",
                "html_url": "https://github.com/acme/shell/issues/7" } },
            "GET /repos/acme/shell/releases": { "body": [] },
            "GET /search/repositories": { "body": { "items": [
                repository("acme/peer", "Known"), repository("other/bench", "A bench for agents") ] } },
        });
        for (key, value) in more.as_object().unwrap() {
            routes[key] = value.clone();
        }
        let state = json!({ "routes": routes });
        fs::write(&self.state, serde_json::to_vec(&state).unwrap()).unwrap();
    }

    pub async fn look(&self, at: Timestamp) {
        self.engine.look_outside(at).await.unwrap();
    }

    pub fn feed(&self) -> WorkstreamFeed {
        let params = FeedParams {
            thread_id: self.project.clone(),
            limit: FEED_MOST,
        };
        self.engine.workstream_feed(&params).unwrap()
    }

    pub fn outside_posts(&self) -> Vec<WorkstreamPost> {
        let mut posts = self.feed().posts;
        posts.retain(|post| post.context.source.is_some());
        posts
    }

    fn watch(&self, kind: WatchKind, repository: &str) -> WorkstreamWatch {
        self.engine
            .workstream_watches(&self.project)
            .unwrap()
            .watches
            .into_iter()
            .find(|watch| {
                watch.kind == kind
                    && (kind == WatchKind::Upstream
                        || watch.repository.as_deref() == Some(repository))
            })
            .unwrap()
    }

    pub async fn edit(&self, edit: WatchEdit) -> Result<WorkstreamWatches, RpcError> {
        let thread_id = self.project.clone();
        ask::<WorkstreamWatchEdit>(&self.engine, &WatchEditParams { thread_id, edit }).await
    }

    pub async fn edit_post(&self, post: &WorkstreamPost, edit: PostEdit) -> WorkstreamFeed {
        let params = PostEditParams {
            thread_id: self.project.clone(),
            post_id: post.post_id.clone(),
            edit,
            limit: 60,
        };
        ask::<WorkstreamPostEdit>(&self.engine, &params)
            .await
            .unwrap()
    }

    pub fn remember(&self, text: &str) {
        Book {
            engine: &self.engine,
            project: &self.project,
            writer: Writer::USER,
        }
        .remember(text, None)
        .unwrap();
    }
}

fn pull_link(number: u32, title: &str) -> ThreadPullRequestLink {
    serde_json::from_value(json!({
        "host": "github.com", "repository": "s1-test/demo", "number": number,
        "url": format!("https://github.com/s1-test/demo/pull/{number}"),
        "source": "created", "linked_at": iso(1), "stack": null,
        "snapshot": {
            "state": "open", "title": title, "head_branch": format!("work-{number}"),
            "base_branch": "main", "is_draft": true, "updated_at": null, "synced_at": iso(1),
            "author": null, "closed_at": null, "merged_at": null, "review_decision": null,
            "checks_state": null
        }
    }))
    .unwrap()
}

#[tokio::test]
async fn one_pull_request_is_one_post_from_its_draft_to_its_merge() {
    let o = Outside::new().await;
    let lead = o.engine.store().thread(&o.project).unwrap();
    let chat = crate::workstream::open_chat(&o.engine, &lead, "Work")
        .unwrap()
        .thread_id;
    let change = |edit: &dyn Fn(&mut ThreadSummary)| {
        let updated = o
            .engine
            .store()
            .update_pull_requests(&chat, |row| edit(row));
        o.engine.pull_requests_changed(&updated.unwrap().1.unwrap());
        let posts = o.feed().posts;
        let pulls: Vec<_> = posts
            .iter()
            .filter(|post| post.pull_request.is_some())
            .cloned()
            .collect();
        assert_eq!(pulls.len(), 1, "{pulls:?}");
        (pulls[0].clone(), pulls[0].at >= posts[0].at)
    };
    let snapshot = |edit: &dyn Fn(&mut ThreadPullRequestSnapshot)| {
        change(&|row| edit(row.pull_requests[0].snapshot.as_mut().unwrap()))
    };
    let phase = |post: &WorkstreamPost| match &post.context.event {
        Some(Event::Pull { phase, named, .. }) => (*phase, *named),
        other => panic!("a pull request, got {other:?}"),
    };
    let between = || {
        let draft = crate::workstream::events::drafted(
            Event::Checks {
                workflow: "CI".into(),
                branch: "main".into(),
            },
            "",
            None,
        );
        crate::workstream::feed::add(&o.engine, &o.project, &o.project, &draft).unwrap();
    };

    let (first, _) = change(&|row| row.pull_requests.push(pull_link(31, "Keep pages open")));
    assert_eq!(phase(&first), (PullPhase::Draft, false));
    assert_eq!(first.title, "Pull request #31 is a draft: Keep pages open");
    between();
    let (same, _) = snapshot(&|pull| pull.title = "Keep three pages open".into());
    assert_eq!(same.at, first.at, "a new title alone is no news");
    let (ready, on_top) = snapshot(&|pull| pull.is_draft = false);
    assert_eq!(phase(&ready), (PullPhase::Open, false));
    assert!(on_top);
    between();
    let (red, on_top) = snapshot(&|pull| pull.checks_state = Some(PullRequestChecksState::Failing));
    assert_eq!(phase(&red), (PullPhase::Failing, false));
    assert!(on_top);

    let result = Draft {
        pull_request: Some("https://github.com/S1-test/demo/pull/31/files".into()),
        title: "Pages switch in 22 ms instead of 451".into(),
        body: Some("The list keeps its place".into()),
        kind: PostKind::Update,
        files: Vec::new(),
        options: Vec::new(),
        context: PostContext::default(),
    };
    let told = crate::workstream::feed::add(&o.engine, &o.project, &chat, &result).unwrap();
    assert_eq!(told, first.post_id);
    o.edit_post(
        &first,
        PostEdit::Vote {
            vote: Some(Vote::Up),
        },
    )
    .await;
    between();
    let (merged, on_top) = snapshot(&|pull| {
        pull.state = PullRequestState::Merged;
        pull.merged_at = Some(iso(s1_protocol::model::now_ms()));
    });
    assert_eq!(merged.post_id, first.post_id);
    assert_eq!(phase(&merged), (PullPhase::Merged, true));
    assert_eq!(merged.title, "Pages switch in 22 ms instead of 451");
    assert!(on_top);

    let (again, _) = change(&|row| {
        let mut old = pull_link(7, "Long done");
        let pull = old.snapshot.as_mut().unwrap();
        pull.state = PullRequestState::Merged;
        pull.merged_at = Some(iso(o.now - 3 * DAY));
        row.pull_requests.push(old);
    });
    assert_eq!(again.at, merged.at, "what ended long ago is not told");
}

fn said(title: &str) -> Draft {
    Draft {
        kind: PostKind::Update,
        title: title.into(),
        body: None,
        files: Vec::new(),
        pull_request: None,
        options: Vec::new(),
        context: PostContext::default(),
    }
}

fn link(o: &Outside, chat: &ThreadId, pull: &ThreadPullRequestLink) {
    let updated = o
        .engine
        .store()
        .update_pull_requests(chat, |row| row.pull_requests = vec![pull.clone()]);
    o.engine.pull_requests_changed(&updated.unwrap().1.unwrap());
}

#[tokio::test]
async fn two_posts_about_one_pull_request_become_one_and_keep_what_the_user_did() {
    let o = Outside::new().await;
    let lead = o.engine.store().thread(&o.project).unwrap();
    let chat = crate::workstream::open_chat(&o.engine, &lead, "Work")
        .unwrap()
        .thread_id;
    let mut pull = pull_link(31, "Keep pages open");
    link(&o, &chat, &pull);
    let first = o.feed().posts.remove(0);
    let add = |title: &str| {
        crate::workstream::feed::add(&o.engine, &o.project, &o.project, &said(title)).unwrap();
        o.feed().posts.remove(0)
    };
    let revise = |post: &WorkstreamPost, title: Option<&str>, number: Option<u32>| {
        let change = crate::workstream::feed::Revision {
            title: title.map(str::to_owned),
            body: None,
            files: None,
            pull_request: number
                .map(|number| format!("https://github.com/s1-test/demo/pull/{number}")),
            card: None,
        };
        crate::workstream::feed::revise(&o.engine, &o.project, &o.project, &post.post_id, &change)
            .unwrap()
    };
    let second = add("Pages switch in 22 ms");
    let vote = PostEdit::Vote {
        vote: Some(Vote::Up),
    };
    o.edit_post(&second, vote).await;
    o.edit_post(&second, PostEdit::Opened).await;
    let store = o.engine.store();
    store
        .add_reply(&o.project, &second.post_id, "Also on Linux?", "", o.now)
        .unwrap();

    assert_eq!(revise(&second, None, Some(31)), first.post_id);
    let feed = o.feed();
    let [one] = &feed.posts[..] else {
        panic!("one post, got {:?}", feed.posts);
    };
    assert_eq!(
        (&one.post_id, one.title.as_str(), one.at),
        (&first.post_id, "Pages switch in 22 ms", second.at)
    );
    assert_eq!((one.vote, one.opened), (Some(Vote::Up), true));
    let kept = store.post(&o.project, &first.post_id).unwrap();
    assert_eq!(kept.said, ["Also on Linux?"]);
    let phase = |post: &WorkstreamPost| match &post.context.event {
        Some(Event::Pull {
            number,
            phase,
            named,
        }) => Some((*number, *phase, *named)),
        _ => None,
    };
    assert_eq!(phase(one), Some((31, PullPhase::Draft, true)));

    let plain = add("An older note");
    link(&o, &chat, &pull_link(33, "Write the note"));
    let its_own = o.feed().posts.remove(0);
    assert_ne!(plain.post_id, its_own.post_id);
    assert_eq!(revise(&plain, None, Some(33)), its_own.post_id);
    let note = store.post(&o.project, &its_own.post_id).unwrap().post;
    assert_eq!(note.title, "An older note");
    store
        .remove_post(&o.project, &its_own.post_id, Actor::User, o.now)
        .unwrap();

    pull.snapshot.as_mut().unwrap().state = PullRequestState::Merged;
    link(&o, &chat, &pull);
    let feed = o.feed();
    assert_eq!(feed.posts.len(), 1);
    assert_eq!(feed.posts[0].title, "Pages switch in 22 ms");
    assert_eq!(phase(&feed.posts[0]), Some((31, PullPhase::Merged, true)));

    link(&o, &chat, &pull_link(32, "Draw covers"));
    let plain = o.feed().posts.remove(0);
    assert_eq!(phase(&plain), Some((32, PullPhase::Draft, false)));
    revise(&plain, Some("Covers are drawn once"), None);
    let feed = o.feed();
    assert_eq!(feed.posts[0].title, "Covers are drawn once");
    assert_eq!(phase(&feed.posts[0]), Some((32, PullPhase::Draft, true)));
    revise(&plain, None, Some(40));
    let moved = o.feed().posts.remove(0);
    assert_eq!((&moved.post_id, phase(&moved)), (&plain.post_id, None));
}

#[derive(Clone, Copy, Debug)]
enum News {
    Post,
    Edit,
    Phase,
}

#[derive(Clone, Copy, Debug)]
enum Stored {
    Field,
    Card,
    Link,
}

fn old_post(o: &Outside, title: &str, url: &str, stored: Stored, at: Timestamp) -> PostId {
    let (pull_request, context) = match stored {
        Stored::Field => (Some(url), PostContext::default()),
        Stored::Card => (
            None,
            PostContext {
                card: Some(PostCard::Page {
                    url: url.into(),
                    title: title.into(),
                }),
                ..Default::default()
            },
        ),
        Stored::Link => (
            None,
            PostContext {
                link: Some(PostLink {
                    url: url.into(),
                    title: title.into(),
                }),
                ..Default::default()
            },
        ),
    };
    let new = NewPost {
        thread: &o.project,
        kind: PostKind::Update,
        title,
        body: Some(title),
        files: &[],
        pull_request,
        options: &[],
        context: &context,
        day: &clock::day_of(at),
    };
    o.engine.store().add_post(&o.project, &new, at).unwrap()
}

fn pull_on(host: &str, number: u32) -> ThreadPullRequestLink {
    let link = serde_json::to_string(&pull_link(number, "Keep pages open")).unwrap();
    serde_json::from_str(&link.replace("github.com", host)).unwrap()
}

const HOSTS: [&str; 3] = ["github.com", "acme.ghe.com", "git.acme.example"];

#[tokio::test]
async fn posts_an_older_version_left_about_one_pull_request_become_one_when_it_is_told_again() {
    let ways = [News::Post, News::Edit, News::Phase];
    for (host, news) in HOSTS.iter().flat_map(|host| ways.map(|news| (host, news))) {
        let case = format!("{host} {news:?}");
        let o = Outside::new().await;
        let store = o.engine.store();
        let lead = store.thread(&o.project).unwrap();
        let chat = crate::workstream::open_chat(&o.engine, &lead, "Work")
            .unwrap()
            .thread_id;
        let url = format!("https://{host}/s1-test/demo/pull/31");
        let other = format!("https://{host}/s1-test/demo/pull/32");
        let (upper, files) = (url.replace("s1-test", "S1-Test"), format!("{url}/files"));
        let old =
            |title, url, stored, hours| old_post(&o, title, url, stored, o.now - hours * HOUR);
        let first = old("Pages stay open", &url, Stored::Card, 4);
        let newest = old("Pages switch in 22 ms", &url, Stored::Field, 1);
        let middle = old("Pages are kept", &files, Stored::Link, 2);
        old("Pages were rebuilt", &upper, Stored::Card, 3);
        let apart = old("Covers are drawn once", &other, Stored::Card, 5);
        store
            .add_reply(&o.project, &middle, "Also on Linux?", "", o.now)
            .unwrap();
        store
            .cast_vote(&o.project, &newest, Some(Vote::Up), None)
            .unwrap();
        assert_eq!(o.feed().posts.len(), 5);

        let title = match news {
            News::Post => {
                let draft = Draft {
                    pull_request: Some(url.clone()),
                    ..said("Pages switch in 20 ms")
                };
                let told = crate::workstream::feed::add(&o.engine, &o.project, &o.project, &draft);
                assert_eq!(told.unwrap(), first, "{case}");
                "Pages switch in 20 ms"
            }
            News::Edit => {
                let change = crate::workstream::feed::Revision {
                    title: None,
                    body: Some("Measured ten times".into()),
                    files: None,
                    pull_request: None,
                    card: None,
                };
                let kept = crate::workstream::feed::revise(
                    &o.engine, &o.project, &o.project, &middle, &change,
                );
                assert_eq!(kept.unwrap(), first, "{case}");
                "Pages are kept"
            }
            News::Phase => {
                let mut pull = pull_on(host, 31);
                link(&o, &chat, &pull);
                pull.snapshot.as_mut().unwrap().is_draft = false;
                link(&o, &chat, &pull);
                pull.snapshot.as_mut().unwrap().state = PullRequestState::Merged;
                link(&o, &chat, &pull);
                "Pages switch in 22 ms"
            }
        };
        let posts = o.feed().posts;
        let ids: Vec<_> = posts.iter().map(|post| &post.post_id).collect();
        assert_eq!(ids, [&first, &apart], "{case}");
        assert_eq!(posts[0].title, title, "{case}");
        assert_eq!(posts[0].pull_request.as_ref(), Some(&url), "{case}");
        assert_eq!(posts[0].vote, Some(Vote::Up), "{case}");
        let kept = store.post(&o.project, &first).unwrap();
        assert_eq!(kept.said, ["Also on Linux?"], "{case}");
    }
}

#[tokio::test]
async fn one_old_card_about_a_pull_request_becomes_its_post_on_every_host() {
    for host in HOSTS {
        let o = Outside::new().await;
        let lead = o.engine.store().thread(&o.project).unwrap();
        let chat = crate::workstream::open_chat(&o.engine, &lead, "Work")
            .unwrap()
            .thread_id;
        let mut pull = pull_on(host, 31);
        let url = pull.identity.url.clone();
        let old = old_post(&o, "Pages stay open", &url, Stored::Card, o.now - HOUR);
        let steps: [&dyn Fn(&mut ThreadPullRequestSnapshot); 4] = [
            &|_| (),
            &|pull| pull.is_draft = false,
            &|pull| pull.checks_state = Some(PullRequestChecksState::Failing),
            &|pull| pull.state = PullRequestState::Merged,
        ];
        for step in steps {
            step(pull.snapshot.as_mut().unwrap());
            link(&o, &chat, &pull);
            let posts = o.feed().posts;
            let [post] = &posts[..] else {
                panic!("{host}: one post, got {posts:?}");
            };
            assert_eq!(
                (&post.post_id, post.pull_request.as_ref()),
                (&old, Some(&url))
            );
            assert_eq!(post.title, "Pages stay open");
        }
        let card = Draft {
            context: PostContext {
                card: Some(PostCard::Page {
                    url: format!("{url}/files"),
                    title: "Keep pages open".into(),
                }),
                ..Default::default()
            },
            ..said("Pages are merged")
        };
        let told = crate::workstream::feed::add(&o.engine, &o.project, &o.project, &card);
        assert_eq!(told.unwrap(), old, "{host}");
        assert_eq!(o.feed().posts.len(), 1, "{host}");
    }
}

#[tokio::test]
async fn an_old_idea_that_names_a_pull_request_neither_joins_its_post_nor_shows_it() {
    let o = Outside::new().await;
    let lead = o.engine.store().thread(&o.project).unwrap();
    let chat = crate::workstream::open_chat(&o.engine, &lead, "Work")
        .unwrap()
        .thread_id;
    let pull = pull_on("acme.ghe.com", 31);
    let url = pull.identity.url.as_str();
    let context = PostContext {
        card: Some(PostCard::Page {
            url: url.into(),
            title: "Keep pages open".into(),
        }),
        ..Default::default()
    };
    let at = o.now - HOUR;
    let idea = NewPost {
        thread: &o.project,
        kind: PostKind::Idea,
        title: "Draw covers once",
        body: None,
        files: &[],
        pull_request: Some(url),
        options: &[],
        context: &context,
        day: &clock::day_of(at),
    };
    let idea = o.engine.store().add_post(&o.project, &idea, at).unwrap();
    link(&o, &chat, &pull);
    let posts = o.feed().posts;
    let pulls = posts.iter().filter(|post| post.pull_request.is_some());
    assert_eq!((posts.len(), pulls.count()), (2, 1));
    let idea = posts.iter().find(|post| post.post_id == idea).unwrap();
    assert_eq!((idea.kind, &idea.pull_request), (PostKind::Idea, &None));
}

#[tokio::test]
async fn a_pull_request_told_as_news_keeps_its_post_when_a_chat_takes_it_over() {
    let o = Outside::new().await;
    o.look(o.now).await;
    let stranger = |number: u32, title: &str| {
        json!({ "title": title, "html_url": format!("https://github.com/s1-test/demo/pull/{number}"),
            "created_at": iso(o.now + 60_000), "user": { "login": "stranger", "type": "User" } })
    };
    let lead = o.engine.store().thread(&o.project).unwrap();
    let chat = crate::workstream::open_chat(&o.engine, &lead, "Work")
        .unwrap()
        .thread_id;
    link(&o, &chat, &pull_link(12, "Crash on a full disk"));
    o.answers(json!({ "GET /repos/s1-test/demo/issues": { "body": [
        stranger(11, "Crash on an empty file is fixed"),
        stranger(12, "Crash on a full disk is fixed"),
    ] } }));
    o.look(o.now + HOUR).await;
    let about = |number: u32| -> Vec<WorkstreamPost> {
        let url = format!("https://github.com/s1-test/demo/pull/{number}");
        let mut posts = o.feed().posts;
        posts.retain(|post| {
            post.pull_request.as_ref() == Some(&url) || post.context.address() == Some(&url)
        });
        posts
    };
    let told = about(11);
    assert_eq!(told.len(), 1, "{told:?}");
    assert!(told[0].context.source.is_some());
    let known = about(12);
    assert_eq!(known.len(), 1, "{known:?}");
    assert!(known[0].context.source.is_none());

    link(&o, &chat, &pull_link(11, "Crash on an empty file is fixed"));
    let taken = about(11);
    assert_eq!(taken.len(), 1, "{taken:?}");
    assert_eq!(taken[0].post_id, told[0].post_id);
    assert!(matches!(
        taken[0].context.event,
        Some(Event::Pull { number: 11, .. })
    ));
}

#[tokio::test]
async fn a_new_project_looks_around_once_and_asks_before_following_strangers() {
    let o = Outside::new().await;
    o.look(o.now).await;
    let feed = o.feed();
    let [post] = &feed.posts[..] else {
        panic!("one post, got {:?}", feed.posts);
    };
    let around = post.context.around.as_ref().unwrap();
    assert_eq!(around.named, ["acme/peer"]);
    assert_eq!(around.found, ["other/bench"]);
    assert_eq!(around.waits, 1);
    assert_eq!(post.context.basis, Some(Basis::LookAround));
    assert_eq!(post.context.step, Some(PostStep::Follow));

    let named = o.watch(WatchKind::Peer, "acme/peer");
    assert_eq!((named.origin, named.enabled), (WatchOrigin::Named, true));
    assert_eq!(named.place.as_deref(), Some("AGENTS.md"));
    let found = o.watch(WatchKind::Peer, "other/bench");
    assert_eq!((found.origin, found.enabled), (WatchOrigin::Found, false));
    let upstream = o.watch(WatchKind::Upstream, "");
    assert_eq!(upstream.waits[0].place, "list.rs:1");
    assert!(!upstream.waits[0].fixed);

    let feed = o
        .edit_post(post, PostEdit::Step { text: "yes".into() })
        .await;
    assert!(feed.posts[0].stepped);
    assert!(o.watch(WatchKind::Peer, "other/bench").enabled);
    o.look(o.now + DAY).await;
    assert_eq!(o.feed().posts.len(), 1);
}

#[tokio::test]
async fn only_news_that_touches_the_project_is_posted_and_one_a_day_from_a_source() {
    let o = Outside::new().await;
    o.remember("Startup reads every plugin");
    let at = o.now - HOUR;
    let titles = [
        "Load each plugin when startup needs it",
        "Rename a colour",
        "Startup draws the window first",
        "Startup skips the plugin cache",
        "Startup keeps one plugin thread",
    ];
    let pulls: Vec<Value> = titles
        .iter()
        .zip(1..)
        .map(|(title, number)| pull(number, title, at))
        .chain([pull(9, "Startup of last month", o.now - 30 * DAY)])
        .collect();
    o.answers(json!({ "GET /repos/acme/peer/pulls": { "body": pulls } }));
    o.look(o.now).await;
    let posts = o.outside_posts();
    let [first] = &posts[..] else {
        panic!("one post, got {posts:?}");
    };
    assert!(first.title.starts_with(titles[0]), "{}", first.title);
    assert_eq!(
        first.context.basis,
        Some(Basis::Memory {
            text: "Startup reads every plugin".into()
        })
    );
    assert_eq!(first.context.step, Some(PostStep::Open));
    assert_eq!(first.context.source.as_ref().unwrap().name, "acme/peer");
    assert_eq!(
        first.context.link.as_ref().unwrap().url,
        "https://github.com/acme/peer/pull/1"
    );
    let peer = o.watch(WatchKind::Peer, "acme/peer");
    assert_eq!((peer.posts, peer.held_back), (1, 3));

    o.look(o.now + DAY).await;
    let later = o.outside_posts();
    assert_eq!(later.len(), 2, "what had no room waits for the next day");
    assert!(later[0].title.starts_with(titles[2]), "{}", later[0].title);
    assert!(later.iter().all(|post| !post.title.contains("colour")));

    let feed = o
        .edit_post(
            first,
            PostEdit::Step {
                text: "Do it".into(),
            },
        )
        .await;
    assert!(
        feed.posts
            .iter()
            .any(|post| post.post_id == first.post_id && post.stepped)
    );
    let list = o.engine.project_tasks(&o.project).unwrap();
    let [task] = &list.tasks[..] else {
        panic!("one task, got {list:?}");
    };
    assert_eq!((task.stage, task.filling), (TaskStage::Queue, true));
    assert!(task.title.starts_with(titles[0]), "{}", task.title);
    assert!(
        task.body.contains("acme/peer/pull/1") && task.body.ends_with("Do it"),
        "{}",
        task.body
    );
}

#[tokio::test]
async fn a_repository_added_again_does_not_repeat_its_news() {
    let o = Outside::new().await;
    o.remember("Startup reads every plugin");
    let news = pull(1, "Load each plugin when startup needs it", o.now - HOUR);
    o.answers(json!({
        "GET /repos/acme/extra": { "body": repository("acme/extra", "Another editor") },
        "GET /repos/acme/extra/pulls": { "body": [news] },
        "GET /repos/acme/extra/releases": { "body": [] },
    }));
    for _ in 0..2 {
        let add = WatchEdit::Add {
            repository: "acme/extra".into(),
        };
        o.edit(add).await.unwrap();
        o.look(o.now).await;
        assert_eq!(o.outside_posts().len(), 1);
        let watch_id = o.watch(WatchKind::Peer, "acme/extra").watch_id;
        o.edit(WatchEdit::Remove { watch_id }).await.unwrap();
    }
}

#[tokio::test]
async fn an_upstream_fix_is_told_once_it_is_released() {
    let o = Outside::new().await;
    o.look(o.now).await;
    let closed = |released: Value| {
        json!({
            "GET /repos/acme/shell/issues/7": { "body": {
                "title": "The list rests past its end", "state": "closed",
                "closed_at": iso(o.now), "html_url": "https://github.com/acme/shell/issues/7" } },
            "GET /repos/acme/shell/releases": { "body": released },
        })
    };
    let release = |tag: &str, at| json!({ "tag_name": tag, "html_url": "https://github.com/acme/shell/releases", "published_at": iso(at) });
    let look = WatchEdit::Look {
        watch_id: o.watch(WatchKind::Upstream, "").watch_id,
    };
    o.answers(closed(json!([release("v1", o.now - DAY)])));
    assert!(
        o.edit(look.clone())
            .await
            .unwrap()
            .watches
            .iter()
            .any(|w| w.looking)
    );
    o.look(o.now + HOUR).await;
    assert!(o.outside_posts().is_empty());
    let waiting = o.watch(WatchKind::Upstream, "");
    assert!(waiting.waits[0].fixed && !waiting.looking);

    o.answers(closed(json!([
        release("v2", o.now + HOUR),
        release("v1", o.now - DAY)
    ])));
    o.edit(look).await.unwrap();
    o.look(o.now + 2 * HOUR).await;
    let posts = o.outside_posts();
    let [post] = &posts[..] else {
        panic!("one post, got {posts:?}");
    };
    assert!(
        matches!(&post.context.basis, Some(Basis::Place { text }) if text.contains("list rests"))
    );
    assert!(o.watch(WatchKind::Upstream, "").waits.is_empty());
}

#[tokio::test]
async fn checks_that_turn_red_and_strangers_issues_are_told() {
    let o = Outside::new().await;
    let runs = |conclusion: &str| {
        json!({ "GET /repos/s1-test/demo/actions/runs": { "body": { "workflow_runs": [{
            "workflow_id": 1, "name": "CI", "conclusion": conclusion, "display_title": "Change",
            "html_url": "https://github.com/s1-test/demo/actions/runs/1" }] } } })
    };
    o.answers(runs("failure"));
    o.look(o.now).await;
    assert!(
        o.outside_posts().is_empty(),
        "the first look only takes note"
    );
    o.look(o.now + HOUR).await;
    assert!(o.outside_posts().is_empty());
    o.answers(runs("success"));
    o.look(o.now + 2 * HOUR).await;
    let mut red = runs("failure");
    red["GET /repos/s1-test/demo/issues"] = json!({ "body": [
        { "title": "Crash on an empty file", "html_url": "https://github.com/s1-test/demo/issues/4",
          "created_at": iso(o.now + 2 * HOUR + 60_000), "user": { "login": "stranger", "type": "User" } },
        { "title": "My own note", "html_url": "https://github.com/s1-test/demo/issues/5",
          "created_at": iso(o.now + 2 * HOUR + 60_000), "user": { "login": "s1-test", "type": "User" } } ] });
    o.answers(red);
    o.look(o.now + 3 * HOUR).await;
    let posts = o.outside_posts();
    let titles: Vec<_> = posts.iter().map(|post| post.title.as_str()).collect();
    assert_eq!(titles.len(), 2, "{titles:?}");
    assert!(titles.contains(&"CI fails on main"), "{titles:?}");
    assert!(
        titles
            .iter()
            .any(|title| title.starts_with("Crash on an empty file")),
        "{titles:?}"
    );
    assert!(
        posts
            .iter()
            .all(|post| post.context.basis == Some(Basis::Repository))
    );
}

#[tokio::test]
async fn a_repository_the_user_adds_must_exist_and_is_followed_once() {
    let o = Outside::new().await;
    let add = |repository: &str| WatchEdit::Add {
        repository: repository.into(),
    };
    let reason = |error: RpcError| {
        assert_eq!(error.code, ErrorCode::WorkstreamRefused);
        error.params["reason"].as_str().unwrap().to_owned()
    };
    let shown = o.edit(add("https://github.com/ACME/peer")).await;
    assert!(shown.is_err(), "the fixture knows only the exact address");
    let shown = o.edit(add("acme/peer")).await.unwrap();
    let added = shown.watches.last().unwrap().clone();
    assert_eq!((added.origin, added.enabled), (WatchOrigin::Added, true));
    assert_eq!(
        reason(o.edit(add("acme/peer")).await.unwrap_err()),
        "watch_known"
    );
    assert_eq!(
        reason(o.edit(add("nothing")).await.unwrap_err()),
        "watch_name"
    );
    o.answers(json!({ "GET /repos/acme/gone": { "status": 404, "body": {} } }));
    assert_eq!(
        reason(o.edit(add("acme/gone")).await.unwrap_err()),
        "watch_missing"
    );
    let left = o
        .edit(WatchEdit::Remove {
            watch_id: added.watch_id,
        })
        .await
        .unwrap();
    assert!(
        left.watches
            .iter()
            .all(|watch| watch.kind != WatchKind::Peer)
    );
}

#[tokio::test]
async fn a_signed_out_machine_says_so_and_tries_again() {
    let o = Outside::new().await;
    o.answers(json!({ "GET /user": { "status": 401, "body": {} } }));
    o.look(o.now).await;
    assert!(o.feed().posts.is_empty());
    let upstream = o.watch(WatchKind::Upstream, "");
    assert_eq!(upstream.blocked, Some(WatchBlock::SignIn));
    o.answers(json!({}));
    o.look(o.now + 60_000).await;
    assert!(o.feed().posts.is_empty(), "not before an hour has passed");
    o.look(o.now + HOUR).await;
    assert_eq!(o.feed().posts.len(), 1);
    assert_eq!(o.watch(WatchKind::Upstream, "").blocked, None);
}

#[tokio::test]
async fn a_thumb_becomes_a_line_of_memory_that_the_user_can_change_and_take_back() {
    let o = Outside::new().await;
    o.look(o.now).await;
    let post = o.feed().posts[0].clone();
    let learned = async || {
        tokio::time::timeout(Duration::from_secs(10), async {
            let mut events = o.engine.hub().subscribe_env();
            loop {
                let post = o.feed().posts[0].clone();
                if !post.learning {
                    return post;
                }
                events.recv().await.unwrap();
            }
        })
        .await
        .unwrap()
    };
    let memory = || o.engine.workstream_contents(&o.project).unwrap().entries;
    let press = |vote| PostEdit::Vote { vote };

    let shown = o.edit_post(&post, press(Some(Vote::Up))).await;
    assert!(shown.posts[0].learning);
    let lesson = learned().await.lesson.unwrap();
    assert_eq!(lesson.text, "More about Looked");
    assert_eq!(memory()[0].evidence.len(), 1);

    o.edit_post(&post, press(Some(Vote::Down))).await;
    let lesson = learned().await.lesson.unwrap();
    assert_eq!(lesson.text, "Less about Looked");
    assert_eq!(memory().len(), 1, "the changed vote replaces its line");

    let record = ContextRecord::ProjectItem {
        version: 1,
        context_id: "ctx".into(),
        label: "Looked".into(),
        item: ProjectItemKind::Post,
        id: post.post_id.to_string(),
        thread_id: None,
        text: post.title.clone(),
    };
    let message = MessageSendParams {
        follow_up: None,
        thread_id: o.project.clone(),
        client_msg_id: ClientMsgId::new(),
        text: format!("{} Only when it is new", record.reference()),
        title_seed: None,
        fresh_context: false,
        context: Some(MessageContext::new(vec![record])),
        attachments: Vec::new(),
    };
    ask::<MessageSend>(&o.engine, &message).await.unwrap();
    let lesson = learned().await.lesson.unwrap();
    assert_eq!(lesson.text, "Told: Only when it is new");
    assert!(lesson.told);
    assert_eq!(memory().len(), 1);

    let gone = o.edit_post(&post, press(None)).await;
    assert!(gone.posts[0].lesson.is_none());
    assert!(memory().is_empty());
    assert!(o.engine.store().forgotten(&o.project).unwrap().is_empty());
}
