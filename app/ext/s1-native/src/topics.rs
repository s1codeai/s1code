use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::hash::Hash;

use nsh_core::element::CallbackArgs;
use nsh_core::prelude::*;
use s1_client_core::project_grouping::{ProjectMember, build_project_groups};
use s1_client_core::thread::TimelineEdit;
use s1_client_core::{EnvChange, FrameChange, ThreadChange};
use s1_protocol::ids::{ItemId, ThreadId};
use s1_protocol::settings::Settings;

use crate::bridge::{ActionResult, Bridge};
use crate::codes::FailureCode;
use crate::host::HostPressureView;
use crate::live;
use crate::state::{LOCAL, STATE, with_store};
use crate::updates::{self, UpdatesView};
use crate::uploads::{self, UploadView};
use crate::view::env::{
    self, AgentView, EnvironmentView, ProjectGroupView, ProjectView, SettingsView,
};
use crate::view::item::{self, ItemAppend, ItemLayout, ItemSnapshot, ItemView};
use crate::view::thread::{self, ApprovalView, ThreadListUpdate, ThreadView, TurnView};
use crate::workbench::{GitActionProgressView, GitAutoPullView};
use crate::workstream::{self, WorkstreamBookView};
use crate::worktree::WorktreeCleanupReportView;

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
    pub(crate) fn add(&mut self, key: K, listener: Callback<T>) -> u64 {
        self.next += 1;
        self.items
            .entry(key)
            .or_default()
            .push((self.next, listener));
        self.next
    }

    pub(crate) fn remove(&mut self, key: &K, id: u64) {
        if let Some(list) = self.items.get_mut(key) {
            list.retain(|(entry, _)| *entry != id);
            if list.is_empty() {
                self.items.remove(key);
            }
        }
    }

    pub(crate) fn keys(&self) -> impl Iterator<Item = &K> {
        self.items.keys()
    }

    pub(crate) fn has(&self, key: &K) -> bool {
        self.items.contains_key(key)
    }

    pub(crate) fn post(&self, key: &K, build: impl FnOnce() -> T) {
        let Some(((_, last), others)) = self.items.get(key).and_then(|list| list.split_last())
        else {
            return;
        };
        let value = build();
        for (_, listener) in others {
            listener.post(value.clone());
        }
        last.post(value);
    }
}

pub type ThreadKey = (String, String);

#[derive(Default)]
pub struct Subscribers {
    pub environments: Keyed<(), Vec<EnvironmentView>>,
    pub updates: Keyed<(), UpdatesView>,
    pub projects: Keyed<String, Vec<ProjectView>>,
    pub threads: Keyed<String, ThreadListUpdate>,
    pub agents: Keyed<String, Vec<AgentView>>,
    pub settings: Keyed<String, SettingsView>,
    pub review_guides: Keyed<String, crate::review_guide::GuideRunsView>,
    pub worktrees: Keyed<String, Option<WorktreeCleanupReportView>>,
    pub host_pressure: Keyed<String, Option<HostPressureView>>,
    pub approvals: Keyed<(), Vec<ApprovalView>>,
    pub items: Keyed<ThreadKey, TimelineUpdate>,
    pub thread_errors: Keyed<ThreadKey, FailureCode>,
    pub git_progress: Keyed<ThreadKey, Vec<GitActionProgressView>>,
    pub git_auto_pull: Keyed<String, GitAutoPullView>,
    pub workstreams: Keyed<ThreadKey, WorkstreamBookView>,
    pub upload: Keyed<String, UploadView>,
    pub drafts: Keyed<(), bool>,
    pub asset_resets: Keyed<String, bool>,
    pub delivery_failures: Keyed<(), DeliveryFailure>,
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct DeliveryFailure {
    pub env_id: String,
    pub thread_id: String,
    pub result: ActionResult,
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

pub fn listen_items(key: ThreadKey, listener: Callback<TimelineUpdate>) -> Stop {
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

pub fn is_watched(env_id: &str, thread_id: &str) -> bool {
    let key = (env_id.to_owned(), thread_id.to_owned());
    SUBSCRIBERS.with_borrow(|s| s.items.has(&key) || s.git_progress.has(&key))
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

fn post<K, T>(topic: fn(&Subscribers) -> &Keyed<K, T>, key: &K, build: impl FnOnce() -> T)
where
    K: Eq + Hash + Clone,
    T: CallbackArgs + Clone + 'static,
{
    SUBSCRIBERS.with_borrow(|s| topic(s).post(key, build));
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
                view.machine_id.clone_from(&hello.environment_id);
                view.thread_handoff = hello.capabilities.thread_handoff;
                let local = s.slots.get(LOCAL);
                if let Some(access) = hello.forge_access {
                    view.manage_links = access.manage_links;
                    view.source_control_write = access.source_control;
                    view.watch_pull_requests = access.manage_links;
                }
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
    thread_update(env_id, None).threads
}

fn thread_update(env_id: &str, change: Option<&EnvChange>) -> ThreadListUpdate {
    let changed = change.filter(|change| !change.reset_threads);
    let mut removed = Vec::new();
    let threads = with_store(env_id, |store| {
        let env = store.env();
        let mut rows: Vec<_> = match changed {
            Some(change) => change
                .threads
                .iter()
                .filter_map(|id| {
                    let row = env.thread(id);
                    if row.is_none() {
                        removed.push(id.to_string());
                    }
                    row
                })
                .collect(),
            None => env.threads().collect(),
        };
        rows.sort_unstable_by(|a, b| {
            (b.updated_at as f64)
                .total_cmp(&(a.updated_at as f64))
                .then_with(|| a.thread_id.cmp(&b.thread_id))
        });
        rows.into_iter()
            .map(|t| {
                let members = t
                    .worktree_path
                    .as_deref()
                    .and_then(|path| env.worktree_member_counts().get(path))
                    .copied()
                    .unwrap_or_default();
                let mut view = thread::thread(env_id, &env.preview(t), store.status(t), members);
                view.configuring = env.configuring(&t.thread_id);
                view
            })
            .collect()
    });
    ThreadListUpdate {
        reset: changed.is_none() || threads.is_none(),
        threads: threads.unwrap_or_default(),
        removed,
    }
}

pub fn agent_list(env_id: &str) -> Vec<AgentView> {
    with_store(env_id, |s| {
        s.env().agents().iter().map(env::agent).collect()
    })
    .unwrap_or_default()
}

pub fn post_projects(env_id: &str) {
    post(|s| &s.projects, &env_id.to_owned(), || project_list(env_id));
}

pub fn post_settings(env_id: &str) {
    if follow_name(env_id).is_some() {
        post_environments();
    }
    post(
        |s| &s.settings,
        &env_id.to_owned(),
        || settings_view(env_id),
    );
}

pub fn post_providers(env_id: &str) {
    post_settings(env_id);
    post(|s| &s.agents, &env_id.to_owned(), || agent_list(env_id));
    updates::changed();
}

fn follow_name(env_id: &str) -> Option<()> {
    STATE.with_borrow_mut(|s| {
        let slot = s.slots.get_mut(env_id)?;
        let hello = match &slot.remote {
            Some(entry) => entry.status.hello.as_deref(),
            None => s.primary.as_ref(),
        };
        let machine = hello?.machine_label.as_ref()?;
        let name = slot
            .store
            .env()
            .settings()
            .environment_label(machine)
            .to_owned();
        let shown = match &mut slot.remote {
            Some(entry) => &mut entry.label,
            None => &mut s.primary.as_mut()?.daemon_name,
        };
        (*shown != name).then(|| *shown = name)
    })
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

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct TimelineUpdate {
    pub read: bool,
    pub items: Option<Vec<ItemLayout>>,
    pub updated: Vec<ItemLayout>,
    pub appends: Vec<ItemAppend>,
    pub seq: f64,
    pub insert_at: Option<u32>,
    pub replace_tail: bool,
    pub turns: Option<Vec<TurnView>>,
    pub turns_from: Option<u32>,
    pub queued: Option<Vec<ItemView>>,
}

pub fn open_items(env_id: &str, thread_id: &str) -> TimelineUpdate {
    let key = (env_id.to_owned(), thread_id.to_owned());
    let id = ThreadId::from_raw(thread_id);
    if !SUBSCRIBERS.with_borrow(|s| s.items.has(&key)) {
        live::with_live(env_id, |live| live.store.open_timeline(&id));
    }
    timeline_update(env_id, &id, None)
}

fn timeline_update(env_id: &str, own: &ThreadId, change: Option<&ThreadChange>) -> TimelineUpdate {
    with_store(env_id, |store| {
        let thread = store.thread(own)?;
        let visible = thread.visible_ids();
        let edit = change.and_then(|c| c.edit.as_ref()).and_then(|edit| {
            let (range, replace_tail) = match edit {
                TimelineEdit::Insert(range) => (range.clone(), false),
                TimelineEdit::ReplaceTail(start) => (*start..visible.len(), true),
                TimelineEdit::Outbox => (visible.len()..visible.len(), true),
            };
            Some((
                u32::try_from(range.start).ok()?,
                visible.get(range)?,
                replace_tail,
            ))
        });
        let layout = |id: &ItemId| {
            thread
                .item(id)
                .or_else(|| Some(thread.outbox.item(id, uploads::held)?.item))
                .map(|item| item::layout(own.as_str(), item))
        };
        let items = change.is_none_or(|c| c.list_changed).then(|| {
            let (_, ids, tail) = edit.unwrap_or((0, visible, true));
            let mut rows: Vec<_> = ids.iter().filter_map(layout).collect();
            if tail {
                rows.extend(thread.outbox.ids().filter_map(layout));
            }
            rows
        });
        let mut update = TimelineUpdate {
            read: thread.is_read(),
            items,
            seq: thread.last_seq as f64,
            insert_at: edit.map(|(at, _, _)| at),
            replace_tail: edit.is_some_and(|(_, _, tail)| tail),
            queued: change.is_none_or(|c| c.queue_changed).then(|| {
                let queued = thread.queued_messages();
                queued.iter().map(|m| item::item(env_id, m)).collect()
            }),
            ..Default::default()
        };
        if let Some(start) = change.map_or(Some(0), |c| c.turns_from) {
            let visible = thread.visible_turns();
            let hidden = thread.turns().len() - visible.len();
            let offset = start.saturating_sub(hidden);
            update.turns_from = u32::try_from(offset).ok().filter(|&i| i != 0);
            update.turns = Some(
                visible[update.turns_from.unwrap_or_default() as usize..]
                    .to_vec()
                    .bridge(),
            );
        }
        if let Some(change) = change.filter(|c| !c.list_changed || edit.is_some()) {
            let included: HashSet<_> = update
                .items
                .iter()
                .flatten()
                .map(|row| row.item_id.as_str())
                .collect();
            let deltas: HashMap<_, _> = change
                .deltas
                .iter()
                .map(|d| (&d.item_id, &d.text))
                .collect();
            for item_id in &change.items {
                if included.contains(item_id.as_str()) {
                    continue;
                }
                if let Some(&text) = deltas.get(item_id) {
                    update.appends.push(ItemAppend {
                        item_id: item_id.to_string(),
                        text: text.clone(),
                    });
                } else if let Some(row) = layout(item_id) {
                    update.updated.push(row);
                }
            }
        }
        Some(update)
    })
    .flatten()
    .unwrap_or_else(empty_timeline)
}

fn empty_timeline() -> TimelineUpdate {
    TimelineUpdate {
        items: Some(Vec::new()),
        turns: Some(Vec::new()),
        queued: Some(Vec::new()),
        ..Default::default()
    }
}

pub fn git_progress_list(env_id: &str, thread_id: &str) -> Vec<GitActionProgressView> {
    with_store(env_id, |s| {
        s.thread(&ThreadId::from_raw(thread_id))
            .map(|t| t.git_progress().map(Into::into).collect())
            .unwrap_or_default()
    })
    .unwrap_or_default()
}

pub fn secret_fields(
    env_id: &str,
    thread_id: &ThreadId,
    item_id: &ItemId,
) -> Option<Option<Vec<s1_protocol::item::SecretField>>> {
    with_store(env_id, |s| {
        let item = s1_client_core::ask::input_of(s.thread(thread_id)?.item(item_id)?);
        if let s1_protocol::item::ItemBody::SecretRequest { fields, .. } = &item.body {
            Some(fields.clone())
        } else {
            None
        }
    })
    .flatten()
}

pub fn item_snapshot(env_id: &str, thread_id: &ThreadId, item_id: &ItemId) -> Option<ItemSnapshot> {
    with_store(env_id, |s| {
        let thread = s.thread(thread_id)?;
        let item = if let Some(pending) = thread.outbox.item(item_id, uploads::held) {
            let failure = pending
                .failure
                .map(|error| crate::actions::failed(error.clone().into()));
            ItemView {
                delivery: Some(pending.delivery.into()),
                failure: failure.as_ref().and_then(|result| result.code),
                failure_detail: failure.and_then(|result| result.detail),
                ..item::item(env_id, pending.item)
            }
        } else {
            item::item(env_id, thread.item(item_id)?)
        };
        Some(ItemSnapshot {
            item,
            seq: thread.last_seq as f64,
        })
    })
    .flatten()
}

#[cfg(test)]
pub fn item_view(env_id: &str, thread_id: &ThreadId, item_id: &ItemId) -> Option<ItemView> {
    item_snapshot(env_id, thread_id, item_id).map(|snapshot| snapshot.item)
}

fn cleanup_report(env_id: &str) -> Option<WorktreeCleanupReportView> {
    with_store(env_id, |store| store.env().worktree_cleanup().cloned())
        .flatten()
        .map(Into::into)
}

fn host_pressure(env_id: &str) -> Option<HostPressureView> {
    with_store(env_id, |store| {
        crate::host::view(store.env().host_pressure())
    })
    .flatten()
}

pub fn watched_workstreams(env_id: &str) -> Vec<String> {
    SUBSCRIBERS.with_borrow(|s| {
        s.workstreams
            .keys()
            .filter(|(id, _)| id == env_id)
            .map(|(_, id)| id.clone())
            .collect()
    })
}

pub fn post_workstream(
    env_id: &str,
    thread_id: &ThreadId,
    build: impl FnOnce() -> WorkstreamBookView,
) {
    let key = (env_id.to_owned(), thread_id.to_string());
    post(|s| &s.workstreams, &key, build);
}

pub fn post_upload(id: &str) {
    if let Some(view) = uploads::view(id) {
        post(|s| &s.upload, &id.to_owned(), || view);
    }
}

pub fn post_drafts() {
    post(|s| &s.drafts, &(), || true);
}

pub fn post_delivery_failure(env_id: &str, thread_id: &ThreadId, result: ActionResult) {
    post(
        |s| &s.delivery_failures,
        &(),
        || DeliveryFailure {
            env_id: env_id.to_owned(),
            thread_id: thread_id.to_string(),
            result,
        },
    );
}

pub fn post_environments() {
    post(|s| &s.environments, &(), environment_list);
    updates::changed();
}

pub fn post_updates() {
    post(|s| &s.updates, &(), updates::view);
}

pub fn post_thread_error(env_id: &str, thread_id: &ThreadId, error: &s1_protocol::RpcError) {
    if !error.allows_retry() {
        let key = (env_id.to_owned(), thread_id.to_string());
        post(|s| &s.thread_errors, &key, || error.code.into());
    }
}

fn post_thread(env_id: &str, thread_id: &ThreadId, timeline: impl FnOnce() -> TimelineUpdate) {
    let key = (env_id.to_owned(), thread_id.to_string());
    post(|s| &s.items, &key, timeline);
    post(
        |s| &s.git_progress,
        &key,
        || git_progress_list(env_id, thread_id.as_str()),
    );
}

fn publish_all(env_id: &str) {
    let env_key = env_id.to_owned();
    post_environments();
    post_projects(env_id);
    post(|s| &s.threads, &env_key, || thread_update(env_id, None));
    post(|s| &s.agents, &env_key, || agent_list(env_id));
    post_settings(env_id);
    post(
        |s| &s.review_guides,
        &env_key,
        || crate::review_guide::runs(env_id, &[]),
    );
    post(|s| &s.worktrees, &env_key, || cleanup_report(env_id));
    post(|s| &s.host_pressure, &env_key, || host_pressure(env_id));
    post(|s| &s.approvals, &(), approval_list);
    workstream::follow(env_id, true, &[]);
    for thread_id in previous_threads(env_id) {
        post_thread(env_id, &thread_id, || {
            timeline_update(env_id, &thread_id, None)
        });
    }
}

pub fn publish_reset(env_id: &str, previous: Vec<ThreadId>) {
    crate::assets::disconnect(env_id);
    crate::reads::reset(env_id);
    post(|s| &s.asset_resets, &env_id.to_owned(), || true);
    for thread_id in previous {
        post_thread(env_id, &thread_id, empty_timeline);
    }
    publish_all(env_id);
}

pub fn previous_threads(env_id: &str) -> Vec<ThreadId> {
    with_store(env_id, |s| s.thread_ids().cloned().collect()).unwrap_or_default()
}

fn publish_items(env_id: &str, change: &FrameChange) {
    for (thread_id, thread_change) in &change.threads {
        for claimed in &thread_change.claimed {
            crate::reads::claim_image(env_id, thread_id.as_str(), claimed);
        }
        let key = (env_id.to_owned(), thread_id.to_string());
        if thread_change.list_changed
            || thread_change.queue_changed
            || thread_change.turns_from.is_some()
            || !thread_change.items.is_empty()
        {
            post(
                |s| &s.items,
                &key,
                || timeline_update(env_id, thread_id, Some(thread_change)),
            );
        }
        if thread_change.git_progress_changed {
            post(
                |s| &s.git_progress,
                &key,
                || git_progress_list(env_id, thread_id.as_str()),
            );
        }
    }
}

pub fn publish(env_id: &str, change: &FrameChange) {
    let env_key = env_id.to_owned();
    if change.env.reset_reads {
        crate::reads::reset(env_id);
    } else if change.env.recheck_reads {
        crate::reads::recheck(env_id);
    }
    if change.env.reset_reads || change.env.recheck_reads {
        post(|s| &s.asset_resets, &env_key, || true);
    }
    if change.env.projects {
        post_projects(env_id);
    }
    if change.env.thread_list || !change.env.threads.is_empty() {
        post(
            |s| &s.threads,
            &env_key,
            || thread_update(env_id, Some(&change.env)),
        );
        workstream::follow(env_id, change.env.reset_threads, &change.env.threads);
    }
    if change.env.agents {
        crate::reads::forget_catalogs(env_id);
        post(|s| &s.agents, &env_key, || agent_list(env_id));
    }
    if change.env.settings {
        post_settings(env_id);
    }
    if change.env.review_guides {
        post(
            |s| &s.review_guides,
            &env_key,
            || crate::review_guide::runs(env_id, &change.env.finished_guides),
        );
    }
    if change.env.worktrees {
        post(|s| &s.worktrees, &env_key, || cleanup_report(env_id));
    }
    if change.env.host_pressure {
        post(|s| &s.host_pressure, &env_key, || host_pressure(env_id));
    }
    for (project_id, result) in &change.env.auto_pulls {
        post(
            |s| &s.git_auto_pull,
            &env_key,
            || GitAutoPullView {
                project_id: project_id.to_string(),
                result: result.clone().into(),
            },
        );
    }
    if change.env.permissions || change.threads.iter().any(|(_, c)| c.permissions_changed) {
        post(|s| &s.approvals, &(), approval_list);
    }
    if change.env.agents
        || change.env.daemon_update
        || change.env.thread_list
        || !change.env.threads.is_empty()
    {
        updates::changed();
    }
    publish_items(env_id, change);
    let freed = || change.threads.iter().filter(|(_, c)| c.outbox_freed);
    if freed().next().is_some() {
        post_drafts();
    }
    for (thread_id, _) in freed() {
        crate::actions::deliver_later(env_id.to_owned(), thread_id.clone());
    }
    if change.env.thread_list || change.threads.iter().any(|(_, c)| !c.claimed.is_empty()) {
        uploads::sweep();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thread_patches_keep_snapshot_order_and_own_items_until_reset() {
        use s1_client_core::{ClientStore, Link};
        use s1_protocol::event::{DeltaChannel, ThreadEvent};
        use s1_protocol::ids::TurnId;
        use s1_protocol::rpc::EventFrame;
        use serde_json::json;

        let env = "test-patches";
        let row = |id: &str, at| {
            json!({
                "thread_id":id, "project_id":"prj_1", "title":id, "agent_id":"fake",
                "permission_mode":"approval-required", "status":"idle", "last_seq":1,
                "created_at":0, "updated_at":at, "worktree_path":"/shared"
            })
        };
        let mut store = ClientStore::default();
        let reset = store.reset_env(
            serde_json::from_value(json!({
                "env_seq":1,"threads":[row("b",1),row("c",3),row("a",1),row("d",2)],
                "projects":[],"permissions":[],"agents":[]
            }))
            .unwrap(),
        );
        let item = ItemId::from_raw("shared");
        for id in ["a", "b"] {
            store.apply_frame(&EventFrame::thread(
                id.into(),
                1,
                &ThreadEvent::AgentDelta {
                    item_id: item.clone(),
                    turn_id: TurnId::from_raw(id),
                    channel: DeltaChannel::Message,
                    text: id.into(),
                },
            ));
        }
        crate::state::replace(
            env,
            live::Live {
                store,
                remote: None,
                session: None,
                generation: 0,
                link: Link::Online,
            },
        );
        let snapshot = thread_update(env, Some(&reset.env));
        assert!(snapshot.reset);
        assert_eq!(snapshot.threads, thread_list(env));
        let patch = thread_update(
            env,
            Some(&EnvChange {
                threads: vec!["b".into(), "a".into(), "c".into()],
                ..Default::default()
            }),
        );
        assert!(!patch.reset);
        assert_eq!(
            patch.threads,
            snapshot
                .threads
                .into_iter()
                .filter(|t| t.thread_id != "d")
                .collect::<Vec<_>>()
        );
        assert_eq!(
            patch
                .threads
                .iter()
                .map(|t| t.thread_id.as_str())
                .collect::<Vec<_>>(),
            ["c", "a", "b"]
        );
        for id in ["a", "b"] {
            assert_eq!(item_view(env, &id.into(), &item).unwrap().text, id);
        }
        assert!(item_view(env, &"c".into(), &item).is_none());
        STATE.with_borrow_mut(|state| state.slots.remove(env));
        let gone = thread_update(env, Some(&EnvChange::default()));
        assert!(gone.reset && gone.threads.is_empty());
    }

    #[test]
    fn one_new_chat_in_a_large_list_only_bridges_the_new_row() {
        use s1_client_core::{ClientStore, Link};
        use s1_protocol::{EnvEvent, EventFrame, ThreadSummary};
        use serde_json::json;

        let env = "test-large-sidebar";
        let row = |n| {
            serde_json::from_value::<ThreadSummary>(json!({
            "thread_id":format!("thr_{n}"), "project_id":"prj_1", "title":"chat", "agent_id":"fake",
            "permission_mode":"approval-required", "status":"idle", "last_seq":1,
            "created_at":n, "updated_at":n
        })).unwrap()
        };
        let mut store = ClientStore::default();
        let mut snapshot: s1_protocol::ops::EnvSnapshot = serde_json::from_value(json!({
            "env_seq":1,"threads":[],"projects":[],"permissions":[],"agents":[]
        }))
        .unwrap();
        snapshot.threads = (0..5000).map(row).collect();
        store.reset_env(snapshot);
        let change = store.apply_frame(&EventFrame::env(
            2,
            &EnvEvent::ThreadUpserted {
                thread: Box::new(row(5000)),
            },
        ));
        crate::state::replace(
            env,
            live::Live {
                store,
                remote: None,
                session: None,
                generation: 0,
                link: Link::Online,
            },
        );
        let started = crate::clock::elapsed();
        let update = thread_update(env, Some(&change.env));
        let patch_time = crate::clock::elapsed().saturating_sub(started);
        let started = crate::clock::elapsed();
        let reference = thread_list(env);
        let full_time = crate::clock::elapsed().saturating_sub(started);
        eprintln!(
            "sidebar insertion: rows={} full_rows={} patch_us={} full_us={}",
            update.threads.len(),
            reference.len(),
            patch_time.as_secs_f64() * 1e6,
            full_time.as_secs_f64() * 1e6
        );
        assert_eq!(update.threads.first(), reference.first());
        let deleted = live::with_live(env, |live| {
            live.store.apply_frame(&EventFrame::env(
                3,
                &EnvEvent::ThreadRemoved {
                    thread_id: ThreadId::from_raw("thr_5000"),
                },
            ))
        })
        .unwrap();
        let deletion = thread_update(env, Some(&deleted.env));
        STATE.with_borrow_mut(|state| state.slots.remove(env));
        assert!(!deletion.reset && deletion.threads.is_empty());
        assert_eq!(deletion.removed, ["thr_5000"]);
        assert_eq!(update.threads.len(), 1);
        assert!(!update.reset);
        assert_eq!(update.threads[0].thread_id, "thr_5000");
    }

    #[test]
    fn one_new_item_in_a_long_chat_only_bridges_its_own_id() {
        use s1_client_core::{ClientStore, Link};
        use s1_protocol::event::{DeltaChannel, ThreadEvent};
        use s1_protocol::rpc::EventFrame;

        let env = "test-long-chat";
        let id = ThreadId::from_raw("thr_long");
        let mut store = ClientStore::default();
        let append = |seq| {
            EventFrame::thread(
                id.clone(),
                seq,
                &ThreadEvent::AgentDelta {
                    item_id: ItemId::from_raw(format!("item_{seq}")),
                    turn_id: "turn".into(),
                    channel: DeltaChannel::Message,
                    text: "A reply".into(),
                },
            )
        };
        for seq in 1..=10_000 {
            store.apply_frame(&append(seq));
        }
        let change = store.apply_frame(&append(10_001));
        assert!(change.thread(&id).unwrap().list_changed);
        crate::state::replace(
            env,
            live::Live {
                store,
                remote: None,
                session: None,
                generation: 0,
                link: Link::Online,
            },
        );
        let patch = timeline_update(env, &id, change.thread(&id));
        assert!(patch.updated.is_empty() && patch.appends.is_empty());
        let sent = patch.items.unwrap();
        assert_eq!(patch.insert_at, Some(10_000));
        assert!(patch.queued.is_none() && patch.turns.is_none());
        let full = timeline_update(env, &id, None);
        assert_eq!(full.items.unwrap().len(), 10_001);
        assert_eq!(full.insert_at, None);
        let staged = live::with_live(env, |live| {
            let draft = s1_client_core::draft::Draft::from_message("more".into(), None);
            let message = s1_client_core::outbox::draft_message(
                id.clone(),
                "c1".into(),
                &draft,
                "more".into(),
            );
            live.store.stage(message, draft, 1).unwrap()
        })
        .unwrap();
        let pending = timeline_update(env, &id, Some(&staged));
        assert_eq!(pending.insert_at, Some(10_001));
        assert!(pending.replace_tail && pending.updated.is_empty());
        assert_eq!(pending.items.unwrap().len(), 1);
        STATE.with_borrow_mut(|state| state.slots.remove(env));
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].item_id, "item_10001");
    }

    #[test]
    fn starting_another_turn_only_sends_the_new_summary() {
        use s1_client_core::{ClientStore, Link};
        use s1_protocol::event::{ThreadEvent, TurnTrigger};
        use s1_protocol::rpc::EventFrame;

        let env = "test-long-turns";
        let id = ThreadId::from_raw("thr_long");
        let mut store = ClientStore::default();
        let start = |seq| {
            EventFrame::thread(
                id.clone(),
                seq,
                &ThreadEvent::TurnStarted {
                    turn_id: format!("turn_{seq}").into(),
                    trigger: TurnTrigger::User,
                    at: 1,
                },
            )
        };
        for seq in 1..=500 {
            store.apply_frame(&start(seq));
        }
        let change = store.apply_frame(&start(501));
        crate::state::replace(
            env,
            live::Live {
                store,
                remote: None,
                session: None,
                generation: 0,
                link: Link::Online,
            },
        );
        let patch = timeline_update(env, &id, change.thread(&id));
        let full = timeline_update(env, &id, None);
        STATE.with_borrow_mut(|state| state.slots.remove(env));
        assert_eq!(patch.turns_from, Some(500));
        assert_eq!(full.turns_from, None);
        let turns = patch.turns.unwrap();
        assert_eq!(turns.len(), 1);
        assert_eq!(turns, full.turns.unwrap()[500..]);
    }

    #[test]
    fn an_unwatched_thread_does_not_materialize_its_history() {
        let key = (LOCAL.to_owned(), "thr_unwatched".to_owned());
        post(|s| &s.items, &key, || panic!("unexpected item list"));
    }
}
