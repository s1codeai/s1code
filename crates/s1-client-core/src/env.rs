use std::collections::BTreeMap;
use std::sync::OnceLock;

use s1_protocol::event::EnvEvent;
use s1_protocol::host::HostPressure;
use s1_protocol::ids::{ProjectId, RequestId, ThreadId};
use s1_protocol::model::{AgentInfo, PendingPermission, ProjectSummary, ThreadSummary};
use s1_protocol::ops::EnvSnapshot;
use s1_protocol::project_clone::ProjectCloneSnapshot;
use s1_protocol::pull_request::PullRequestMergeMethod;
use s1_protocol::review_guide::{GuideRun, GuideStatus};
use s1_protocol::settings::Settings;
use s1_protocol::update::{DaemonUpdateState, DesktopUpdateStatus};
use s1_protocol::workbench::GitPullResult;
use s1_protocol::worktree::WorktreeCleanupReport;

use crate::change::{advance, merge_unique};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EnvChange {
    pub projects: bool,
    pub threads: Vec<ThreadId>,
    pub thread_list: bool,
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
            threads,
            thread_list: true,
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
        self.thread_list |= other.thread_list;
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
    }
}

#[derive(Clone, Debug, Default)]
pub struct EnvState {
    pub(crate) hydrated: bool,
    pub env_seq: u64,
    projects: BTreeMap<ProjectId, ProjectSummary>,
    project_clones: BTreeMap<ProjectId, ProjectCloneSnapshot>,
    threads: BTreeMap<ThreadId, ThreadSummary>,
    worktree_members: OnceLock<BTreeMap<String, u32>>,
    permissions: BTreeMap<RequestId, PendingPermission>,
    agents: Vec<AgentInfo>,
    settings: Settings,
    worktree_cleanup: Option<WorktreeCleanupReport>,
    host_pressure: HostPressure,
    review_guide_runs: Vec<GuideRun>,
    daemon_update: Option<DaemonUpdateState>,
    desktop_update: DesktopUpdateStatus,
}

impl EnvState {
    pub fn from_snapshot(snapshot: EnvSnapshot) -> Self {
        Self {
            hydrated: true,
            env_seq: snapshot.env_seq,
            projects: snapshot
                .projects
                .into_iter()
                .map(|p| (p.project_id.clone(), p))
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
            settings: snapshot.settings,
            worktree_cleanup: snapshot.worktree_cleanup.map(|report| *report),
            host_pressure: *snapshot.host_pressure,
            review_guide_runs: snapshot.review_guide_runs,
            daemon_update: snapshot.daemon_update,
            desktop_update: snapshot.desktop_update.unwrap_or_default(),
        }
    }

    pub fn projects(&self) -> impl Iterator<Item = &ProjectSummary> {
        self.projects.values()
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
        &self.agents
    }

    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    pub fn preferred_pull_request_merge_method(
        &self,
        project_id: &ProjectId,
        allowed: &[PullRequestMergeMethod],
        current: Option<PullRequestMergeMethod>,
        last_selected: PullRequestMergeMethod,
    ) -> Option<PullRequestMergeMethod> {
        let configured = self
            .settings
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

    pub fn apply(&mut self, seq: u64, event: EnvEvent) -> EnvChange {
        let mut change = EnvChange::default();
        if !advance(&mut self.env_seq, seq) {
            return change;
        }
        match event {
            EnvEvent::ProjectUpserted { project } => {
                self.projects.insert(project.project_id.clone(), project);
                change.projects = true;
            }
            EnvEvent::ProjectClonesChanged { clones } => {
                self.project_clones = Self::clone_index(clones);
                change.projects = true;
            }
            EnvEvent::ProjectRemoved { project_id } => {
                self.projects.remove(&project_id);
                self.project_clones.remove(&project_id);
                self.threads.retain(|_, t| t.project_id != project_id);
                let threads = &self.threads;
                self.permissions
                    .retain(|_, p| threads.contains_key(&p.thread_id));
                change.projects = true;
                change.thread_list = true;
                change.permissions = true;
            }
            EnvEvent::ThreadUpserted { thread } => {
                let id = thread.thread_id.clone();
                change.thread_list = self.threads.get(&id).is_none_or(|previous| {
                    previous.worktree_path != thread.worktree_path
                        || previous.worktree_removed != thread.worktree_removed
                });
                self.threads.insert(id.clone(), *thread);
                change.threads.push(id);
            }
            EnvEvent::ThreadRemoved { thread_id } => {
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
                self.agents = agents;
                change.agents = true;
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
                change.settings = self.settings != *settings;
                self.settings = *settings;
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
            delegation_result: None,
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
            worktree_recovery: None,
            worktree_setup: None,
            branch: None,
            local_checkout_branch: None,
            git_status: None,
            pull_requests: Vec::new(),
            issues: Vec::new(),
            context_updated_at: None,
            latest_user_message_at: None,
            pending_request: None,
            background: Vec::new(),
            archived: false,
            created_by: Default::default(),
            creation_source: Default::default(),
            organization: Default::default(),
            created_at: 0,
            updated_at,
        }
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
        use crate::background::{pending, running_subagents};
        use serde_json::json;

        let mut summary = thread("parent", None, 0);
        summary.status = ThreadStatus::Running;
        assert_eq!(running_subagents(&summary), 0);
        summary.background = serde_json::from_value(json!([
            {"task_id":"server","kind":"command","command":"npm start"},
            {"task_id":"review","kind":"subagent","label":"Review","child_thread_id":"child-a"},
            {"task_id":"audit","kind":"subagent","label":"Audit"},
            {"task_id":"monitor","kind":"monitor","command":"tail -f log","awaited":true}
        ]))
        .unwrap();
        summary.pull_requests.push(watched_pr());
        assert!(pending(&summary, summary.status).is_empty());
        assert_eq!(running_subagents(&summary), 2);
        summary.status = ThreadStatus::Completed;
        assert_eq!(running_subagents(&summary), 2);
        summary.background.retain(|work| work.task_id != "review");
        assert_eq!(running_subagents(&summary), 1);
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
        assert!(update(&mut env, 2, &second).thread_list);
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
        assert!(update(&mut env, 6, &second).thread_list);
        assert_eq!(env.worktree_member_counts()["/tree"], 1);
        assert_eq!(env.worktree_member_counts()["/another"], 1);
        env.apply(
            7,
            EnvEvent::ThreadRemoved {
                thread_id: second.thread_id,
            },
        );
        assert!(!env.worktree_member_counts().contains_key("/another"));
        env.apply(
            8,
            EnvEvent::ProjectRemoved {
                project_id: first.project_id,
            },
        );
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
        let other = crate::workspace::worktree_options(&env, &ProjectId::from_raw("other"), &refs);
        assert!(other.prefer_worktree);
        assert!(!other.start_from_origin);
        refs.refs.branches.clear();
        assert!(!crate::workspace::worktree_options(&env, &project, &refs).prefer_worktree);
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
