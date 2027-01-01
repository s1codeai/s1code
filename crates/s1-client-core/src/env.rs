use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;

use s1_protocol::event::EnvEvent;
use s1_protocol::host::HostPressure;
use s1_protocol::ids::{ProjectId, RequestId, ThreadId};
use s1_protocol::model::{AgentInfo, PendingPermission, ProjectSummary, ThreadSummary};
use s1_protocol::ops::{EnvSnapshot, ProjectReceipt, ThreadUpdateParams};
use s1_protocol::project_clone::ProjectCloneSnapshot;
use s1_protocol::pull_request::PullRequestMergeMethod;
use s1_protocol::review_guide::{GuideRun, GuideStatus};
use s1_protocol::settings::Settings;
use s1_protocol::update::{DaemonUpdateState, DesktopUpdateStatus};
use s1_protocol::workbench::GitPullResult;
use s1_protocol::workstream::{WorkstreamChange, WorkstreamUpdateParams};
use s1_protocol::worktree::WorktreeCleanupReport;

use crate::agent_preview::agents_after;
use crate::change::{advance, merge_unique};
use crate::links::LinkChange;
use crate::outbox::Basis;
use crate::preferences::{Preferences, ProjectPreferences};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EnvChange {
    pub projects: bool,
    pub reset_reads: bool,
    pub recheck_reads: bool,
    pub threads: Vec<ThreadId>,
    pub removed_threads: Vec<ThreadId>,
    pub thread_list: bool,
    pub reset_threads: bool,
    pub listed: bool,
    pub permissions: bool,
    pub agents: bool,
    pub settings: bool,
    pub worktrees: bool,
    pub host_pressure: bool,
    pub review_guides: bool,
    pub finished_guides: Vec<GuideRun>,
    pub daemon_update: bool,
    pub auto_pulls: Vec<(ProjectId, GitPullResult)>,
}

impl EnvChange {
    pub fn all(threads: Vec<ThreadId>) -> Self {
        Self {
            projects: true,
            reset_reads: false,
            recheck_reads: true,
            threads,
            removed_threads: Vec::new(),
            thread_list: true,
            reset_threads: true,
            listed: false,
            permissions: true,
            agents: true,
            settings: true,
            worktrees: true,
            host_pressure: true,
            review_guides: true,
            finished_guides: Vec::new(),
            daemon_update: true,
            auto_pulls: Vec::new(),
        }
    }

    pub fn merge(&mut self, other: EnvChange) {
        self.projects |= other.projects;
        self.reset_reads |= other.reset_reads;
        self.recheck_reads |= other.recheck_reads;
        self.thread_list |= other.thread_list;
        self.reset_threads |= other.reset_threads;
        self.listed |= other.listed;
        self.permissions |= other.permissions;
        self.agents |= other.agents;
        self.settings |= other.settings;
        self.worktrees |= other.worktrees;
        self.host_pressure |= other.host_pressure;
        self.review_guides |= other.review_guides;
        self.finished_guides.extend(other.finished_guides);
        self.daemon_update |= other.daemon_update;
        self.auto_pulls.extend(other.auto_pulls);
        merge_unique(&mut self.threads, other.threads);
        merge_unique(&mut self.removed_threads, other.removed_threads);
    }
}

#[derive(Clone, Debug, Default)]
pub struct EnvState {
    pub(crate) hydrated: bool,
    edits: BTreeMap<ThreadId, Vec<Edit>>,
    links: BTreeMap<ThreadId, Vec<LinkEdit>>,
    stopping: BTreeSet<ThreadId>,
    seen_posts: BTreeMap<ThreadId, u32>,
    ticket: u64,
    pub env_seq: u64,
    projects: BTreeMap<ProjectId, ProjectPreferences>,
    project_clones: BTreeMap<ProjectId, ProjectCloneSnapshot>,
    threads: BTreeMap<ThreadId, ThreadSummary>,
    worktree_members: OnceLock<BTreeMap<String, u32>>,
    permissions: BTreeMap<RequestId, PendingPermission>,
    agents: Vec<AgentInfo>,
    agents_preview: Option<Vec<AgentInfo>>,
    settings: Preferences,
    worktree_cleanup: Option<WorktreeCleanupReport>,
    host_pressure: HostPressure,
    review_guide_runs: Vec<GuideRun>,
    daemon_update: Option<DaemonUpdateState>,
    desktop_update: DesktopUpdateStatus,
}

#[derive(Clone, Debug)]
struct LinkEdit {
    ticket: u64,
    change: LinkChange,
    at: i64,
    accepted: bool,
}

#[derive(Clone, Debug)]
struct Edit {
    ticket: u64,
    patch: ThreadUpdateParams,
    workstream: Option<WorkstreamChange>,
    configuring: bool,
    confirmed_by_later_edit: bool,
    at: i64,
}

impl Edit {
    fn show(&self, row: &mut ThreadSummary) {
        let ThreadUpdateParams {
            thread_id: _,
            title,
            pinned,
            pinned_at,
            archived,
            done,
            permission_mode,
            interaction_mode,
            agent_id,
            model_id,
            effort,
            service_tier,
        } = &self.patch;
        let promoted = *pinned == Some(true) && row.organization.is_done();
        let restored = *archived == Some(false) && row.archived;
        if let (Some(change), Some(stream)) = (&self.workstream, &mut row.workstream) {
            stream.apply(change);
        }
        if let Some(pin) = pinned {
            let since = row.organization.pinned_at.or(*pinned_at);
            row.organization.pinned_at = pin.then(|| since.unwrap_or(self.at));
        }
        if let Some(title) = title {
            row.title.clone_from(title);
        }
        if let Some(archived) = archived {
            row.archived = *archived;
            row.archived_at = archived.then(|| row.archived_at.unwrap_or(self.at));
        }
        match done.or((promoted || restored).then_some(false)) {
            Some(true) if !may_refuse_done(row) => row.organization.mark_done(self.at),
            Some(false) => {
                row.organization.reopen(self.at);
            }
            Some(true) | None => {}
        }
        if self.confirmed_by_later_edit {
            return;
        }
        if let Some(mode) = permission_mode {
            row.permission_mode = *mode;
        }
        if let Some(mode) = interaction_mode {
            row.interaction_mode = *mode;
        }
        if let Some(agent) = agent_id {
            row.agent_id.clone_from(agent);
        }
        for (chosen, shown) in [
            (model_id, &mut row.model_id),
            (effort, &mut row.effort),
            (service_tier, &mut row.service_tier),
        ] {
            if let Some(value) = chosen {
                *shown = Some(value.clone()).filter(|value| !value.is_empty());
            }
        }
    }
}

fn relocated(previous: &ProjectSummary, next: &ProjectSummary) -> bool {
    previous.workspace_root != next.workspace_root
        || (previous.repository_identity.is_some()
            && previous.repository_identity != next.repository_identity)
}

fn may_refuse_done(row: &ThreadSummary) -> bool {
    row.archived
        || row.status.is_busy()
        || row.pending_request.is_some()
        || row.background.iter().any(|work| work.blocks_done())
}

fn same_settings(a: &ThreadSummary, b: &ThreadSummary) -> bool {
    a.permission_mode == b.permission_mode
        && a.interaction_mode == b.interaction_mode
        && a.agent_id == b.agent_id
        && a.model_id == b.model_id
        && a.effort == b.effort
        && a.service_tier == b.service_tier
}

fn chooses_settings(patch: &ThreadUpdateParams) -> bool {
    patch.agent_id.is_some()
        || patch.permission_mode.is_some()
        || patch.interaction_mode.is_some()
        || patch.model_id.is_some()
        || patch.effort.is_some()
        || patch.service_tier.is_some()
}

fn name_all_settings(patch: &mut ThreadUpdateParams, shown: &ThreadSummary) {
    let or_none = |value: &Option<String>| value.clone().unwrap_or_default();
    patch.agent_id.get_or_insert_with(|| shown.agent_id.clone());
    patch.permission_mode.get_or_insert(shown.permission_mode);
    patch.interaction_mode.get_or_insert(shown.interaction_mode);
    patch
        .model_id
        .get_or_insert_with(|| or_none(&shown.model_id));
    patch.effort.get_or_insert_with(|| or_none(&shown.effort));
    patch
        .service_tier
        .get_or_insert_with(|| or_none(&shown.service_tier));
}

fn take_done(target: &mut ThreadSummary, source: &ThreadSummary) {
    target.archived = source.archived;
    target.archived_at = source.archived_at;
    let (to, from) = (&mut target.organization, &source.organization);
    to.done_mark = from.done_mark;
    to.done_at = from.done_at;
    to.reopened_at = from.reopened_at;
    to.snoozed_until = from.snoozed_until;
    to.snoozed_at = from.snoozed_at;
}

fn merge_metadata(target: &mut ThreadSummary, source: &ThreadSummary, receipt: bool) {
    if let (Some(to), Some(from)) = (&mut target.workstream, &source.workstream)
        && from.revision > to.revision
    {
        to.clone_from(from);
    }
    if source.organization.revision > target.organization.revision
        || (receipt && source.organization.revision == target.organization.revision)
    {
        target.organization.revision = source.organization.revision;
        target.organization.pinned_at = source.organization.pinned_at;
        target.title.clone_from(&source.title);
    }
    if source.organization.configuration > target.organization.configuration
        || (receipt && source.organization.configuration == target.organization.configuration)
    {
        target.organization.configuration = source.organization.configuration;
        target.permission_mode = source.permission_mode;
        target.interaction_mode = source.interaction_mode;
        target.agent_id.clone_from(&source.agent_id);
        target.model_id.clone_from(&source.model_id);
        target.effort.clone_from(&source.effort);
        target.service_tier.clone_from(&source.service_tier);
    }
}

impl EnvState {
    pub(crate) fn same_projects(&self, snapshot: &EnvSnapshot) -> bool {
        self.projects.len() == snapshot.projects.len()
            && self.project_clones.len() == snapshot.project_clones.len()
            && snapshot.projects.iter().all(|row| {
                self.projects
                    .get(&row.project_id)
                    .is_some_and(|saved| saved.shown() == row)
            })
            && snapshot
                .project_clones
                .iter()
                .all(|row| self.project_clone(&row.project_id) == Some(row))
    }

    pub(crate) fn lost_places(&self, snapshot: &EnvSnapshot) -> bool {
        self.projects.iter().any(|(id, entry)| {
            snapshot
                .projects
                .iter()
                .find(|next| &next.project_id == id)
                .is_none_or(|next| relocated(entry.shown(), next))
        })
    }

    pub(crate) fn replace_snapshot(
        &mut self,
        snapshot: EnvSnapshot,
        removed: Option<Vec<ThreadId>>,
        thread_list: bool,
    ) {
        let mut fresh = Self::from_snapshot(snapshot);
        fresh.settings = std::mem::take(&mut self.settings).onto(fresh.settings);
        fresh.agents_preview = fresh.previewed_agents();
        for (id, project) in &mut fresh.projects {
            if let Some(before) = self.projects.remove(id) {
                *project = before.onto(project.clone());
            }
        }
        if !thread_list {
            fresh.worktree_members = std::mem::take(&mut self.worktree_members);
        }
        if let Some(removed) = removed {
            for id in removed {
                self.threads.remove(&id);
            }
            for (id, row) in std::mem::take(&mut fresh.threads) {
                self.threads.insert(id, row);
            }
            fresh.threads = std::mem::take(&mut self.threads);
        }
        fresh.ticket = self.ticket;
        fresh.edits = std::mem::take(&mut self.edits);
        fresh.edits.retain(|id, _| fresh.threads.contains_key(id));
        fresh.links = std::mem::take(&mut self.links);
        for id in fresh.links.keys().cloned().collect::<Vec<_>>() {
            fresh.settle_links(&id);
        }
        fresh.seen_posts = std::mem::take(&mut self.seen_posts);
        fresh.settle_seen_posts();
        *self = fresh;
    }

    pub(crate) fn clear(&mut self) {
        *self = Self {
            ticket: self.ticket,
            ..Self::default()
        };
    }

    pub(crate) fn abandon_edits(&mut self) -> Vec<(ThreadId, u64)> {
        self.settings.abandon();
        self.agents_preview = None;
        self.stopping.clear();
        self.seen_posts.clear();
        self.links.clear();
        self.projects
            .values_mut()
            .for_each(ProjectPreferences::abandon);
        std::mem::take(&mut self.edits)
            .into_iter()
            .filter_map(|(id, edits)| {
                let first = edits.iter().find(|edit| edit.configuring)?;
                Some((id, first.ticket))
            })
            .collect()
    }

    fn unread_posts(&self, id: &ThreadId) -> u32 {
        let stream = self.threads.get(id).and_then(|row| row.workstream.as_ref());
        stream.map_or(0, |stream| stream.unread)
    }

    pub(crate) fn see_posts(&mut self, id: &ThreadId) -> bool {
        let unread = self.unread_posts(id);
        unread > 0 && self.seen_posts.insert(id.clone(), unread) != Some(unread)
    }

    pub(crate) fn unsee_posts(&mut self, id: &ThreadId) {
        self.seen_posts.remove(id);
    }

    fn settle_seen_posts(&mut self) {
        let mut seen = std::mem::take(&mut self.seen_posts);
        seen.retain(|id, unread| self.unread_posts(id) == *unread);
        self.seen_posts = seen;
    }

    pub(crate) fn begin_stop(&mut self, id: &ThreadId) {
        if self.threads.get(id).is_some_and(|row| row.status.is_busy()) {
            self.stopping.insert(id.clone());
        }
    }

    pub(crate) fn end_stop(&mut self, id: &ThreadId) {
        self.stopping.remove(id);
    }

    pub(crate) fn is_stopping(&self, id: &ThreadId) -> bool {
        self.stopping.contains(id)
    }

    pub(crate) fn basis(&self, id: &ThreadId) -> Option<Basis> {
        let thread = self.threads.get(id)?;
        Some(Basis {
            configuration: thread.organization.configuration,
            change: self.ticket,
        })
    }

    pub fn configuring(&self, id: &ThreadId) -> bool {
        self.edits
            .get(id)
            .is_some_and(|edits| edits.iter().any(|edit| edit.configuring))
    }

    fn workspace_parents<'a>(
        &'a self,
        thread: &'a ThreadSummary,
    ) -> impl Iterator<Item = &'a ThreadId> {
        std::iter::successors(thread.provider_workspace_parent(), |id| {
            self.thread(id)?.provider_workspace_parent()
        })
        .take(self.threads.len())
    }

    pub fn preview<'a>(&self, thread: &'a ThreadSummary) -> std::borrow::Cow<'a, ThreadSummary> {
        let mut row = std::borrow::Cow::Borrowed(thread);
        if let Some(cloud) = self
            .workspace_parents(thread)
            .find_map(|id| self.thread(id)?.cloud.as_ref())
        {
            row.to_mut().cloud = Some(cloud.clone());
        }
        for edit in self.edits.get(&thread.thread_id).into_iter().flatten() {
            edit.show(row.to_mut());
        }
        for edit in self.links.get(&thread.thread_id).into_iter().flatten() {
            edit.change.show(row.to_mut(), edit.at);
        }
        if self.seen_posts.contains_key(&thread.thread_id)
            && let Some(stream) = &mut row.to_mut().workstream
        {
            stream.unread = 0;
        }
        row
    }

    pub(crate) fn begin_link(
        &mut self,
        id: &ThreadId,
        change: LinkChange,
        at: i64,
    ) -> Result<u64, s1_protocol::ErrorCode> {
        let edits = self.links.entry(id.clone()).or_default();
        if edits.len() >= 32 {
            return Err(s1_protocol::ErrorCode::ServerBusy);
        }
        self.ticket += 1;
        edits.push(LinkEdit {
            ticket: self.ticket,
            change,
            at,
            accepted: false,
        });
        Ok(self.ticket)
    }

    pub(crate) fn finish_link(&mut self, id: &ThreadId, ticket: u64, accepted: bool) {
        let Some(edits) = self.links.get_mut(id) else {
            return;
        };
        let Some(index) = edits.iter().position(|edit| edit.ticket == ticket) else {
            return;
        };
        if accepted {
            edits[index].accepted = true;
            let change = edits[index].change.clone();
            edits.retain(|edit| edit.ticket >= ticket || !change.replaces(&edit.change));
        } else {
            edits.remove(index);
        }
        self.settle_links(id);
    }

    fn settle_links(&mut self, id: &ThreadId) {
        let Some(edits) = self.links.get_mut(id) else {
            return;
        };
        match self.threads.get(id) {
            Some(row) => edits.retain(|edit| !(edit.accepted && edit.change.landed(row))),
            None => edits.clear(),
        }
        if edits.is_empty() {
            self.links.remove(id);
        }
    }

    fn pending_edits(&self, id: &ThreadId) -> Result<&[Edit], s1_protocol::ErrorCode> {
        let pending = self.edits.get(id).map(Vec::as_slice).unwrap_or_default();
        if pending.len() >= 32 {
            return Err(s1_protocol::ErrorCode::ServerBusy);
        }
        Ok(pending)
    }

    pub(crate) fn begin_workstream_edit(
        &mut self,
        params: &WorkstreamUpdateParams,
        now: i64,
    ) -> Result<u64, s1_protocol::ErrorCode> {
        let id = &params.thread_id;
        self.pending_edits(id)?;
        self.ticket += 1;
        self.edits.entry(id.clone()).or_default().push(Edit {
            ticket: self.ticket,
            patch: ThreadUpdateParams::new(id.clone()),
            workstream: Some(params.change.clone()),
            configuring: false,
            confirmed_by_later_edit: false,
            at: now,
        });
        Ok(self.ticket)
    }

    pub(crate) fn begin_edit(
        &mut self,
        params: &ThreadUpdateParams,
        now: i64,
    ) -> Result<(u64, ThreadUpdateParams), s1_protocol::ErrorCode> {
        let id = &params.thread_id;
        let pending = self.pending_edits(id)?;
        let switching = pending
            .iter()
            .any(|edit| !edit.confirmed_by_later_edit && edit.patch.agent_id.is_some());
        let mut edit = Edit {
            ticket: self.ticket + 1,
            patch: params.clone(),
            workstream: None,
            configuring: false,
            confirmed_by_later_edit: false,
            at: now,
        };
        if let Some(thread) = self.threads.get(id) {
            let before = self.preview(thread);
            if switching && chooses_settings(params) {
                name_all_settings(&mut edit.patch, &before);
            }
            let mut after = before.clone().into_owned();
            edit.show(&mut after);
            edit.configuring = !same_settings(&before, &after);
        }
        let sent = edit.patch.clone();
        self.ticket = edit.ticket;
        self.edits.entry(id.clone()).or_default().push(edit);
        Ok((self.ticket, sent))
    }

    pub(crate) fn finish_edit(
        &mut self,
        id: &ThreadId,
        ticket: u64,
        ack: Option<&ThreadSummary>,
    ) -> bool {
        let Some(edits) = self.edits.get_mut(id) else {
            return false;
        };
        let Some(index) = edits.iter().position(|edit| edit.ticket == ticket) else {
            return false;
        };
        let edit = edits.remove(index);
        if let Some(ack) = ack {
            if chooses_settings(&edit.patch) {
                for prior in &mut edits[..index] {
                    prior.confirmed_by_later_edit = true;
                }
            }
            edits.retain(|prior| {
                prior.ticket > ticket
                    || !((prior.patch.pinned.is_some() && edit.patch.pinned.is_some())
                        || (prior.patch.title.is_some() && edit.patch.title.is_some()))
            });
            if let Some(thread) = self.threads.get_mut(id) {
                merge_metadata(thread, ack, true);
                if edit.patch.done.is_some() || edit.patch.archived.is_some() {
                    take_done(thread, ack);
                }
            }
        }
        if edits.is_empty() {
            self.edits.remove(id);
        }
        edit.configuring
    }

    pub fn from_snapshot(snapshot: EnvSnapshot) -> Self {
        Self {
            hydrated: true,
            edits: Default::default(),
            links: Default::default(),
            stopping: BTreeSet::new(),
            seen_posts: BTreeMap::new(),
            ticket: 0,
            env_seq: snapshot.env_seq,
            projects: snapshot
                .projects
                .into_iter()
                .map(|p| {
                    (
                        p.project_id.clone(),
                        ProjectPreferences::new(p, snapshot.env_seq),
                    )
                })
                .collect(),
            project_clones: Self::clone_index(snapshot.project_clones),
            threads: snapshot
                .threads
                .into_iter()
                .map(|t| (t.thread_id.clone(), t))
                .collect(),
            worktree_members: OnceLock::new(),
            permissions: snapshot
                .permissions
                .into_iter()
                .map(|p| (p.request_id.clone(), p))
                .collect(),
            agents: snapshot.agents,
            agents_preview: None,
            settings: Preferences::new(snapshot.settings, snapshot.env_seq),
            worktree_cleanup: snapshot.worktree_cleanup.map(|report| *report),
            host_pressure: *snapshot.host_pressure,
            review_guide_runs: snapshot.review_guide_runs,
            daemon_update: snapshot.daemon_update,
            desktop_update: snapshot.desktop_update.unwrap_or_default(),
        }
    }

    pub fn hydrated(&self) -> bool {
        self.hydrated
    }

    pub fn lasting(&self) -> EnvSnapshot {
        EnvSnapshot {
            env_seq: self.env_seq,
            projects: self.projects().cloned().collect(),
            threads: self.threads.values().cloned().collect(),
            permissions: Vec::new(),
            agents: self.agents.clone(),
            settings: self.settings().for_new_chats(),
            project_clones: Vec::new(),
            review_guide_runs: Vec::new(),
            worktree_cleanup: None,
            host_pressure: Box::default(),
            daemon_update: None,
            desktop_update: None,
        }
    }

    pub fn projects(&self) -> impl Iterator<Item = &ProjectSummary> {
        self.projects.values().map(ProjectPreferences::shown)
    }

    pub(crate) fn begin_project_edit(
        &mut self,
        patch: &s1_protocol::ops::ProjectUpdateParams,
    ) -> Result<Option<u64>, s1_protocol::ErrorCode> {
        let Some(project) = self.projects.get_mut(&patch.project_id) else {
            return Ok(None);
        };
        self.ticket += 1;
        Ok(project.begin(self.ticket, patch)?.then_some(self.ticket))
    }

    pub(crate) fn finish_project_edit(
        &mut self,
        id: &ProjectId,
        ticket: u64,
        receipt: Option<ProjectReceipt>,
    ) -> bool {
        let receipt = receipt.filter(|r| match r {
            ProjectReceipt::Applied { .. } => true,
            ProjectReceipt::Legacy(project) => project.project_id == *id,
        });
        self.projects
            .get_mut(id)
            .is_some_and(|pending| pending.finish(ticket, receipt))
    }

    fn clone_index(clones: Vec<ProjectCloneSnapshot>) -> BTreeMap<ProjectId, ProjectCloneSnapshot> {
        clones
            .into_iter()
            .map(|clone| (clone.project_id.clone(), clone))
            .collect()
    }

    pub fn project_clone(&self, id: &ProjectId) -> Option<&ProjectCloneSnapshot> {
        self.project_clones.get(id)
    }

    pub fn thread(&self, id: &ThreadId) -> Option<&ThreadSummary> {
        self.threads.get(id)
    }

    pub fn threads(&self) -> impl Iterator<Item = &ThreadSummary> {
        self.threads.values()
    }

    pub fn worktree_member_counts(&self) -> &BTreeMap<String, u32> {
        self.worktree_members.get_or_init(|| {
            let mut counts = BTreeMap::new();
            for thread in self
                .threads
                .values()
                .filter(|thread| !thread.worktree_removed)
            {
                if let Some(path) = &thread.worktree_path {
                    *counts.entry(path.clone()).or_default() += 1;
                }
            }
            counts
        })
    }

    pub fn threads_in(&self, project: &ProjectId) -> Vec<&ThreadSummary> {
        let mut list: Vec<&ThreadSummary> = self
            .threads
            .values()
            .filter(|t| &t.project_id == project && !t.archived)
            .collect();
        list.sort_by_key(|t| std::cmp::Reverse(t.updated_at));
        list
    }

    pub fn permissions(&self) -> impl Iterator<Item = &PendingPermission> {
        self.permissions.values()
    }

    pub fn agents(&self) -> &[AgentInfo] {
        self.agents_preview.as_deref().unwrap_or(&self.agents)
    }

    pub fn settings(&self) -> &Settings {
        self.settings.shown()
    }

    pub(crate) fn begin_preferences(
        &mut self,
        patch: &s1_protocol::settings::SettingsUpdateParams,
    ) -> Result<Option<u64>, s1_protocol::ErrorCode> {
        self.ticket += 1;
        let before = self.settings().clone();
        if !self.settings.begin(self.ticket, patch)? {
            return Ok(None);
        }
        if let Some(shown) = agents_after(self.agents(), &before, self.settings()) {
            self.agents_preview = Some(shown);
        }
        Ok(Some(self.ticket))
    }

    pub(crate) fn finish_preferences(
        &mut self,
        ticket: u64,
        receipt: Option<s1_protocol::ops::SettingsReceipt>,
    ) -> bool {
        let refused = receipt.is_none();
        let changed = self.settings.finish(ticket, receipt);
        if refused {
            self.agents_preview = self.previewed_agents();
        }
        changed
    }

    fn previewed_agents(&self) -> Option<Vec<AgentInfo>> {
        agents_after(
            &self.agents,
            self.settings.confirmed(),
            self.settings.shown(),
        )
    }

    pub fn preferred_pull_request_merge_method(
        &self,
        project_id: &ProjectId,
        allowed: &[PullRequestMergeMethod],
        current: Option<PullRequestMergeMethod>,
        last_selected: PullRequestMergeMethod,
    ) -> Option<PullRequestMergeMethod> {
        let configured = self
            .settings()
            .git
            .project_default_merge_method(project_id)
            .method();
        [current, configured, Some(last_selected)]
            .into_iter()
            .flatten()
            .find(|method| allowed.contains(method))
            .or_else(|| allowed.first().copied())
    }

    pub fn worktree_cleanup(&self) -> Option<&WorktreeCleanupReport> {
        self.worktree_cleanup.as_ref()
    }

    pub fn host_pressure(&self) -> &HostPressure {
        &self.host_pressure
    }

    pub(crate) fn completed_guide(&self, next: &GuideRun) -> bool {
        next.status != GuideStatus::Running
            && self.review_guide_runs.iter().any(|run| {
                run.matches(&next.target)
                    && run.started_at == next.started_at
                    && run.head_sha == next.head_sha
                    && run.status == GuideStatus::Running
            })
    }

    pub fn review_guide_runs(&self) -> &[GuideRun] {
        &self.review_guide_runs
    }

    pub fn desktop_update(&self) -> &DesktopUpdateStatus {
        &self.desktop_update
    }

    pub fn daemon_update(&self) -> Option<&DaemonUpdateState> {
        self.daemon_update.as_ref()
    }

    fn upsert_project(&mut self, seq: u64, project: ProjectSummary, change: &mut EnvChange) {
        if let Some(entry) = self.projects.get_mut(&project.project_id) {
            change.reset_reads = relocated(entry.shown(), &project);
            change.projects = entry.received(seq, project);
        } else {
            self.projects.insert(
                project.project_id.clone(),
                ProjectPreferences::new(project, seq),
            );
            change.projects = true;
        }
    }

    pub(crate) fn changed_rows<'a>(
        &self,
        change: &mut EnvChange,
        incoming: impl IntoIterator<Item = (&'a ThreadId, Option<&'a ThreadSummary>)>,
    ) {
        let mut paths = BTreeSet::new();
        let mut origins = BTreeSet::new();
        for (id, next) in incoming {
            if next.is_none() {
                change.removed_threads.push(id.clone());
            }
            let old = self.threads.get(id);
            if old == next {
                continue;
            }
            change.threads.push(id.clone());
            if old.and_then(|row| row.cloud.as_ref()) != next.and_then(|row| row.cloud.as_ref())
                || old.and_then(ThreadSummary::provider_workspace_parent)
                    != next.and_then(ThreadSummary::provider_workspace_parent)
            {
                origins.insert(id.clone());
            }
            if old.zip(next).is_some_and(|(before, after)| {
                before.worktree_path == after.worktree_path
                    && before.worktree_removed == after.worktree_removed
            }) {
                continue;
            }
            change.thread_list = true;
            for row in old.into_iter().chain(next) {
                if !row.worktree_removed
                    && let Some(path) = &row.worktree_path
                {
                    paths.insert(path.clone());
                }
            }
        }
        if !paths.is_empty() || !origins.is_empty() {
            let related = self
                .threads
                .values()
                .filter(|row| {
                    row.worktree_path
                        .as_ref()
                        .is_some_and(|path| paths.contains(path))
                        || (!origins.is_empty()
                            && self.workspace_parents(row).any(|id| origins.contains(id)))
                })
                .map(|row| row.thread_id.clone())
                .collect();
            merge_unique(&mut change.threads, related);
        }
    }

    fn remove_project(&mut self, id: &ProjectId, change: &mut EnvChange) {
        let gone = self
            .threads
            .values()
            .filter(|row| &row.project_id == id)
            .map(|row| (&row.thread_id, None));
        self.changed_rows(change, gone);
        self.projects.remove(id);
        self.project_clones.remove(id);
        self.threads.retain(|_, t| &t.project_id != id);
        self.edits.retain(|id, _| self.threads.contains_key(id));
        self.links.retain(|id, _| self.threads.contains_key(id));
        self.permissions
            .retain(|_, p| self.threads.contains_key(&p.thread_id));
        change.projects = true;
        change.thread_list = true;
        change.permissions = true;
        change.reset_reads = true;
    }

    pub fn apply(&mut self, seq: u64, event: EnvEvent) -> EnvChange {
        let mut change = EnvChange::default();
        if !advance(&mut self.env_seq, seq) {
            return change;
        }
        match event {
            EnvEvent::ProjectUpserted { project } => self.upsert_project(seq, project, &mut change),
            EnvEvent::ProjectClonesChanged { clones } => {
                let next = Self::clone_index(clones);
                change.projects = self.project_clones != next;
                self.project_clones = next;
            }
            EnvEvent::ProjectRemoved { project_id } => {
                self.remove_project(&project_id, &mut change)
            }
            EnvEvent::ThreadUpserted { mut thread } => {
                let id = thread.thread_id.clone();
                if !thread.status.is_busy() {
                    self.stopping.remove(&id);
                }
                if let Some(previous) = self.threads.get(&id) {
                    merge_metadata(&mut thread, previous, false);
                }
                self.changed_rows(&mut change, [(&id, Some(thread.as_ref()))]);
                if !change.threads.is_empty() {
                    self.threads.insert(id.clone(), *thread);
                    self.settle_links(&id);
                    self.settle_seen_posts();
                }
            }
            EnvEvent::ThreadRemoved { thread_id } => {
                self.changed_rows(&mut change, [(&thread_id, None)]);
                self.edits.remove(&thread_id);
                self.links.remove(&thread_id);
                self.stopping.remove(&thread_id);
                self.threads.remove(&thread_id);
                self.permissions.retain(|_, p| p.thread_id != thread_id);
                change.thread_list = true;
                change.permissions = true;
            }
            EnvEvent::PermissionPending { permission } => {
                self.permissions
                    .insert(permission.request_id.clone(), permission);
                change.permissions = true;
            }
            EnvEvent::PermissionResolved { request_id, .. } => {
                change.permissions = self.permissions.remove(&request_id).is_some();
            }
            EnvEvent::AgentsChanged { agents } => {
                let before = self.agents_preview.take();
                let before = before.unwrap_or_else(|| std::mem::take(&mut self.agents));
                self.agents = agents;
                self.agents_preview = self.previewed_agents();
                change.agents = self.agents() != before;
            }
            EnvEvent::HostPressureChanged { pressure } => {
                change.host_pressure = self.host_pressure != *pressure;
                self.host_pressure = *pressure;
            }
            EnvEvent::WorktreeCleanupUpdated { report } => {
                self.worktree_cleanup = Some(report);
                change.worktrees = true;
            }
            EnvEvent::GitAutoPulled { project_id, result } => {
                change.auto_pulls.push((project_id, result));
            }
            EnvEvent::ReviewGuideChanged { run } => {
                if self.completed_guide(&run) {
                    change.finished_guides.push(run.clone());
                }
                self.review_guide_runs
                    .retain(|prev| !prev.matches(&run.target));
                self.review_guide_runs.push(run);
                change.review_guides = true;
            }
            EnvEvent::DaemonUpdateChanged { update, desktop } => {
                change.daemon_update = self.daemon_update != update;
                self.daemon_update = update;
                if let Some(desktop) = desktop {
                    change.daemon_update |= self.desktop_update != desktop;
                    self.desktop_update = desktop;
                }
            }
            EnvEvent::SettingsChanged { settings } => {
                change.settings = self.settings.received(seq, *settings);
            }
        }
        if change.thread_list {
            self.worktree_members.take();
        }
        change
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use s1_protocol::event::PermissionOutcome;
    use s1_protocol::item::ActionCode;
    use s1_protocol::model::ThreadStatus;
    use s1_protocol::permission::PermissionMode;
    use s1_protocol::project_clone::{ProjectClonePhase, ProjectCloneStage};
    use s1_protocol::task::InteractionMode;

    #[test]
    fn desktop_updates_notify_observers_and_recover_from_snapshots() {
        use s1_protocol::update::{DesktopUpdateCapability, DesktopUpdatePhase};
        let desktop = serde_json::json!({
            "capability": "available",
            "update": {"update_id":"job","target_version":"2.0.0","channel":"stable","phase":"downloading","progress_percent":36}
        });
        let mut env = EnvState::from_snapshot(
            serde_json::from_value(serde_json::json!({
                "env_seq": 5, "projects": [], "threads": [], "permissions": [], "agents": [],
                "desktop_update": desktop
            }))
            .unwrap(),
        );
        assert_eq!(
            env.desktop_update().capability,
            Some(DesktopUpdateCapability::Available)
        );
        assert_eq!(
            env.desktop_update()
                .update
                .as_ref()
                .unwrap()
                .progress_percent,
            Some(36)
        );

        let mut ready = env.desktop_update().clone();
        ready.update.as_mut().unwrap().phase = DesktopUpdatePhase::Ready;
        let event = EnvEvent::DaemonUpdateChanged {
            update: None,
            desktop: Some(ready.clone()),
        };
        assert!(env.apply(6, event.clone()).daemon_update);
        assert_eq!(env.desktop_update(), &ready);
        assert!(!env.apply(6, event).daemon_update);
        let removed = EnvEvent::DaemonUpdateChanged {
            update: None,
            desktop: Some(DesktopUpdateStatus::default()),
        };
        assert!(env.apply(7, removed).daemon_update);
        assert_eq!(env.desktop_update(), &DesktopUpdateStatus::default());
    }

    #[test]
    fn guide_snapshot_and_completion_follow_environment_sequence() {
        let mut run: GuideRun = serde_json::from_value(serde_json::json!({
            "target":{"host":"github.com","project_id":"prj_demo","repository":"owner/repo","number":7},
            "head_sha":"sha", "started_at":10, "status":"running"
        })).unwrap();
        let mut env = EnvState::from_snapshot(serde_json::from_value(serde_json::json!({
            "env_seq":3, "projects":[], "threads":[], "permissions":[], "agents":[], "review_guide_runs":[run]
        })).unwrap());
        assert_eq!(env.review_guide_runs(), std::slice::from_ref(&run));
        run.status = GuideStatus::Ready;
        let change = env.apply(4, EnvEvent::ReviewGuideChanged { run: run.clone() });
        assert!(change.review_guides);
        assert_eq!(change.finished_guides, std::slice::from_ref(&run));
        assert!(
            !env.apply(4, EnvEvent::ReviewGuideChanged { run: run.clone() })
                .review_guides
        );
        assert_eq!(env.review_guide_runs(), &[run]);
    }

    #[test]
    fn reconnect_announces_only_an_observed_run_once() {
        let snapshot = |status: &str| {
            serde_json::from_value(serde_json::json!({
            "env_seq":5,"projects":[],"threads":[],"permissions":[],"agents":[],
            "review_guide_runs":[{
                "target":{"host":"github.com","project_id":"prj_demo","repository":"owner/repo","number":7},
                "head_sha":"sha","started_at":10,"status":status
            }]
        })).unwrap()
        };
        let mut store = crate::ClientStore::default();
        assert!(
            store
                .reset_env(snapshot("running"))
                .env
                .finished_guides
                .is_empty()
        );
        let done = store.reset_env(snapshot("ready"));
        assert_eq!(done.env.finished_guides[0].status, GuideStatus::Ready);
        assert!(
            store
                .reset_env(snapshot("ready"))
                .env
                .finished_guides
                .is_empty()
        );
    }

    #[test]
    fn clone_snapshots_load_and_are_replaced_in_environment_sequence_order() {
        let id = ProjectId::from_raw("prj_clone");
        let snapshot = ProjectCloneSnapshot {
            project_id: id.clone(),
            remote_url: "https://github.com/example/repo".into(),
            destination_path: "/projects/repo".into(),
            phase: ProjectClonePhase::Running,
            stage: ProjectCloneStage::Receiving,
            percent: Some(42),
            detail: None,
            stalled: Some(false),
            error: None,
            started_at: 1,
            ended_at: None,
            sequence: 3,
        };
        let mut env = EnvState::from_snapshot(EnvSnapshot {
            env_seq: 9,
            projects: vec![],
            threads: vec![],
            permissions: vec![],
            agents: vec![],
            settings: Settings::default(),
            project_clones: vec![snapshot.clone()],
            worktree_cleanup: None,
            host_pressure: Box::default(),
            review_guide_runs: vec![],
            daemon_update: None,
            desktop_update: None,
        });
        assert_eq!(env.project_clone(&id), Some(&snapshot));
        assert!(
            !env.apply(9, EnvEvent::ProjectClonesChanged { clones: vec![] })
                .projects
        );
        assert_eq!(env.project_clone(&id), Some(&snapshot));
        assert!(
            env.apply(10, EnvEvent::ProjectClonesChanged { clones: vec![] })
                .projects
        );
        assert!(env.project_clone(&id).is_none());
    }

    fn thread(id: &str, parent: Option<&str>, updated_at: i64) -> ThreadSummary {
        ThreadSummary {
            thread_id: ThreadId::from_raw(id),
            project_id: ProjectId::from_raw("prj_1"),
            parent_thread_id: parent.map(ThreadId::from_raw),
            remote_parent: None,
            delegation_result: None,
            cloud: None,
            workstream: None,
            awaiting_slot: false,
            project_chat: None,
            title: id.into(),
            agent_id: "claude".into(),
            model_id: None,
            effort: None,
            service_tier: None,
            permission_mode: PermissionMode::ApprovalRequired,
            interaction_mode: Default::default(),
            status: ThreadStatus::Idle,
            last_seq: 0,
            worktree_path: None,
            worktree_removed: false,
            handoff: None,
            worktree_recovery: None,
            worktree_setup: None,
            branch: None,
            local_checkout_branch: None,
            git_status: None,
            pull_requests: Vec::new(),
            issues: Vec::new(),
            context_updated_at: None,
            latest_user_message_at: None,
            run_started_at: None,
            replied_at: None,
            pending_request: None,
            background: Vec::new(),
            archived: false,
            archived_at: None,
            created_by: Default::default(),
            creation_source: Default::default(),
            organization: Default::default(),
            created_at: 0,
            updated_at,
        }
    }

    #[test]
    fn blocked_chats_count_at_any_depth_of_their_project() {
        let failed = |id: &str, parent: &str| ThreadSummary {
            status: ThreadStatus::Failed,
            ..thread(id, Some(parent), 7)
        };
        let threads = [
            thread("thr_project", None, 1),
            failed("thr_nested", "thr_chat"),
            thread("thr_chat", Some("thr_project"), 1),
            failed("thr_elsewhere", "thr_other"),
        ];
        let project = ThreadId::from_raw("thr_project");
        let stuck = crate::workstream::stuck(&project, threads.iter());
        assert_eq!(stuck, ["thr_nested 7"]);
    }

    #[test]
    fn only_native_children_share_their_provider_cloud_workspace() {
        use s1_protocol::model::{CloudRun, CreationSource};
        let mut env = EnvState::default();
        let mut host = thread("host", None, 1);
        host.cloud = Some(CloudRun {
            url: Some("https://example.invalid/run".into()),
        });
        let mut native = thread("native", Some("host"), 2);
        native.creation_source = CreationSource::Provider;
        let mut nested = thread("nested", Some("native"), 3);
        nested.creation_source = CreationSource::Provider;
        let local = thread("local", Some("host"), 4);
        for entry in [&host, &native, &nested, &local] {
            env.threads.insert(entry.thread_id.clone(), entry.clone());
        }
        assert_eq!(env.preview(&native).cloud, host.cloud);
        assert_eq!(env.preview(&nested).cloud, host.cloud);
        assert!(env.preview(&local).cloud.is_none());
        assert!(env.thread(&native.thread_id).unwrap().cloud.is_none());
        for (seq, run) in [
            (1, Some(CloudRun::default())),
            (2, host.cloud.take()),
            (3, None),
        ] {
            host.cloud = run;
            let change = env.apply(
                seq,
                EnvEvent::ThreadUpserted {
                    thread: Box::new(host.clone()),
                },
            );
            assert!(change.threads.contains(&native.thread_id));
            assert!(change.threads.contains(&nested.thread_id));
            assert!(!change.threads.contains(&local.thread_id));
            assert!(!change.reset_threads);
            assert_eq!(env.preview(&nested).cloud, host.cloud);
        }
    }

    #[test]
    fn tracked_folder_edits_show_before_the_daemon_confirms_them() {
        let mut env = EnvState::default();
        let project: ProjectSummary = serde_json::from_value(serde_json::json!({
            "project_id":"one", "name":"App", "workspace_root":"/work/app",
            "created_at":1, "updated_at":1
        }))
        .unwrap();
        let id = project.project_id.clone();
        env.apply(1, EnvEvent::ProjectUpserted { project });
        let folders = vec![s1_protocol::model::ProjectTrackedFolder {
            path: "/work/shared".into(),
            name: "shared".into(),
        }];
        let track = s1_protocol::ops::ProjectUpdateParams {
            project_id: id.clone(),
            name: None,
            default_agent_id: None,
            worktree_sparse_patterns_path: None,
            tracked_folders: Some(folders.clone()),
        };
        let edit = env.begin_project_edit(&track).unwrap().unwrap();
        assert_eq!(env.projects().next().unwrap().tracked_folders, folders);
        assert!(env.finish_project_edit(&id, edit, None));
        assert!(env.projects().next().unwrap().tracked_folders.is_empty());
    }

    #[test]
    fn project_edits_follow_their_workspace_through_refresh_failure_and_removal() {
        let mut env = EnvState::default();
        let mut project: ProjectSummary = serde_json::from_value(serde_json::json!({
            "project_id":"one", "name":"Old", "workspace_root":"/test",
            "created_at":1, "updated_at":1, "default_agent_id":"codex"
        }))
        .unwrap();
        let id = project.project_id.clone();
        let event = |project: &ProjectSummary| EnvEvent::ProjectUpserted {
            project: project.clone(),
        };
        assert!(env.apply(1, event(&project)).projects);
        let rename = s1_protocol::ops::ProjectUpdateParams {
            project_id: id.clone(),
            name: Some("  My project ".into()),
            default_agent_id: None,
            worktree_sparse_patterns_path: None,
            tracked_folders: Some(vec![s1_protocol::model::ProjectTrackedFolder {
                name: "Docs".into(),
                path: "/docs".into(),
            }]),
        };
        let change = env.begin_project_edit(&rename).unwrap().unwrap();
        let clear = s1_protocol::ops::ProjectUpdateParams {
            name: None,
            default_agent_id: Some(String::new()),
            tracked_folders: Some(vec![]),
            ..rename.clone()
        };
        let agent = env.begin_project_edit(&clear).unwrap().unwrap();
        let shown = env.projects().next().unwrap();
        assert_eq!(shown.name, "My project");
        assert!(shown.default_agent_id.is_none());
        assert!(shown.tracked_folders.is_empty());
        project.repository_identity = Some(s1_protocol::model::RepositoryIdentity {
            canonical_key: "github.com/example/repo".into(),
            root_path: project.workspace_root.clone(),
            origin_key: None,
        });
        let refreshed = env.apply(2, event(&project));
        assert!(refreshed.projects && !refreshed.reset_reads);
        assert!(env.finish_project_edit(&id, agent, None));
        let shown = env.projects().next().unwrap();
        assert_eq!(shown.name, "My project");
        assert_eq!(shown.default_agent_id, project.default_agent_id);
        assert_eq!(shown.repository_identity, project.repository_identity);
        assert_eq!(
            shown.tracked_folders,
            rename.tracked_folders.clone().unwrap()
        );
        project.tracked_folders = shown.tracked_folders.clone();
        project.name = "My project".into();
        project.updated_at = 2;
        assert!(!env.finish_project_edit(
            &id,
            change,
            Some(ProjectReceipt::Applied { applied_seq: 3 })
        ));
        assert_eq!(env.projects().next().unwrap().name, "My project");
        env.apply(3, event(&project));
        let waiting = env.begin_project_edit(&clear).unwrap().unwrap();
        assert!(
            env.apply(
                4,
                EnvEvent::ProjectRemoved {
                    project_id: id.clone()
                }
            )
            .reset_reads
        );
        assert!(!env.finish_project_edit(
            &id,
            waiting,
            Some(ProjectReceipt::Legacy(Box::new(project)))
        ));
        assert_eq!(env.projects().count(), 0);
    }

    #[test]
    fn repeated_environment_data_advances_the_cursor_without_refreshing_views() {
        let mut env = EnvState::default();
        let event = EnvEvent::ThreadUpserted {
            thread: Box::new(thread("t", None, 1)),
        };
        assert!(env.apply(1, event.clone()).thread_list);
        assert_eq!(env.apply(2, event), EnvChange::default());
        assert_eq!(
            env.apply(3, EnvEvent::AgentsChanged { agents: vec![] }),
            EnvChange::default()
        );
        assert_eq!(
            env.apply(4, EnvEvent::ProjectClonesChanged { clones: vec![] }),
            EnvChange::default()
        );
        assert_eq!(env.env_seq, 4);
    }

    #[test]
    fn a_session_replacement_releases_previews_and_rejects_late_settings_receipts() {
        let mut env = EnvState::default();
        let patch =
            serde_json::from_value(serde_json::json!({"diff":{"wrap_lines":false}})).unwrap();
        let ticket = env.begin_preferences(&patch).unwrap().unwrap();
        assert!(!env.settings().diff.wrap_lines);
        env.abandon_edits();
        assert!(env.settings().diff.wrap_lines);
        let second = env.begin_preferences(&patch).unwrap().unwrap();
        assert!(!env.finish_preferences(ticket, None));
        assert!(!env.settings().diff.wrap_lines);
        assert!(env.finish_preferences(second, None));
        assert!(env.settings().diff.wrap_lines);
    }

    #[test]
    fn late_thread_events_do_not_undo_newer_pin_or_settings_receipts() {
        let mut env = EnvState::default();
        let old = thread("t", None, 1);
        let id = &old.thread_id;
        env.threads.insert(id.clone(), old.clone());
        let mut patch = ThreadUpdateParams::new(id.clone());
        patch.pinned = Some(true);
        let pin = env.begin_edit(&patch, 5).unwrap().0;
        assert_eq!(
            env.preview(env.thread(id).unwrap()).organization.pinned_at,
            Some(5)
        );
        patch.pinned = Some(false);
        let undo = env.begin_edit(&patch, 6).unwrap().0;
        let mut ack = old.clone();
        ack.organization.pinned_at = Some(7);
        ack.organization.revision = 1;
        ack.organization.configuration = 1;
        ack.permission_mode = PermissionMode::AutoAcceptEdits;
        env.finish_edit(id, pin, Some(&ack));
        assert_eq!(
            env.preview(env.thread(id).unwrap()).organization.pinned_at,
            None
        );
        env.finish_edit(id, undo, None);
        env.apply(
            10,
            EnvEvent::ThreadUpserted {
                thread: Box::new(old.clone()),
            },
        );
        let current = env.thread(id).unwrap();
        assert_eq!(current.organization.pinned_at, Some(7));
        assert_eq!(current.permission_mode, PermissionMode::AutoAcceptEdits);
    }

    fn agent(id: &str, removable: bool) -> AgentInfo {
        serde_json::from_value(serde_json::json!({
            "agent_id": id, "name": id, "kind": "codex", "available": true, "status": "ready",
            "removable": removable,
            "health": {"state": "ready", "installed": true, "auth": {"status": "authenticated"}, "message": null}
        }))
        .unwrap()
    }

    #[test]
    fn a_switched_or_removed_agent_follows_its_setting_until_the_host_lists_it() {
        use s1_protocol::model::{AgentStatus, ProviderState};
        let catalog = vec![agent("codex", false), agent("codex-work", true)];
        let mut env = EnvState::from_snapshot(
            serde_json::from_value(serde_json::json!({
                "env_seq": 1, "projects": [], "threads": [], "permissions": [], "agents": catalog,
                "settings": {"provider_instances": {"codex-work": {"driver": "codex"}}}
            }))
            .unwrap(),
        );
        let change = |id: &str, patch: serde_json::Value| {
            serde_json::from_value(serde_json::json!({"provider_instance_mutation": {
                "operation": "patch", "instance_id": id, "driver": "codex", "patch": patch
            }}))
            .unwrap()
        };
        let row = |env: &EnvState, id: &str| {
            env.agents()
                .iter()
                .find(|agent| agent.agent_id == id)
                .cloned()
        };

        let off = change("codex", serde_json::json!({"enabled": false}));
        let ticket = env.begin_preferences(&off).unwrap().unwrap();
        let shown = row(&env, "codex").unwrap();
        assert!(!shown.enabled && !shown.available);
        assert_eq!(shown.status, AgentStatus::Disabled);
        assert_eq!(shown.health.unwrap().state, ProviderState::Disabled);
        env.finish_preferences(ticket, None);
        assert_eq!(env.agents(), catalog);

        let named = change("codex-work", serde_json::json!({"display_name": "Office"}));
        env.begin_preferences(&named).unwrap();
        assert_eq!(row(&env, "codex-work").unwrap().name, "Office");

        let removal = serde_json::from_value(serde_json::json!({
            "provider_instance_mutation": {"operation": "remove", "instance_id": "codex-work"}
        }))
        .unwrap();
        let ticket = env.begin_preferences(&removal).unwrap().unwrap();
        assert!(row(&env, "codex-work").is_none());
        let receipt = s1_protocol::ops::EditReceipt::Applied { applied_seq: 2 };
        env.finish_preferences(ticket, Some(receipt));
        env.apply(
            2,
            EnvEvent::SettingsChanged {
                settings: Box::default(),
            },
        );
        assert!(row(&env, "codex-work").is_none());
        let listed = env.apply(
            3,
            EnvEvent::AgentsChanged {
                agents: vec![agent("codex", false)],
            },
        );
        assert!(!listed.agents);
        assert_eq!(env.agents().len(), 1);
    }

    #[test]
    fn links_change_at_once_and_stay_until_the_host_says_so() {
        use s1_protocol::issue::ThreadIssueKey;
        use s1_protocol::pull_request::{PullRequestIdentity, visible_pull_requests};
        let mut row = thread("t", None, 1);
        let id = row.thread_id.clone();
        row.pull_requests = vec![watched_pr()];
        let key = watched_pr().identity.key;
        let mut env = EnvState::default();
        env.threads.insert(id.clone(), row.clone());
        let shown = |env: &EnvState| env.preview(env.thread(&id).unwrap()).into_owned();
        let upsert = |env: &mut EnvState, seq, row: &ThreadSummary| {
            env.apply(
                seq,
                EnvEvent::ThreadUpserted {
                    thread: Box::new(row.clone()),
                },
            )
        };

        let quiet = LinkChange::Watch {
            key: key.clone(),
            watching: false,
        };
        let ticket = env.begin_link(&id, quiet, 5).unwrap();
        assert!(shown(&env).pull_requests[0].watch.is_none());
        env.finish_link(&id, ticket, false);
        assert!(shown(&env).pull_requests[0].watch.is_some());

        let drop = LinkChange::DropPullRequest(key.clone());
        let ticket = env.begin_link(&id, drop, 6).unwrap();
        assert!(visible_pull_requests(&shown(&env)).is_empty());
        env.finish_link(&id, ticket, true);
        row.title = "Still the old links".into();
        upsert(&mut env, 1, &row);
        assert!(visible_pull_requests(&shown(&env)).is_empty());
        s1_protocol::pull_request::dismiss_pull_request(&mut row, &key);
        upsert(&mut env, 2, &row);
        assert!(env.links.is_empty());

        let url = "https://github.com/Org/Repo/pull/42";
        let add = LinkChange::AddPullRequest(PullRequestIdentity::read(url).unwrap());
        let ticket = env.begin_link(&id, add, 7).unwrap();
        let link = visible_pull_requests(&shown(&env)).remove(0);
        assert_eq!(link.identity.url, url);
        assert_eq!(link.snapshot, watched_pr().snapshot);
        env.finish_link(&id, ticket, false);
        assert!(visible_pull_requests(&shown(&env)).is_empty());

        let url = "https://github.com/Org/Repo/issues/7";
        let issue = ThreadIssueKey::read(url).unwrap();
        let add = LinkChange::AddIssue {
            key: issue.clone(),
            url: url.into(),
        };
        let ticket = env.begin_link(&id, add, 8).unwrap();
        assert_eq!(shown(&env).issues[0].title, "#7");
        env.finish_link(&id, ticket, true);
        row.issues = shown(&env).issues;
        row.issues[0].title = "Startup is slow".into();
        upsert(&mut env, 3, &row);
        assert_eq!(shown(&env).issues[0].title, "Startup is slow");
        env.begin_link(&id, LinkChange::DropIssue(issue), 9)
            .unwrap();
        assert!(shown(&env).issues.is_empty());
    }

    #[test]
    fn the_last_accepted_change_of_a_link_replaces_the_ones_before_it() {
        use s1_protocol::pull_request::{PullRequestIdentity, visible_pull_requests};
        let row = thread("t", None, 1);
        let id = row.thread_id.clone();
        let mut env = EnvState::default();
        env.threads.insert(id.clone(), row);
        let shown = |env: &EnvState| {
            let row = env.preview(env.thread(&id).unwrap()).into_owned();
            visible_pull_requests(&row).len()
        };
        let link = |number| {
            let url = format!("https://github.com/Org/Repo/pull/{number}");
            PullRequestIdentity::read(&url).unwrap()
        };
        let add = |number| LinkChange::AddPullRequest(link(number));
        let drop = |number| LinkChange::DropPullRequest(link(number).key);

        let kept = env.begin_link(&id, add(1), 5).unwrap();
        let added = env.begin_link(&id, add(2), 6).unwrap();
        let dropped = env.begin_link(&id, drop(2), 7).unwrap();
        assert_eq!(shown(&env), 1);
        env.finish_link(&id, kept, true);
        env.finish_link(&id, added, true);
        env.finish_link(&id, dropped, true);
        assert_eq!(shown(&env), 1, "the change that was taken back stays away");

        let again = env.begin_link(&id, add(2), 8).unwrap();
        assert_eq!(shown(&env), 2);
        env.finish_link(&id, again, false);
        assert_eq!(shown(&env), 1);
    }

    #[test]
    fn a_project_edit_shows_at_once_and_follows_the_highest_revision() {
        use s1_protocol::workstream::{Workstream, WorkstreamLook};
        let mut row = thread("t", None, 1);
        let id = row.thread_id.clone();
        row.workstream = Some(Box::new(Workstream {
            look: WorkstreamLook::default(),
            goal: None,
            child_model: None,
            child_permission: PermissionMode::AutoAcceptEdits,
            child_limit: 3,
            fallback_model: None,
            work_models: Default::default(),
            auto_memory: true,
            paused: false,
            revision: 1,
            asking: Vec::new(),
            unread: 0,
            posted_at: None,
        }));
        let mut env = EnvState::default();
        env.threads.insert(id.clone(), row.clone());
        let edit = |change| WorkstreamUpdateParams {
            thread_id: id.clone(),
            change,
        };
        let shown = |env: &EnvState| {
            let row = env.preview(env.thread(&id).unwrap()).into_owned();
            row.workstream.unwrap()
        };

        let pause = env
            .begin_workstream_edit(&edit(WorkstreamChange::Paused(true)), 2)
            .unwrap();
        let limit = env
            .begin_workstream_edit(&edit(WorkstreamChange::ChildLimit(5)), 3)
            .unwrap();
        assert!(shown(&env).paused);
        assert_eq!(shown(&env).child_limit, 5);

        let mut ack = row.clone();
        let stream = ack.workstream.as_mut().unwrap();
        stream.paused = true;
        stream.revision = 2;
        env.finish_edit(&id, pause, Some(&ack));
        env.finish_edit(&id, limit, None);
        assert!(shown(&env).paused);
        assert_eq!(shown(&env).child_limit, 3);

        env.apply(
            10,
            EnvEvent::ThreadUpserted {
                thread: Box::new(row),
            },
        );
        assert!(shown(&env).paused);
    }

    #[test]
    fn a_goal_shows_at_once_goes_back_when_refused_and_follows_a_reconnect() {
        use s1_protocol::workstream::{Workstream, WorkstreamLook};
        let mut row = thread("t", None, 1);
        let id = row.thread_id.clone();
        row.workstream = Some(Box::new(Workstream {
            goal: Some("Start in one second".into()),
            revision: 1,
            ..Workstream::new(WorkstreamLook::default(), PermissionMode::Auto)
        }));
        let mut env = EnvState::default();
        env.threads.insert(id.clone(), row.clone());
        let edit = |text: &str| WorkstreamUpdateParams {
            thread_id: id.clone(),
            change: WorkstreamChange::Goal(text.into()),
        };
        let shown = |env: &EnvState| {
            let row = env.preview(env.thread(&id).unwrap()).into_owned();
            row.workstream.unwrap().goal
        };
        let token = env
            .begin_workstream_edit(&edit(" Start at\nonce "), 2)
            .unwrap();
        assert_eq!(shown(&env).as_deref(), Some("Start at once"));
        env.finish_edit(&id, token, None);
        assert_eq!(shown(&env).as_deref(), Some("Start in one second"));

        let token = env.begin_workstream_edit(&edit(""), 3).unwrap();
        assert_eq!(shown(&env), None);
        env.finish_edit(&id, token, None);
        let stream = row.workstream.as_mut().unwrap();
        stream.goal = Some("Saved elsewhere while away".into());
        stream.revision = 5;
        let back = EnvSnapshot {
            threads: vec![row.clone()],
            ..env.lasting()
        };
        env.replace_snapshot(back, None, true);
        assert_eq!(shown(&env).as_deref(), Some("Saved elsewhere while away"));
    }

    #[test]
    fn a_seen_feed_loses_its_dot_at_once_and_a_newer_post_or_a_refusal_brings_it_back() {
        use s1_protocol::workstream::{Workstream, WorkstreamLook};
        let mut row = thread("t", None, 1);
        let id = row.thread_id.clone();
        let mut env = EnvState::default();
        let shown = |env: &EnvState| {
            let row = env.preview(env.thread(&id).unwrap()).into_owned();
            row.workstream.unwrap().unread
        };
        let mut arrives = |env: &mut EnvState, unread: u32| {
            let stream = Workstream::new(WorkstreamLook::default(), PermissionMode::Auto);
            row.workstream = Some(Box::new(Workstream { unread, ..stream }));
            row.updated_at += 1;
            let seq = env.env_seq + 1;
            let thread = Box::new(row.clone());
            env.apply(seq, EnvEvent::ThreadUpserted { thread });
        };
        arrives(&mut env, 2);
        assert!(env.see_posts(&id));
        assert_eq!(shown(&env), 0);
        assert!(!env.see_posts(&id));
        env.unsee_posts(&id);
        assert_eq!(shown(&env), 2);

        env.see_posts(&id);
        arrives(&mut env, 3);
        assert_eq!(shown(&env), 3);
        env.see_posts(&id);
        arrives(&mut env, 0);
        arrives(&mut env, 3);
        assert_eq!(shown(&env), 3);
    }

    #[test]
    fn newer_model_receipt_never_exposes_an_older_pending_pick() {
        let mut env = EnvState::default();
        let mut row = thread("t", None, 1);
        let id = row.thread_id.clone();
        env.threads.insert(id.clone(), row.clone());
        let mut choose = |model: &str| {
            let mut patch = ThreadUpdateParams::new(id.clone());
            patch.model_id = Some(model.to_owned());
            env.begin_edit(&patch, 1).unwrap().0
        };
        let first = choose("one");
        let second = choose("two");
        row.model_id = Some("two".into());
        row.organization.configuration = 2;
        env.finish_edit(&id, second, Some(&row));
        assert_eq!(env.preview(env.thread(&id).unwrap()).model_id, row.model_id);
        row.model_id = Some("one".into());
        row.organization.configuration = 1;
        env.finish_edit(&id, first, Some(&row));
        assert_eq!(env.thread(&id).unwrap().model_id.as_deref(), Some("two"));
        assert!(!env.configuring(&id));
    }

    #[test]
    fn chosen_settings_show_at_once_and_go_back_when_they_are_refused() {
        let mut env = EnvState::default();
        let old = ThreadSummary {
            effort: Some("low".into()),
            ..thread("t", None, 1)
        };
        let id = &old.thread_id;
        env.threads.insert(id.clone(), old.clone());
        let shown = |env: &EnvState| env.preview(env.thread(id).unwrap()).into_owned();
        let patch = ThreadUpdateParams::new(id.clone());
        let model = ThreadUpdateParams {
            model_id: Some("opus".into()),
            effort: Some(String::new()),
            ..patch.clone()
        };
        let mode = ThreadUpdateParams {
            permission_mode: Some(PermissionMode::AutoAcceptEdits),
            ..patch.clone()
        };
        let first = env.begin_edit(&model, 5).unwrap().0;
        let second = env.begin_edit(&mode, 6).unwrap().0;
        let both = ThreadSummary {
            model_id: Some("opus".into()),
            effort: None,
            permission_mode: PermissionMode::AutoAcceptEdits,
            ..old.clone()
        };
        assert_eq!(shown(&env), both);
        assert!(env.configuring(id));
        env.finish_edit(id, first, None);
        assert_eq!(
            shown(&env),
            ThreadSummary {
                permission_mode: both.permission_mode,
                ..old.clone()
            }
        );
        env.finish_edit(id, second, None);
        assert_eq!(shown(&env), old);
        assert!(!env.configuring(id));

        let switch = ThreadUpdateParams {
            agent_id: Some("codex".into()),
            permission_mode: Some(PermissionMode::FullAccess),
            interaction_mode: Some(InteractionMode::Plan),
            model_id: Some("gpt".into()),
            effort: Some("medium".into()),
            service_tier: Some(String::new()),
            ..patch.clone()
        };
        let (first, sent) = env.begin_edit(&switch, 5).unwrap();
        assert_eq!(sent, switch);
        let (second, sent) = env.begin_edit(&mode, 6).unwrap();
        let whole = ThreadUpdateParams {
            permission_mode: mode.permission_mode,
            ..switch.clone()
        };
        assert_eq!(sent, whole);
        let pin = ThreadUpdateParams {
            pinned: Some(true),
            ..patch.clone()
        };
        let (third, sent) = env.begin_edit(&pin, 6).unwrap();
        assert_eq!(sent, pin);
        for ticket in [first, second, third] {
            env.finish_edit(id, ticket, None);
        }
        assert_eq!(shown(&env), old);
        let (last, sent) = env.begin_edit(&mode, 6).unwrap();
        assert_eq!(sent, mode);
        env.finish_edit(id, last, None);

        for finished in [
            ThreadUpdateParams {
                effort: old.effort.clone(),
                ..patch.clone()
            },
            ThreadUpdateParams {
                archived: Some(true),
                ..patch.clone()
            },
        ] {
            env.begin_edit(&finished, 7).unwrap();
            assert!(!env.configuring(id));
            assert!(same_settings(&shown(&env), &old));
        }
    }

    #[test]
    fn done_shows_at_once_keeps_its_receipt_and_comes_back_when_refused() {
        let mut env = EnvState::default();
        let mut old = thread("t", None, 1);
        old.organization.pinned_at = Some(2);
        let id = &old.thread_id;
        env.threads.insert(id.clone(), old.clone());
        let shown = |env: &EnvState| env.preview(env.thread(id).unwrap()).into_owned();
        let done = ThreadUpdateParams {
            done: Some(true),
            ..ThreadUpdateParams::new(id.clone())
        };

        let refused = env.begin_edit(&done, 5).unwrap().0;
        assert!(shown(&env).organization.is_done());
        assert_eq!(shown(&env).organization.pinned_at, None);
        env.finish_edit(id, refused, None);
        assert_eq!(shown(&env), old);

        let accepted = env.begin_edit(&done, 6).unwrap().0;
        let mut ack = old.clone();
        ack.organization.mark_done(6);
        ack.organization.revision = 1;
        env.finish_edit(id, accepted, Some(&ack));
        assert!(env.thread(id).unwrap().organization.is_done());
        assert_eq!(env.thread(id).unwrap().organization.pinned_at, None);

        let mut busy = old.clone();
        busy.status = ThreadStatus::Running;
        env.threads.insert(id.clone(), busy.clone());
        let waiting = env.begin_edit(&done, 7).unwrap().0;
        assert_eq!(shown(&env), busy);
        env.finish_edit(id, waiting, None);
        env.threads.insert(id.clone(), ack.clone());

        let put_back = ThreadUpdateParams {
            done: Some(false),
            archived: Some(false),
            ..ThreadUpdateParams::new(id.clone())
        };
        env.threads.get_mut(id).unwrap().archived = true;
        env.begin_edit(&put_back, 8).unwrap();
        assert!(!shown(&env).organization.is_done());
        assert!(!shown(&env).archived);
    }

    #[test]
    fn a_done_chat_that_was_pinned_returns_to_its_place_before_the_daemon_answers() {
        let mut env = EnvState::default();
        let mut row = thread("t", None, 1);
        row.organization.pinned_at = Some(2);
        let id = &row.thread_id;
        env.threads.insert(id.clone(), row.clone());
        let done = ThreadUpdateParams {
            done: Some(true),
            ..ThreadUpdateParams::new(id.clone())
        };
        let put_back = ThreadUpdateParams {
            pinned: Some(true),
            pinned_at: row.organization.pinned_at,
            ..ThreadUpdateParams::new(id.clone())
        };
        env.begin_edit(&done, 5).unwrap();
        env.begin_edit(&put_back, 6).unwrap();
        let shown = env.preview(env.thread(id).unwrap()).into_owned();
        assert!(!shown.organization.is_done());
        assert_eq!(shown.organization.pinned_at, Some(2));

        let mut archived = row.clone();
        archived.organization.mark_done(5);
        archived.archived = true;
        let other = ThreadId::from_raw("archived");
        archived.thread_id = other.clone();
        env.threads.insert(other.clone(), archived);
        let restore = ThreadUpdateParams {
            archived: Some(false),
            ..ThreadUpdateParams::new(other.clone())
        };
        env.begin_edit(&restore, 7).unwrap();
        let shown = env.preview(env.thread(&other).unwrap()).into_owned();
        assert!(!shown.archived && !shown.organization.is_done());
    }

    fn watched_pr() -> s1_protocol::pull_request::ThreadPullRequestLink {
        serde_json::from_value(serde_json::json!({
            "host":"GitHub.com", "repository":"Org/Repo","number":42,"url":"url","source":"manual","linked_at":"now",
            "watch":{"started_at":"now","failed_checks":[],"passed":false,"remarks_through":"now","remark_ids":[],
            "conflicting":false,"wakes":0}
        })).unwrap()
    }

    #[test]
    fn running_subagents_count_only_subagents_during_and_after_the_turn() {
        use crate::background::{pending, relayed_children, running_subagents};
        use serde_json::json;

        let mut summary = thread("parent", None, 0);
        summary.status = ThreadStatus::Running;
        assert_eq!(running_subagents(&summary), 0);
        summary.background = serde_json::from_value(json!([
            {"task_id":"server","kind":"command","command":"npm start"},
            {"task_id":"review","kind":"subagent","label":"Review","child_thread_id":"child-a"},
            {"task_id":"audit","kind":"subagent","label":"Audit","child_thread_id":"child-b","delegated":true},
            {"task_id":"next","kind":"subagent","label":"Next","child_thread_id":"child-c","delegated":true,"queued":true},
            {"task_id":"monitor","kind":"monitor","command":"tail -f log","awaited":true}
        ]))
        .unwrap();
        summary.pull_requests.push(watched_pr());
        assert!(pending(&summary, summary.status).is_empty());
        assert_eq!(running_subagents(&summary), 2);
        assert_eq!(relayed_children(&summary), [ThreadId::from_raw("child-a")]);
        summary.status = ThreadStatus::Completed;
        assert_eq!(running_subagents(&summary), 2);
        summary.background.retain(|work| work.task_id != "review");
        assert_eq!(running_subagents(&summary), 1);
        summary.background.retain(|work| work.queued);
        assert_eq!(running_subagents(&summary), 0);
        assert!(relayed_children(&summary).is_empty());
    }

    #[test]
    fn news_is_the_latest_reply_or_an_unseen_post() {
        use crate::background::news_at;
        use s1_protocol::workstream::{Workstream, WorkstreamLook};

        let mut summary = thread("lead", None, 9);
        assert_eq!(news_at(&summary), summary.updated_at);
        summary.replied_at = Some(4);
        assert_eq!(news_at(&summary), 4);
        let mut stream = Workstream::new(WorkstreamLook::default(), PermissionMode::Auto);
        stream.posted_at = Some(6);
        summary.workstream = Some(Box::new(stream.clone()));
        assert_eq!(news_at(&summary), 4);
        stream.unread = 1;
        summary.workstream = Some(Box::new(stream));
        assert_eq!(news_at(&summary), 6);
    }

    #[test]
    fn relinking_same_number_across_repositories_and_reconnect_keeps_the_exact_target() {
        use crate::forge_list::linked_threads;
        use crate::store::ClientStore;
        use s1_protocol::forge_list::{ForgeListKind, ForgeListTarget};
        use s1_protocol::pull_request::ThreadPullRequestLinkSource;
        use s1_protocol::rpc::EventFrame;
        use serde_json::json;

        let mut first = thread("first", None, 1);
        let mut second = thread("second", None, 2);
        let mut one = watched_pr();
        one.identity.url = "https://github.com/Org/Repo/pull/42/files".into();
        let mut two = watched_pr();
        two.identity.key.repository = "Org/Other".into();
        two.identity.url = "https://github.com/Org/Other/pull/42".into();
        first.pull_requests = vec![one.clone(), two.clone()];
        second.pull_requests = vec![one.clone()];
        first.issues = ["Org/Repo", "Org/Other"]
            .map(|scope| {
                serde_json::from_value(json!({
            "tracker":"github","host":"github.com","scope":scope,"key":"42","project_id":"prj_1",
            "url":format!("https://github.com/{scope}/issues/42"),"title":"Issue",
            "source":"manual","linked_at":"now","display_key":"#42"
        })).unwrap()
            })
            .into();
        let snapshot = |seq: u64, a: &ThreadSummary, b: &ThreadSummary| {
            serde_json::from_value(json!({
                "env_seq":seq,"threads":[a,b],"projects":[],"permissions":[],"agents":[]
            }))
            .unwrap()
        };
        let target = |repository: &str| ForgeListTarget {
            project_id: first.project_id.clone(),
            host: "github.com".into(),
            repository: repository.into(),
            number: 42.try_into().unwrap(),
        };
        let mut store = ClientStore::default();
        store.reset_env(snapshot(10, &first, &second));
        let find = |store: &ClientStore, repo, kind| {
            linked_threads(store.env().threads(), target(repo), kind)
                .into_iter()
                .map(|(thread, url)| (thread.title.clone(), url))
                .collect::<Vec<_>>()
        };
        let prs = ForgeListKind::PullRequests;
        assert_eq!(
            find(&store, "org/repo", prs),
            [
                ("second".into(), one.identity.url.clone()),
                ("first".into(), one.identity.url.clone())
            ]
        );
        assert_eq!(
            find(&store, "org/other", ForgeListKind::Issues),
            [("first".into(), first.issues[1].url.clone())]
        );
        let stale = EventFrame::env(
            11,
            &EnvEvent::ThreadUpserted {
                thread: Box::new(first.clone()),
            },
        );
        first.pull_requests[0].source = ThreadPullRequestLinkSource::StackDismissed;
        first.pull_requests[0].watch = None;
        first.issues[1].source = s1_protocol::issue::ThreadIssueLinkSource::Agent;
        second.archived = true;
        store.reset_env(snapshot(12, &first, &second));
        store.apply_frame(&stale);
        assert!(find(&store, "org/repo", prs).is_empty());
        let restored = store.env().thread(&first.thread_id).unwrap();
        assert_eq!(restored.issues, first.issues);
        let rows = crate::pull_requests::for_thread(restored);
        assert_eq!(rows[0].link, two);
        assert!(rows[0].link.watch.is_some());
        second.archived = false;
        store.reset_env(snapshot(13, &first, &second));
        assert_eq!(
            find(&store, "org/repo", prs),
            [("second".into(), one.identity.url)]
        );
    }

    #[test]
    fn reconnect_restores_background_and_new_turns_hide_it_until_settlement() {
        use crate::background::{pending, waiting};
        use crate::store::ClientStore;
        use s1_protocol::rpc::EventFrame;
        use serde_json::json;

        let mut summary = thread("parent", None, 0);
        summary.status = ThreadStatus::Completed;
        summary.background = serde_json::from_value(json!([
            {"task_id":"server","kind":"command","command":"npm start","label":"Dev server"},
            {"task_id":"monitor","kind":"monitor","command":"tail -f log","awaited":true},
            {"task_id":"timer","kind":"command","command":"sleep 5 && date","awaited":true},
            {"task_id":"review","kind":"subagent","label":"Review","child_thread_id":"child","started_at":7},
            {"task_id":"wakeup","kind":"background_task","scheduled_at":12345}
        ])).unwrap();
        summary.pull_requests.push(watched_pr());
        let mut expected = summary.background.clone();
        expected.push(summary.pull_requests[0].watch_task().unwrap());
        let id = summary.thread_id.clone();
        let mut store = ClientStore::default();
        store.reset_env(
            serde_json::from_value(json!({
                "env_seq":10,"threads":[summary],"projects":[],"permissions":[],"agents":[]
            }))
            .unwrap(),
        );
        let visible = |store: &ClientStore| {
            let thread = store.env().thread(&id).unwrap();
            pending(thread, store.status(thread))
        };
        assert_eq!(visible(&store), expected);
        assert!(waiting(&visible(&store)));

        let upsert = |store: &mut ClientStore, seq, summary: &ThreadSummary| {
            store.apply_frame(&EventFrame::env(
                seq,
                &EnvEvent::ThreadUpserted {
                    thread: Box::new(summary.clone()),
                },
            ))
        };
        summary.status = ThreadStatus::Running;
        upsert(&mut store, 11, &summary);
        assert!(visible(&store).is_empty());
        assert_eq!(
            store.env().thread(&id).unwrap().background,
            summary.background
        );
        summary.status = ThreadStatus::Completed;
        upsert(&mut store, 12, &summary);
        assert_eq!(visible(&store), expected);
        summary.background.truncate(1);
        summary.pull_requests[0].watch = None;
        assert_eq!(
            upsert(&mut store, 13, &summary).env.threads,
            std::slice::from_ref(&id)
        );
        assert_eq!(visible(&store), expected[..1]);
        assert!(!waiting(&visible(&store)));
        summary.background.clear();
        upsert(&mut store, 12, &summary);
        assert_eq!(visible(&store), expected[..1]);
        upsert(&mut store, 14, &summary);
        assert!(visible(&store).is_empty());
    }

    #[test]
    fn a_wait_on_the_user_survives_reconnect_hides_while_running_and_clears_with_its_mark() {
        use crate::background::{pending, waiting, waits_on_user};
        use crate::store::ClientStore;
        use s1_protocol::rpc::EventFrame;
        use serde_json::json;

        let mut summary = thread("parent", None, 0);
        summary.status = ThreadStatus::Completed;
        summary.background = serde_json::from_value(json!([
            {"task_id":"login","kind":"command","command":"gh auth login --web","awaited":true,"needs_user_action":true},
            {"task_id":"server","kind":"command","command":"npm start"}
        ]))
        .unwrap();
        let id = summary.thread_id.clone();
        let mut store = ClientStore::default();
        store.reset_env(
            serde_json::from_value(json!({
                "env_seq":10,"threads":[summary],"projects":[],"permissions":[],"agents":[]
            }))
            .unwrap(),
        );
        let visible = |store: &ClientStore| {
            let thread = store.env().thread(&id).unwrap();
            pending(thread, store.status(thread))
        };
        assert!(waits_on_user(&visible(&store)));
        assert!(waiting(&visible(&store)));

        let upsert = |store: &mut ClientStore, seq, summary: &ThreadSummary| {
            store.apply_frame(&EventFrame::env(
                seq,
                &EnvEvent::ThreadUpserted {
                    thread: Box::new(summary.clone()),
                },
            ))
        };
        summary.status = ThreadStatus::Running;
        upsert(&mut store, 11, &summary);
        assert!(!waits_on_user(&visible(&store)));
        summary.status = ThreadStatus::Completed;
        upsert(&mut store, 12, &summary);
        assert!(waits_on_user(&visible(&store)));
        summary.background[0].awaited = false;
        summary.background[0].needs_user_action = false;
        upsert(&mut store, 13, &summary);
        assert!(!waits_on_user(&visible(&store)));
        assert!(!waiting(&visible(&store)));
    }

    #[test]
    fn pending_background_includes_only_visible_watches_after_the_turn() {
        use s1_protocol::pull_request::{PullRequestWatchHold, ThreadPullRequestLinkSource};
        let mut thread = thread("parent", None, 0);
        thread.pull_requests.push(watched_pr());
        let pending =
            |thread: &ThreadSummary| crate::background::pending(thread, ThreadStatus::Completed);
        assert!(crate::background::pending(&thread, ThreadStatus::Running).is_empty());
        let work = pending(&thread);
        assert_eq!(work.len(), 1);
        assert_eq!(work[0].task_id, "pull-request-watch:github.com/org/repo#42");
        assert_eq!(work[0].pull_request_number, Some(42));
        assert!(work[0].label.is_none() && work[0].holds());
        thread.pull_requests[0]
            .watch
            .as_mut()
            .unwrap()
            .checks_pending = Some(false);
        assert!(!crate::background::waiting(&pending(&thread)));
        thread.pull_requests[0].watch.as_mut().unwrap().until = Some(PullRequestWatchHold::Merged);
        assert!(crate::background::waiting(&pending(&thread)));
        thread.pull_requests[0].watch.as_mut().unwrap().until = None;
        thread.pull_requests[0].snapshot = Some(
            serde_json::from_value(serde_json::json!({
                "state":"merged", "title":"PR", "head_branch":"topic", "base_branch":"main",
                "is_draft":false, "synced_at":"now"
            }))
            .unwrap(),
        );
        assert!(crate::background::waiting(&pending(&thread)));
        thread.pull_requests[0].source = ThreadPullRequestLinkSource::StackDismissed;
        assert!(pending(&thread).is_empty());
    }

    fn permission(id: &str, thread: &str) -> PendingPermission {
        PendingPermission {
            request_id: RequestId::from_raw(id),
            thread_id: ThreadId::from_raw(thread),
            item_id: None,
            action: ActionCode::Execute,
            title: None,
            command: None,
            path: None,
            cwd: None,
            scope: None,
            created_at: 0,
        }
    }

    #[test]
    fn membership_changes_refresh_every_thread_sharing_the_worktree() {
        let mut env = EnvState::default();
        let mut first = thread("thr_a", None, 1);
        first.worktree_path = Some("/tree".to_owned());
        let mut second = thread("thr_b", None, 2);
        second.worktree_path = first.worktree_path.clone();
        let update = |env: &mut EnvState, seq, summary: &ThreadSummary| {
            env.apply(
                seq,
                EnvEvent::ThreadUpserted {
                    thread: Box::new(summary.clone()),
                },
            )
        };
        assert!(update(&mut env, 1, &first).thread_list);
        let joined = update(&mut env, 2, &second);
        assert!(joined.thread_list && !joined.reset_threads);
        assert_eq!(
            joined.threads,
            [second.thread_id.clone(), first.thread_id.clone()]
        );
        assert_eq!(env.worktree_member_counts()["/tree"], 2);
        second.archived = true;
        assert!(!update(&mut env, 3, &second).thread_list);
        assert_eq!(env.worktree_member_counts()["/tree"], 2);
        second.worktree_removed = true;
        assert!(update(&mut env, 4, &second).thread_list);
        assert_eq!(env.worktree_member_counts()["/tree"], 1);
        second.worktree_removed = false;
        assert!(!update(&mut env, 4, &second).thread_list);
        assert_eq!(env.worktree_member_counts()["/tree"], 1);
        assert!(update(&mut env, 5, &second).thread_list);
        assert_eq!(env.worktree_member_counts()["/tree"], 2);
        second.worktree_path = Some("/another".to_owned());
        let moved = update(&mut env, 6, &second);
        assert!(moved.thread_list && !moved.reset_threads);
        assert_eq!(
            moved.threads,
            [second.thread_id.clone(), first.thread_id.clone()]
        );
        assert_eq!(env.worktree_member_counts()["/tree"], 1);
        assert_eq!(env.worktree_member_counts()["/another"], 1);
        let deleted = env.apply(
            7,
            EnvEvent::ThreadRemoved {
                thread_id: second.thread_id.clone(),
            },
        );
        assert_eq!(deleted.threads, [second.thread_id]);
        assert!(!env.worktree_member_counts().contains_key("/another"));
        let project = env.apply(
            8,
            EnvEvent::ProjectRemoved {
                project_id: first.project_id,
            },
        );
        assert_eq!(project.threads, [first.thread_id]);
        assert!(!project.reset_threads);
        assert!(env.worktree_member_counts().is_empty());
    }

    #[test]
    fn folds_threads_and_child_permissions() {
        let mut env = EnvState::default();
        env.apply(
            1,
            EnvEvent::ThreadUpserted {
                thread: Box::new(thread("thr_p", None, 5)),
            },
        );
        let change = env.apply(
            2,
            EnvEvent::ThreadUpserted {
                thread: Box::new(thread("thr_c", Some("thr_p"), 9)),
            },
        );
        assert!(change.thread_list);
        let again = env.apply(
            3,
            EnvEvent::ThreadUpserted {
                thread: Box::new(thread("thr_c", Some("thr_p"), 10)),
            },
        );
        assert!(!again.thread_list);
        assert_eq!(again.threads, vec![ThreadId::from_raw("thr_c")]);
        let order: Vec<&str> = env
            .threads_in(&ProjectId::from_raw("prj_1"))
            .iter()
            .map(|t| t.thread_id.as_str())
            .collect();
        assert_eq!(order, vec!["thr_c", "thr_p"]);
        assert_eq!(env.threads().count(), 2);
        env.apply(
            4,
            EnvEvent::PermissionPending {
                permission: permission("prq_1", "thr_c"),
            },
        );
        assert_eq!(env.permissions().count(), 1);
        env.apply(
            5,
            EnvEvent::PermissionResolved {
                request_id: RequestId::from_raw("prq_1"),
                thread_id: ThreadId::from_raw("thr_c"),
                outcome: PermissionOutcome::Denied,
            },
        );
        assert_eq!(env.permissions().count(), 0);
        let stale = env.apply(5, EnvEvent::AgentsChanged { agents: vec![] });
        assert!(!stale.agents);
        let mut settings = Settings {
            worktrees_directory: "/worktrees".into(),
            previous_worktrees_directories: vec!["/old-worktrees".into()],
            ..Settings::default()
        };
        settings.maintenance.keep_awake = true;
        let changed = env.apply(
            6,
            EnvEvent::SettingsChanged {
                settings: Box::new(settings.clone()),
            },
        );
        assert!(changed.settings);
        assert!(env.settings().maintenance.keep_awake);
        assert_eq!(env.settings().worktrees_directory, "/worktrees");
        assert_eq!(
            env.settings().previous_worktrees_directories,
            ["/old-worktrees"]
        );
        let same = env.apply(
            7,
            EnvEvent::SettingsChanged {
                settings: Box::new(settings),
            },
        );
        assert!(!same.settings);
    }

    #[test]
    fn merge_preference_uses_snapshot_overrides_and_allowed_methods() {
        use PullRequestMergeMethod::{Merge, Rebase, Squash};
        use s1_protocol::settings::{DefaultPullRequestMergeMethod, ProjectSettingsOverride};

        let project = ProjectId::from_raw("prj_merge");
        let mut settings = Settings::default();
        settings.git.default_merge_method = DefaultPullRequestMergeMethod::Squash;
        let snapshot = |settings| EnvSnapshot {
            env_seq: 0,
            projects: vec![],
            threads: vec![],
            permissions: vec![],
            agents: vec![],
            settings,
            project_clones: vec![],
            worktree_cleanup: None,
            host_pressure: Box::default(),
            review_guide_runs: vec![],
            daemon_update: None,
            desktop_update: None,
        };
        let mut env = EnvState::from_snapshot(snapshot(settings.clone()));
        let methods = [Merge, Squash, Rebase];
        assert_eq!(
            env.preferred_pull_request_merge_method(&project, &methods, None, Rebase),
            Some(Squash)
        );
        assert_eq!(
            env.preferred_pull_request_merge_method(&project, &methods, Some(Merge), Rebase),
            Some(Merge)
        );
        assert_eq!(
            env.preferred_pull_request_merge_method(
                &project,
                &[Merge, Rebase],
                Some(Squash),
                Rebase
            ),
            Some(Rebase)
        );
        settings.git.project_settings_overrides.insert(
            project.clone(),
            ProjectSettingsOverride {
                default_merge_method: Some(DefaultPullRequestMergeMethod::LastSelected),
                ..ProjectSettingsOverride::default()
            },
        );
        let change = env.apply(
            1,
            EnvEvent::SettingsChanged {
                settings: Box::new(settings.clone()),
            },
        );
        assert!(change.settings);
        assert_eq!(
            env.preferred_pull_request_merge_method(&project, &methods, None, Rebase),
            Some(Rebase)
        );
        let rebuilt = EnvState::from_snapshot(snapshot(settings));
        assert_eq!(
            rebuilt.preferred_pull_request_merge_method(&project, &methods, None, Rebase),
            Some(Rebase)
        );
        assert_eq!(
            rebuilt.preferred_pull_request_merge_method(&project, &[Squash], None, Rebase),
            Some(Squash)
        );
        assert_eq!(
            rebuilt.preferred_pull_request_merge_method(&project, &[], None, Rebase),
            None
        );
    }

    #[test]
    fn provider_settings_survive_snapshot_and_ignore_stale_updates() {
        use s1_protocol::model::AgentKind;
        use s1_protocol::settings::ProviderInstance;

        let mut settings = Settings::default();
        let mut provider = ProviderInstance::new(AgentKind::Codex);
        provider.display_name = Some("Work".into());
        settings
            .provider_instances
            .insert("codex-work".into(), provider);
        let mut env = EnvState::from_snapshot(EnvSnapshot {
            settings,
            project_clones: vec![],
            env_seq: 4,
            projects: vec![],
            threads: vec![],
            permissions: vec![],
            agents: vec![],
            worktree_cleanup: None,
            host_pressure: Box::default(),
            review_guide_runs: vec![],
            daemon_update: None,
            desktop_update: None,
        });
        assert_eq!(
            env.settings().provider_instances["codex-work"]
                .display_name
                .as_deref(),
            Some("Work")
        );
        assert!(
            !env.apply(
                3,
                EnvEvent::SettingsChanged {
                    settings: Box::default()
                }
            )
            .settings
        );
        assert!(
            env.apply(
                5,
                EnvEvent::SettingsChanged {
                    settings: Box::default()
                }
            )
            .settings
        );
        assert!(env.settings().provider_instances.is_empty());
    }

    #[test]
    fn host_pressure_restores_from_snapshots_and_flags_only_real_changes() {
        use s1_protocol::host::{HostPressure, HostPressureKind, HostPressureLevel};

        let severe = HostPressure {
            disk: HostPressureLevel::Severe,
            disk_free_bytes: Some(3),
            ..HostPressure::default()
        };
        let mut env = EnvState::from_snapshot(
            serde_json::from_value(serde_json::json!({
                "env_seq": 1, "projects": [], "threads": [], "permissions": [], "agents": [],
                "host_pressure": severe
            }))
            .unwrap_or_else(|error| panic!("snapshot: {error}")),
        );
        assert_eq!(env.host_pressure().warnings(), [HostPressureKind::Disk]);
        let same = env.apply(
            2,
            EnvEvent::HostPressureChanged {
                pressure: Box::new(severe.clone()),
            },
        );
        assert!(!same.host_pressure);
        let calm = env.apply(
            3,
            EnvEvent::HostPressureChanged {
                pressure: Box::default(),
            },
        );
        assert!(calm.host_pressure);
        assert!(env.host_pressure().warnings().is_empty());
        let older: EnvSnapshot = serde_json::from_value(serde_json::json!({
            "env_seq": 1, "projects": [], "threads": [], "permissions": [], "agents": []
        }))
        .unwrap_or_else(|error| panic!("older snapshot: {error}"));
        assert_eq!(*older.host_pressure, HostPressure::default());
    }

    #[test]
    fn worktree_options_use_listed_refs_and_the_latest_available_checkout() {
        use s1_protocol::settings::{ProjectChatDefaults, ThreadEnvMode, WorktreeLaunchSettings};
        use s1_protocol::workbench::{GitRef, GitRefs, ProjectWorktreeRefs};

        let mut env = EnvState::default();
        env.apply(
            1,
            EnvEvent::SettingsChanged {
                settings: Box::new(Settings {
                    worktree_launch: WorktreeLaunchSettings {
                        mode: Some(ThreadEnvMode::Worktree),
                        start_from_origin: Some(false),
                    },
                    ..Default::default()
                }),
            },
        );
        for (seq, id, path, archived) in [
            (2, "older", "/tree/older", false),
            (3, "valid", "/tree/alias", false),
            (4, "missing", "/tree/missing", false),
            (5, "archived", "/tree/archived", true),
        ] {
            let mut thread = thread(id, None, seq);
            thread.worktree_path = Some(path.to_owned());
            thread.branch = Some(id.to_owned());
            thread.archived = archived;
            env.apply(
                u64::try_from(seq).unwrap(),
                EnvEvent::ThreadUpserted {
                    thread: Box::new(thread),
                },
            );
        }
        let project = ProjectId::from_raw("prj_1");
        let mut refs = ProjectWorktreeRefs {
            repository: true,
            has_remote: true,
            default_remote: true,
            current_branch: Some("main".into()),
            worktree_aliases: BTreeMap::from([("/tree/alias".into(), "/tree/valid".into())]),
            worktree_paths: vec![
                "/tree/older".into(),
                "/tree/valid".into(),
                "/tree/archived".into(),
            ],
            refs: GitRefs {
                default_base: Some("origin/main".into()),
                branches: vec![GitRef {
                    name: "main".into(),
                    remote: false,
                }],
            },
        };
        let options = crate::workspace::worktree_options(&env, &project, &refs);
        assert!(options.available);
        assert!(options.prefer_worktree);
        assert!(!options.start_from_origin);
        assert_eq!(
            options.base_ref.as_ref().map(|branch| branch.name.as_str()),
            Some("main")
        );
        let previous = options.previous.unwrap();
        assert_eq!(previous.branch.as_deref(), Some("valid"));
        assert_eq!(previous.path, "/tree/valid");
        refs.refs.branches.push(GitRef {
            name: "origin/main".into(),
            remote: true,
        });
        assert_eq!(
            crate::workspace::worktree_options(&env, &project, &refs)
                .base_ref
                .as_ref()
                .map(|branch| branch.name.as_str()),
            Some("origin/main")
        );
        let mut settings = env.settings().clone();
        settings.project_chat_defaults.insert(
            project.clone(),
            ProjectChatDefaults {
                worktree_launch: WorktreeLaunchSettings {
                    mode: Some(ThreadEnvMode::Local),
                    start_from_origin: Some(true),
                },
                ..Default::default()
            },
        );
        env.apply(
            6,
            EnvEvent::SettingsChanged {
                settings: Box::new(settings),
            },
        );
        let options = crate::workspace::worktree_options(&env, &project, &refs);
        assert!(!options.prefer_worktree);
        assert!(options.start_from_origin);
        let other = ProjectId::from_raw("other");
        let options = crate::workspace::worktree_options(&env, &other, &refs);
        assert!(options.prefer_worktree);
        assert!(!options.start_from_origin);
        refs.current_branch = None;
        refs.refs.default_base = None;
        let detached = crate::workspace::worktree_options(&env, &other, &refs);
        assert!(detached.prefer_worktree && detached.base_ref.is_none());
        refs.refs.branches.clear();
        assert!(!crate::workspace::worktree_options(&env, &other, &refs).prefer_worktree);
    }

    #[test]
    fn removing_a_project_drops_the_approvals_of_its_threads() {
        let mut env = EnvState::default();
        env.apply(
            1,
            EnvEvent::ThreadUpserted {
                thread: Box::new(thread("thr_p", None, 5)),
            },
        );
        env.apply(
            2,
            EnvEvent::PermissionPending {
                permission: permission("prq_1", "thr_p"),
            },
        );
        let change = env.apply(
            3,
            EnvEvent::ProjectRemoved {
                project_id: ProjectId::from_raw("prj_1"),
            },
        );
        assert!(change.permissions);
        assert_eq!(env.threads().count(), 0);
        assert_eq!(env.permissions().count(), 0);
    }
}
