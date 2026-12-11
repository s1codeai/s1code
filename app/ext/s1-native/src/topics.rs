use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap};
use std::hash::Hash;

use nsh_core::element::CallbackArgs;
use nsh_core::prelude::*;
use s1_client_core::FrameChange;
use s1_client_core::project_grouping::{ProjectMember, build_project_groups};
use s1_protocol::ids::{ItemId, ThreadId};
use s1_protocol::settings::Settings;

use crate::bridge::Bridge;
use crate::codes::ItemUpdateKind;
use crate::live;
use crate::state::{LOCAL, STATE, with_store};
use crate::steward::{self, ProposalView, StewardDigestView, StewardSummaryView};
use crate::updates::{self, UpdatesView};
use crate::view::env::{
    self, AgentView, EnvironmentView, ProjectGroupView, ProjectView, SettingsView,
};
use crate::view::item::{self, ItemUpdate, ItemView};
use crate::view::schedule::{self, ScheduledTaskView};
use crate::view::thread::{self, ApprovalView, ThreadView, TurnView};
use crate::workbench::{GitActionProgressView, GitAutoPullView};
use crate::worktree::{WorktreeCleanupReportView, WorktreeDiskPressureView};

pub struct Keyed<K, T> {
    next: u64,
    items: HashMap<K, Vec<(u64, Callback<T>)>>,
}

impl<K, T> Default for Keyed<K, T> {
    fn default() -> Self {
        Keyed {
            next: 0,
            items: HashMap::new(),
        }
    }
}

impl<K: Eq + Hash + Clone, T: CallbackArgs + Clone + 'static> Keyed<K, T> {
    fn add(&mut self, key: K, listener: Callback<T>) -> u64 {
        self.next += 1;
        self.items
            .entry(key)
            .or_default()
            .push((self.next, listener));
        self.next
    }

    fn remove(&mut self, key: &K, id: u64) {
        if let Some(list) = self.items.get_mut(key) {
            list.retain(|(entry, _)| *entry != id);
            if list.is_empty() {
                self.items.remove(key);
            }
        }
    }

    fn keys(&self) -> impl Iterator<Item = &K> {
        self.items.keys()
    }

    fn has(&self, key: &K) -> bool {
        self.items.contains_key(key)
    }

    fn post(&self, key: &K, value: &T) {
        if let Some(list) = self.items.get(key) {
            for (_, listener) in list {
                listener.post(value.clone());
            }
        }
    }
}

pub type ThreadKey = (String, String);

#[derive(Default)]
pub struct Subscribers {
    pub environments: Keyed<(), Vec<EnvironmentView>>,
    pub updates: Keyed<(), UpdatesView>,
    pub projects: Keyed<String, Vec<ProjectView>>,
    pub threads: Keyed<String, Vec<ThreadView>>,
    pub agents: Keyed<String, Vec<AgentView>>,
    pub scheduled_tasks: Keyed<String, Vec<ScheduledTaskView>>,
    pub settings: Keyed<String, SettingsView>,
    pub worktrees: Keyed<String, Option<WorktreeCleanupReportView>>,
    pub disk_pressure: Keyed<String, Option<WorktreeDiskPressureView>>,
    pub approvals: Keyed<(), Vec<ApprovalView>>,
    pub items: Keyed<ThreadKey, Vec<String>>,
    pub turns: Keyed<ThreadKey, Vec<TurnView>>,
    pub git_progress: Keyed<ThreadKey, Vec<GitActionProgressView>>,
    pub git_auto_pull: Keyed<String, GitAutoPullView>,
    pub item: Keyed<ThreadKey, ItemUpdate>,
    pub stewards: Keyed<String, Vec<StewardSummaryView>>,
    pub steward_digest: Keyed<String, StewardDigestView>,
    pub steward_proposal: Keyed<String, ProposalView>,
}

thread_local! {
    static SUBSCRIBERS: RefCell<Subscribers> = RefCell::new(Subscribers::default());
}

pub fn listen<K, T>(
    topic: fn(&mut Subscribers) -> &mut Keyed<K, T>,
    key: K,
    listener: Callback<T>,
) -> Stop
where
    K: Eq + Hash + Clone + 'static,
    T: CallbackArgs + Clone + 'static,
{
    let id = SUBSCRIBERS.with_borrow_mut(|s| topic(s).add(key.clone(), listener));
    Stop::new(move || SUBSCRIBERS.with_borrow_mut(|s| topic(s).remove(&key, id)))
}

pub fn listen_items(key: ThreadKey, listener: Callback<Vec<String>>) -> Stop {
    listen_thread(|s| &mut s.items, key, listener)
}

pub fn listen_git_progress(key: ThreadKey, listener: Callback<Vec<GitActionProgressView>>) -> Stop {
    listen_thread(|s| &mut s.git_progress, key, listener)
}

fn listen_thread<T: CallbackArgs + Clone + 'static>(
    topic: fn(&mut Subscribers) -> &mut Keyed<ThreadKey, T>,
    key: ThreadKey,
    listener: Callback<T>,
) -> Stop {
    let (first, id) = SUBSCRIBERS.with_borrow_mut(|s| {
        let first = !s.items.has(&key) && !s.git_progress.has(&key);
        (first, topic(s).add(key.clone(), listener))
    });
    if first {
        live::watch(&key.0, &key.1);
    }
    Stop::new(move || {
        let last = SUBSCRIBERS.with_borrow_mut(|s| {
            topic(s).remove(&key, id);
            !s.items.has(&key) && !s.git_progress.has(&key)
        });
        if last {
            live::unwatch(&key.0, &key.1);
        }
    })
}

pub fn watched_threads(env_id: &str) -> Vec<String> {
    SUBSCRIBERS.with_borrow(|s| {
        s.items
            .keys()
            .chain(s.git_progress.keys())
            .filter(|(id, _)| id == env_id)
            .map(|(_, id)| id.clone())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect()
    })
}

fn post<K, T>(topic: fn(&Subscribers) -> &Keyed<K, T>, key: &K, value: &T)
where
    K: Eq + Hash + Clone,
    T: CallbackArgs + Clone + 'static,
{
    SUBSCRIBERS.with_borrow(|s| topic(s).post(key, value));
}

pub fn environment_list() -> Vec<EnvironmentView> {
    STATE.with_borrow(|s| {
        let mut views = Vec::new();
        if crate::live::local_environment_enabled() {
            let mut view = env::environment(
                LOCAL,
                s.slots
                    .get(LOCAL)
                    .map(|live| &live.link)
                    .unwrap_or(&s1_client_core::Link::Connecting),
            );
            view.pinned = s.local_pinned;
            view.restore_error = s.restore_error;
            if let Some(hello) = &s.primary {
                let local = s.slots.get(LOCAL);
                view.advertised_label = hello.daemon_name.clone();
                view.label = hello.daemon_name.clone();
                if local.is_some_and(|live| live.link == s1_client_core::Link::Online) {
                    view.rename_blocked = env::rename_blocked(
                        s1_client_core::net::remote::RenameAccess::connected(hello),
                    );
                }
                view.server_version = Some(hello.daemon_version.clone());
            }
            views.push(view);
        }
        views.extend(
            s.slots.iter().filter_map(|(id, live)| {
                live.remote.as_ref().map(|r| env::remote_environment(id, r))
            }),
        );
        s1_client_core::net::remote::order_pinned_first(&mut views, |v| v.pinned);
        views
    })
}

pub fn project_list(env_id: &str) -> Vec<ProjectView> {
    with_store(env_id, |s| {
        s.env()
            .projects()
            .map(|p| env::project(env_id, p, s.env().project_clone(&p.project_id)))
            .collect()
    })
    .unwrap_or_default()
}

pub fn project_groups() -> Vec<ProjectGroupView> {
    STATE.with_borrow(|state| {
        let primary = state.slots.get_key_value(LOCAL);
        let others = state
            .slots
            .iter()
            .filter(|(env_id, _)| env_id.as_str() != LOCAL);
        let groups = build_project_groups(
            primary
                .into_iter()
                .chain(others)
                .flat_map(|(env_id, slot)| {
                    slot.store
                        .env()
                        .projects()
                        .filter(|project| !project.is_scratch())
                        .map(|project| ProjectMember { env_id, project })
                }),
            LOCAL,
        );
        let view = |member: ProjectMember<'_>| {
            let clone = state
                .slots
                .get(member.env_id)
                .and_then(|slot| slot.store.env().project_clone(&member.project.project_id));
            env::project(member.env_id, member.project, clone)
        };
        groups
            .into_iter()
            .map(|group| ProjectGroupView {
                key: group.key,
                name: group.name.to_owned(),
                representative: view(group.representative),
                members: group.members.into_iter().map(view).collect(),
                targets: group.targets.into_iter().map(view).collect(),
            })
            .collect()
    })
}

pub fn thread_list(env_id: &str) -> Vec<ThreadView> {
    with_store(env_id, |s| {
        let counts = s.env().worktree_member_counts();
        let mut list: Vec<ThreadView> = s
            .env()
            .threads()
            .map(|t| {
                let members = t
                    .worktree_path
                    .as_deref()
                    .and_then(|path| counts.get(path))
                    .copied()
                    .unwrap_or_default();
                thread::thread(env_id, t, s.status(t), members)
            })
            .collect();
        list.sort_by(|a, b| b.updated_at.total_cmp(&a.updated_at));
        list
    })
    .unwrap_or_default()
}

pub fn agent_list(env_id: &str) -> Vec<AgentView> {
    with_store(env_id, |s| {
        s.env().agents().iter().map(env::agent).collect()
    })
    .unwrap_or_default()
}

pub fn scheduled_task_list(env_id: &str) -> Vec<ScheduledTaskView> {
    with_store(env_id, |s| {
        let mut list: Vec<ScheduledTaskView> = s
            .env()
            .scheduled_tasks()
            .map(|task| schedule::scheduled_task(env_id, task))
            .collect();
        list.sort_by(|a, b| {
            a.created_at
                .total_cmp(&b.created_at)
                .then_with(|| a.title.cmp(&b.title))
                .then_with(|| a.task_id.cmp(&b.task_id))
        });
        list
    })
    .unwrap_or_default()
}

pub fn settings_view(env_id: &str) -> SettingsView {
    with_store(env_id, |s| env::settings(s.env().settings()))
        .unwrap_or_else(|| env::settings(&Settings::default()))
}

pub fn approval_list() -> Vec<ApprovalView> {
    STATE.with_borrow(|s| {
        let mut rows: Vec<_> = s
            .slots
            .iter()
            .flat_map(|(id, live)| {
                live.store
                    .env()
                    .permissions()
                    .map(move |p| thread::approval(id, p))
            })
            .collect();
        rows.sort_by(|a, b| a.created_at.total_cmp(&b.created_at));
        rows
    })
}

pub fn item_ids(env_id: &str, thread_id: &str) -> Vec<String> {
    with_store(env_id, |s| {
        s.thread(&ThreadId::from_raw(thread_id))
            .map(|t| t.item_ids().iter().map(ToString::to_string).collect())
            .unwrap_or_default()
    })
    .unwrap_or_default()
}

pub fn turn_list(env_id: &str, thread_id: &str) -> Vec<TurnView> {
    with_store(env_id, |s| {
        s.thread(&ThreadId::from_raw(thread_id))
            .map(|t| t.turns().to_vec().bridge())
            .unwrap_or_default()
    })
    .unwrap_or_default()
}

pub fn git_progress_list(env_id: &str, thread_id: &str) -> Vec<GitActionProgressView> {
    with_store(env_id, |s| {
        s.thread(&ThreadId::from_raw(thread_id))
            .map(|t| t.git_progress().map(Into::into).collect())
            .unwrap_or_default()
    })
    .unwrap_or_default()
}

pub fn item_view(env_id: &str, item_id: &str) -> Option<ItemView> {
    with_store(env_id, |s| {
        s.find_item(&ItemId::from_raw(item_id))
            .map(|(_, item)| item::item(item))
    })
    .flatten()
}

fn cleanup_report(env_id: &str) -> Option<WorktreeCleanupReportView> {
    with_store(env_id, |store| store.env().worktree_cleanup().cloned())
        .flatten()
        .map(Into::into)
}

fn disk_pressure(env_id: &str) -> Option<WorktreeDiskPressureView> {
    with_store(env_id, |store| store.env().disk_pressure().cloned())
        .flatten()
        .map(Into::into)
}

pub fn steward_list(env_id: &str) -> Vec<StewardSummaryView> {
    with_store(env_id, |store| {
        store
            .env()
            .stewards()
            .map(|item| steward::summary(env_id, item.clone()))
            .collect()
    })
    .unwrap_or_default()
}

pub fn post_environments() {
    post(|s| &s.environments, &(), &environment_list());
    updates::changed();
}

pub fn post_updates() {
    post(|s| &s.updates, &(), &updates::view());
}

fn post_thread(env_id: &str, thread_id: &ThreadId, ids: Vec<String>, turns: Vec<TurnView>) {
    let key = (env_id.to_owned(), thread_id.to_string());
    post(|s| &s.items, &key, &ids);
    post(|s| &s.turns, &key, &turns);
    post(
        |s| &s.git_progress,
        &key,
        &git_progress_list(env_id, thread_id.as_str()),
    );
}

fn publish_all(env_id: &str) {
    let env_key = env_id.to_owned();
    let projects = project_list(env_id);
    let threads = thread_list(env_id);
    let agents = agent_list(env_id);
    let scheduled_tasks = scheduled_task_list(env_id);
    let settings = settings_view(env_id);
    let approvals = approval_list();
    let stewards = steward_list(env_id);
    post_environments();
    post(|s| &s.projects, &env_key, &projects);
    post(|s| &s.threads, &env_key, &threads);
    post(|s| &s.agents, &env_key, &agents);
    post(|s| &s.scheduled_tasks, &env_key, &scheduled_tasks);
    post(|s| &s.settings, &env_key, &settings);
    post(|s| &s.worktrees, &env_key, &cleanup_report(env_id));
    post(|s| &s.disk_pressure, &env_key, &disk_pressure(env_id));
    post(|s| &s.stewards, &env_key, &stewards);
    post(|s| &s.approvals, &(), &approvals);
    for thread_id in previous_threads(env_id) {
        let ids = item_ids(env_id, thread_id.as_str());
        let turns = turn_list(env_id, thread_id.as_str());
        post_thread(env_id, &thread_id, ids, turns);
    }
}

pub fn publish_reset(env_id: &str, previous: Vec<ThreadId>) {
    for thread_id in previous {
        post_thread(env_id, &thread_id, Vec::new(), Vec::new());
    }
    publish_all(env_id);
}

pub fn previous_threads(env_id: &str) -> Vec<ThreadId> {
    with_store(env_id, |s| s.thread_ids().cloned().collect()).unwrap_or_default()
}

fn item_update(env_id: &str, change: &FrameChange, item_id: &ItemId) -> ItemUpdate {
    match change.delta(item_id) {
        Some(text) => ItemUpdate {
            kind: ItemUpdateKind::Append,
            item: None,
            text: text.to_owned(),
        },
        None => ItemUpdate {
            kind: ItemUpdateKind::Full,
            item: item_view(env_id, item_id.as_str()),
            text: String::new(),
        },
    }
}

fn publish_items(env_id: &str, change: &FrameChange) {
    for (thread_id, thread_change) in &change.threads {
        let key = (env_id.to_owned(), thread_id.to_string());
        if thread_change.list_changed {
            post(|s| &s.items, &key, &item_ids(env_id, thread_id.as_str()));
        }
        if thread_change.turns_changed {
            post(|s| &s.turns, &key, &turn_list(env_id, thread_id.as_str()));
        }
        if thread_change.git_progress_changed {
            post(
                |s| &s.git_progress,
                &key,
                &git_progress_list(env_id, thread_id.as_str()),
            );
        }
        for item_id in &thread_change.items {
            let item_key = (env_id.to_owned(), item_id.to_string());
            if SUBSCRIBERS.with_borrow(|s| s.item.has(&item_key)) {
                post(
                    |s| &s.item,
                    &item_key,
                    &item_update(env_id, change, item_id),
                );
            }
        }
    }
}

pub fn publish(env_id: &str, change: &FrameChange) {
    let env_key = env_id.to_owned();
    if change.env.projects {
        post(|s| &s.projects, &env_key, &project_list(env_id));
    }
    if change.env.thread_list || !change.env.threads.is_empty() {
        post(|s| &s.threads, &env_key, &thread_list(env_id));
    }
    if change.env.agents {
        post(|s| &s.agents, &env_key, &agent_list(env_id));
    }
    if change.env.scheduled_tasks {
        post(
            |s| &s.scheduled_tasks,
            &env_key,
            &scheduled_task_list(env_id),
        );
    }
    if change.env.settings {
        if env_id == LOCAL {
            STATE.with_borrow_mut(|s| {
                if let Some(hello) = &mut s.primary
                    && let Some(machine) = &hello.machine_label
                    && let Some(local) = s.slots.get(LOCAL)
                {
                    hello.daemon_name = local
                        .store
                        .env()
                        .settings()
                        .environment_label(machine)
                        .to_owned();
                }
            });
            post_environments();
        }
        post(|s| &s.settings, &env_key, &settings_view(env_id));
    }
    if change.env.worktrees {
        post(|s| &s.worktrees, &env_key, &cleanup_report(env_id));
    }
    if change.env.disk_pressure {
        post(|s| &s.disk_pressure, &env_key, &disk_pressure(env_id));
    }
    if change.env.stewards {
        post(|s| &s.stewards, &env_key, &steward_list(env_id));
    }
    for digest in &change.env.steward_digests {
        post(
            |s| &s.steward_digest,
            &env_key,
            &steward::digest(env_id, digest.clone()),
        );
    }
    for proposal in &change.env.steward_proposals {
        post(
            |s| &s.steward_proposal,
            &env_key,
            &steward::proposal(env_id, proposal.clone()),
        );
    }
    for (project_id, result) in &change.env.auto_pulls {
        post(
            |s| &s.git_auto_pull,
            &env_key,
            &GitAutoPullView {
                project_id: project_id.to_string(),
                result: result.clone().into(),
            },
        );
    }
    if change.env.permissions || change.threads.iter().any(|(_, c)| c.permissions_changed) {
        post(|s| &s.approvals, &(), &approval_list());
    }
    if change.env.agents
        || change.env.daemon_update
        || change.env.thread_list
        || !change.env.threads.is_empty()
    {
        updates::changed();
    }
    publish_items(env_id, change);
}
