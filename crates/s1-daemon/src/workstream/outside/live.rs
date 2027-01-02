use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use s1_protocol::ids::ThreadId;
use s1_protocol::model::{AgentKind, now_ms};
use s1_protocol::workstream::card::{Subject, publisher};
use s1_protocol::workstream::watch::{WatchKind, WatchOrigin};
use s1_provider::shell_env::{fix_path, inherited};
use s1_provider::{AgentRegistry, AgentSpec};
use serde_json::{Value, json};
use tempfile::TempDir;

use super::{DAY, LOOK_BACK, Place, online, subjects, watch};
use crate::agent::launcher::Launcher;
use crate::engine::{DaemonPaths, Engine};
use crate::store::fixtures::{make_project, new_thread};
use crate::store::{NewThread, NewWatch, Store};

fn setting(name: &str) -> Option<String> {
    std::env::var(name).ok()
}

async fn engine(agent: &str, home: PathBuf) -> Arc<Engine> {
    let registry = match agent {
        "codex" => {
            AgentRegistry::empty().with(AgentSpec::new("codex", "Codex", AgentKind::Codex, "codex"))
        }
        _ => AgentRegistry::empty().with(AgentSpec::new(
            "claude",
            "Claude Code",
            AgentKind::Claude,
            "claude",
        )),
    };
    let launcher = Launcher::new(registry, fix_path(inherited()))
        .with_provider(
            AgentKind::Claude,
            Arc::new(s1_claude::ClaudeProvider::new()),
        )
        .with_provider(AgentKind::Codex, Arc::new(s1_codex::CodexProvider::new()));
    let store = Arc::new(Store::open_in_memory().unwrap());
    let engine = Engine::new(store, Arc::new(launcher), "online");
    engine.set_paths(DaemonPaths {
        home,
        ..Default::default()
    });
    engine.refresh_agents().await;
    engine
}

struct Live {
    engine: Arc<Engine>,
    agent: String,
    out: PathBuf,
    project: ThreadId,
    _home: TempDir,
}

impl Live {
    async fn new() -> Self {
        let out = setting("S1_ONLINE_OUT").expect("S1_ONLINE_OUT names the result file");
        let repo = setting("S1_ONLINE_REPO").expect("S1_ONLINE_REPO names a checkout");
        let agent = setting("S1_ONLINE_AGENT").unwrap_or_else(|| "claude".into());
        let home = tempfile::tempdir().unwrap();
        let engine = engine(&agent, home.path().to_owned()).await;
        let store = engine.store();
        let place = store.create_project(&repo, "checkout", None, 1).unwrap();
        let lead = NewThread {
            title: "Project".into(),
            ..new_thread(place.project_id)
        };
        let project = store.create_thread(lead, now_ms()).unwrap().thread_id;
        make_project(store, &project);
        for name in setting("S1_ONLINE_PEERS").unwrap_or_default().split(',') {
            let peer = NewWatch {
                repository: Some(name),
                ..watch(WatchKind::Peer, WatchOrigin::Added, now_ms() - LOOK_BACK)
            };
            store.add_watch(&project, &peer, 1).unwrap();
        }
        Self {
            engine,
            agent,
            out: out.into(),
            project,
            _home: home,
        }
    }

    fn feeds(&self) -> Vec<String> {
        let watches = self.engine.store().watches(&self.project).unwrap();
        watches
            .into_iter()
            .filter_map(|stored| stored.watch.address)
            .collect()
    }

    fn save(&self, lines: &[Value]) {
        let lines: Vec<String> = lines.iter().map(ToString::to_string).collect();
        std::fs::write(
            &self.out,
            lines.join(
                "
",
            ),
        )
        .unwrap();
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "searches the web with the locally installed claude or codex and uses its plan"]
async fn a_project_looks_online_for_some_days() {
    let live = Live::new().await;
    let (engine, id, agent) = (&live.engine, &live.project, &live.agent);
    let store = engine.store();
    let rounds: i64 = setting("S1_ONLINE_ROUNDS").map_or(1, |n| n.parse().unwrap());
    let project = store.thread(id).unwrap();
    let place = Place::of(engine, id).await.unwrap();
    let now = now_ms();
    let started = Instant::now();
    subjects::decide(engine, &project, &place, now)
        .await
        .unwrap();
    let followed: Vec<Subject> = store.subjects(id).unwrap().unwrap();
    let mut lines = vec![json!({
        "agent": agent, "seconds": started.elapsed().as_secs(), "subjects": followed, "feeds": live.feeds()
    })];
    let mut sites: Vec<String> = Vec::new();
    for round in 0..rounds {
        let mut read: Vec<String> = live
            .feeds()
            .iter()
            .filter_map(|url| Some(publisher(url)?.url))
            .collect();
        read.extend(sites.iter().cloned());
        let read: Vec<&str> = read.iter().map(String::as_str).collect();
        let started = Instant::now();
        let looked = online::look(engine, id, &followed, &read, now + round * DAY).await;
        let line = match looked {
            Ok(looked) => {
                let found: Vec<_> = looked
                    .found
                    .iter()
                    .map(|found| json!({ "topic": found.topic, "title": found.news.title, "url": found.news.url }))
                    .collect();
                sites.extend(
                    looked
                        .found
                        .iter()
                        .filter_map(|found| Some(publisher(&found.news.url)?.url)),
                );
                json!({
                    "agent": agent, "round": round + 1, "seconds": started.elapsed().as_secs(),
                    "tokens": looked.tokens, "searches": looked.searches, "found": found,
                    "closed": looked.closed, "feeds": live.feeds()
                })
            }
            Err(silence) => {
                json!({ "agent": agent, "round": round + 1, "failed": format!("{silence:?}") })
            }
        };
        println!("{line}");
        lines.push(line);
        live.save(&lines);
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "reads public sources and searches the web with the locally installed claude or codex"]
async fn a_project_looks_at_every_source_once() {
    let live = Live::new().await;
    let store = live.engine.store();
    let now = now_ms();
    store.mark_looked_around(&live.project, now).unwrap();
    let started = Instant::now();
    live.engine.look_outside(now).await.unwrap();
    let posts = store.outside_posts(&live.project).unwrap();
    let mut lines = vec![json!({
        "agent": live.agent, "seconds": started.elapsed().as_secs(), "posts": posts.len(),
        "subjects": store.subjects(&live.project).unwrap(), "feeds": live.feeds()
    })];
    let feed = store.newest_posts(&live.project, 50).unwrap();
    lines.extend(feed.into_iter().map(|stored| {
        let post = stored.post;
        json!({
            "title": post.title, "body": post.body, "topic": post.context.topic,
            "url": post.context.address(), "card": post.context.card, "basis": post.context.basis
        })
    }));
    live.save(&lines);
}
