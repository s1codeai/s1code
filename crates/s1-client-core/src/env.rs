use std::collections::BTreeMap;

use s1_protocol::event::EnvEvent;
use s1_protocol::ids::{ProjectId, RequestId, ScheduledTaskId, ThreadId};
use s1_protocol::model::{AgentInfo, PendingPermission, ProjectSummary, ThreadSummary};
use s1_protocol::ops::EnvSnapshot;
use s1_protocol::project_clone::ProjectCloneSnapshot;
use s1_protocol::pull_request::PullRequestMergeMethod;
use s1_protocol::schedule::ScheduledTaskSummary;
use s1_protocol::settings::Settings;
use s1_protocol::steward::{Proposal, StewardDigest, StewardSummary};
use s1_protocol::update::DaemonUpdateState;
use s1_protocol::workbench::GitPullResult;
use s1_protocol::worktree::{WorktreeCleanupReport, WorktreeDiskPressure};

use crate::change::{advance, push_unique};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EnvChange {
    pub projects: bool,
    pub threads: Vec<ThreadId>,
    pub thread_list: bool,
    pub permissions: bool,
    pub agents: bool,
    pub settings: bool,
    pub worktrees: bool,
    pub disk_pressure: bool,
    pub daemon_update: bool,
    pub stewards: bool,
    pub steward_proposals: Vec<Proposal>,
    pub steward_digests: Vec<StewardDigest>,
    pub scheduled_tasks: bool,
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
            disk_pressure: true,
            daemon_update: true,
            stewards: true,
            steward_proposals: Vec::new(),
            steward_digests: Vec::new(),
            scheduled_tasks: true,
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
        self.disk_pressure |= other.disk_pressure;
        self.daemon_update |= other.daemon_update;
        self.stewards |= other.stewards;
        for proposal in other.steward_proposals {
            if let Some(existing) = self
                .steward_proposals
                .iter_mut()
                .find(|item| item.proposal_id == proposal.proposal_id)
            {
                *existing = proposal;
            } else {
                self.steward_proposals.push(proposal);
            }
        }
        for digest in other.steward_digests {
            if let Some(existing) = self
                .steward_digests
                .iter_mut()
                .find(|item| item.project_id == digest.project_id)
            {
                *existing = digest;
            } else {
                self.steward_digests.push(digest);
            }
        }
        self.scheduled_tasks |= other.scheduled_tasks;
        self.auto_pulls.extend(other.auto_pulls);
        for id in other.threads {
            push_unique(&mut self.threads, id);
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct EnvState {
    pub(crate) hydrated: bool,
    pub env_seq: u64,
    projects: BTreeMap<ProjectId, ProjectSummary>,
    project_clones: BTreeMap<ProjectId, ProjectCloneSnapshot>,
    threads: BTreeMap<ThreadId, ThreadSummary>,
    permissions: BTreeMap<RequestId, PendingPermission>,
    agents: Vec<AgentInfo>,
    settings: Settings,
    worktree_cleanup: Option<WorktreeCleanupReport>,
    disk_pressure: Option<WorktreeDiskPressure>,
    daemon_update: Option<DaemonUpdateState>,
    stewards: BTreeMap<ProjectId, StewardSummary>,
    scheduled_tasks: BTreeMap<ScheduledTaskId, ScheduledTaskSummary>,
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
            permissions: snapshot
                .permissions
                .into_iter()
                .map(|p| (p.request_id.clone(), p))
                .collect(),
            agents: snapshot.agents,
            settings: snapshot.settings,
            worktree_cleanup: snapshot.worktree_cleanup.map(|report| *report),
            disk_pressure: snapshot.worktree_disk_pressure.map(|pressure| *pressure),
            daemon_update: snapshot.daemon_update,
            stewards: snapshot
                .stewards
                .into_iter()
                .map(|steward| (steward.project_id.clone(), steward))
                .collect(),
            scheduled_tasks: snapshot
                .scheduled_tasks
                .into_iter()
                .map(|t| (t.task_id.clone(), t))
                .collect(),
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

    pub fn worktree_member_counts(&self) -> BTreeMap<&str, u32> {
        let mut counts = BTreeMap::new();
        for thread in self
            .threads
            .values()
            .filter(|thread| !thread.worktree_removed)
        {
            if let Some(path) = thread.worktree_path.as_deref() {
                *counts.entry(path).or_default() += 1;
            }
        }
        counts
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

    pub fn disk_pressure(&self) -> Option<&WorktreeDiskPressure> {
        self.disk_pressure.as_ref()
    }

    pub fn daemon_update(&self) -> Option<&DaemonUpdateState> {
        self.daemon_update.as_ref()
    }

    pub fn steward(&self, project_id: &ProjectId) -> Option<&StewardSummary> {
        self.stewards.get(project_id)
    }

    pub fn stewards(&self) -> impl Iterator<Item = &StewardSummary> {
        self.stewards.values()
    }

    pub fn scheduled_tasks(&self) -> impl Iterator<Item = &ScheduledTaskSummary> {
        let mut tasks: Vec<&ScheduledTaskSummary> = self.scheduled_tasks.values().collect();
        tasks.sort_by(|a, b| {
            a.created_at
                .cmp(&b.created_at)
                .then_with(|| a.title.cmp(&b.title))
                .then_with(|| a.task_id.cmp(&b.task_id))
        });
        tasks.into_iter()
    }

    pub fn scheduled_task(&self, id: &ScheduledTaskId) -> Option<&ScheduledTaskSummary> {
        self.scheduled_tasks.get(id)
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
                self.remove_project(&project_id, &mut change);
            }
            EnvEvent::ThreadUpserted { thread } => {
                let id = thread.thread_id.clone();
                change.thread_list = self.threads.insert(id.clone(), *thread).is_none();
                change.threads.push(id);
            }
            EnvEvent::ThreadRemoved { thread_id } => {
                self.remove_thread(&thread_id, &mut change);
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
            EnvEvent::WorktreeDiskPressureChanged { pressure } => {
                change.disk_pressure = self.disk_pressure != pressure;
                self.disk_pressure = pressure;
            }
            EnvEvent::WorktreeCleanupUpdated { report } => {
                self.worktree_cleanup = Some(report);
                change.worktrees = true;
            }
            EnvEvent::GitAutoPulled { project_id, result } => {
                change.auto_pulls.push((project_id, result));
            }
            EnvEvent::DaemonUpdateChanged { update } => {
                change.daemon_update = self.daemon_update != update;
                self.daemon_update = update;
            }
            EnvEvent::SettingsChanged { settings } => {
                change.settings = self.settings != *settings;
                self.settings = *settings;
            }
            EnvEvent::StewardUpdated { summary } => {
                let id = summary.project_id.clone();
                change.stewards = self.stewards.get(&id) != Some(&summary);
                self.stewards.insert(id, summary);
            }
            EnvEvent::StewardProposalUpdated { proposal } => {
                change.stewards = true;
                change.steward_proposals.push(*proposal);
            }
            EnvEvent::StewardDigestReady { digest } => {
                if let Some(steward) = self.stewards.get_mut(&digest.project_id) {
                    steward.last_digest = Some(digest.clone());
                }
                change.stewards = true;
                change.steward_digests.push(digest);
            }
            EnvEvent::ScheduledTaskUpserted { task } => {
                self.scheduled_tasks.insert(task.task_id.clone(), *task);
                change.scheduled_tasks = true;
            }
            EnvEvent::ScheduledTaskDeleted { task_id } => {
                change.scheduled_tasks = self.scheduled_tasks.remove(&task_id).is_some();
            }
        }
        change
    }

    fn remove_project(&mut self, project_id: &ProjectId, change: &mut EnvChange) {
        self.projects.remove(project_id);
        self.project_clones.remove(project_id);
        self.stewards.remove(project_id);
        self.threads.retain(|_, t| &t.project_id != project_id);
        let threads = &self.threads;
        self.permissions
            .retain(|_, p| threads.contains_key(&p.thread_id));
        let tasks_before = self.scheduled_tasks.len();
        self.scheduled_tasks
            .retain(|_, t| &t.project_id != project_id);
        change.projects = true;
        change.thread_list = true;
        change.permissions = true;
        change.stewards = true;
        change.scheduled_tasks = self.scheduled_tasks.len() != tasks_before;
    }

    fn remove_thread(&mut self, thread_id: &ThreadId, change: &mut EnvChange) {
        self.threads.remove(thread_id);
        self.permissions.retain(|_, p| &p.thread_id != thread_id);
        for task in self.scheduled_tasks.values_mut() {
            if task.thread_id.as_ref() == Some(thread_id) {
                task.thread_id = None;
                change.scheduled_tasks = true;
            }
        }
        change.thread_list = true;
        change.permissions = true;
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
            worktree_disk_pressure: None,
            daemon_update: None,
            stewards: vec![],
            scheduled_tasks: vec![],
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
            pending_request: None,
            archived: false,
            created_by: Default::default(),
            creation_source: Default::default(),
            organization: Default::default(),
            created_at: 0,
            updated_at,
        }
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
            worktree_disk_pressure: None,
            daemon_update: None,
            stewards: vec![],
            scheduled_tasks: vec![],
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
            worktree_disk_pressure: None,
            daemon_update: None,
            stewards: vec![],
            scheduled_tasks: vec![],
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

    #[test]
    fn folds_steward_summaries_proposals_and_digests() {
        use s1_protocol::ids::ProposalId;
        use s1_protocol::steward::{
            ProposalActionKind, ProposalPayload, ProposalStatus, StewardStatus,
        };

        let project_a = ProjectId::from_raw("prj_a");
        let project_b = ProjectId::from_raw("prj_b");
        let summary_a = StewardSummary {
            project_id: project_a.clone(),
            enabled: true,
            status: StewardStatus::Idle,
            open_proposal_count: 0,
            thread_id: Some(ThreadId::from_raw("thr_stew_a")),
            last_patrol_at: Some(100),
            next_patrol_at: Some(200),
            next_report_at: None,
            instruction_preview: None,
            last_digest: None,
        };
        let mut env = EnvState::from_snapshot(EnvSnapshot {
            env_seq: 1,
            projects: vec![],
            threads: vec![],
            permissions: vec![],
            agents: vec![],
            settings: Settings::default(),
            project_clones: vec![],
            worktree_cleanup: None,
            worktree_disk_pressure: None,
            daemon_update: None,
            stewards: vec![summary_a.clone()],
            scheduled_tasks: vec![],
        });
        assert_eq!(env.steward(&project_a), Some(&summary_a));
        assert_eq!(env.stewards().count(), 1);

        let unchanged = env.apply(
            2,
            EnvEvent::StewardUpdated {
                summary: summary_a.clone(),
            },
        );
        assert!(!unchanged.stewards);

        let updated_b = StewardSummary {
            project_id: project_b.clone(),
            enabled: true,
            status: StewardStatus::NeedsAttention,
            open_proposal_count: 2,
            thread_id: None,
            last_patrol_at: None,
            next_patrol_at: None,
            next_report_at: None,
            instruction_preview: None,
            last_digest: None,
        };
        let added = env.apply(
            3,
            EnvEvent::StewardUpdated {
                summary: updated_b.clone(),
            },
        );
        assert!(added.stewards);
        assert_eq!(env.stewards().count(), 2);

        let digest = StewardDigest {
            project_id: project_a.clone(),
            generated_at: 300,
            open_count: 1,
            auto_executed_count: 2,
            failed_ci_count: 1,
            reclaimable_bytes: 4096,
            stale_branch_count: 1,
            stale_worktree_count: 0,
            review_requested_count: 0,
            new_issue_count: 0,
            uncommitted_thread_count: 0,
            file_overlap_count: 0,
            unpushed_branch_count: 0,
            stalled_thread_count: 0,
        };
        let digest_change = env.apply(
            4,
            EnvEvent::StewardDigestReady {
                digest: digest.clone(),
            },
        );
        assert!(digest_change.stewards);
        assert_eq!(digest_change.steward_digests, vec![digest.clone()]);
        assert_eq!(
            env.steward(&project_a).and_then(|s| s.last_digest.as_ref()),
            Some(&digest)
        );

        let proposal = Proposal {
            proposal_id: ProposalId::from_raw("prp_1"),
            project_id: project_a.clone(),
            fingerprint: "branch:old".into(),
            action_kind: ProposalActionKind::DeleteMergedBranch,
            payload: ProposalPayload::MergedBranch {
                branch: "feat/old".into(),
                base_ref: Some("main".into()),
                remote_deleted: true,
            },
            status: ProposalStatus::Open,
            snoozed_until: None,
            child_thread_id: None,
            error_code: None,
            first_seen_at: 100,
            last_seen_at: 300,
            updated_at: 300,
        };
        let proposal_change = env.apply(
            5,
            EnvEvent::StewardProposalUpdated {
                proposal: Box::new(proposal.clone()),
            },
        );
        assert!(proposal_change.stewards);
        assert_eq!(proposal_change.steward_proposals, vec![proposal]);

        let removed = env.apply(
            6,
            EnvEvent::ProjectRemoved {
                project_id: project_a.clone(),
            },
        );
        assert!(removed.stewards);
        assert!(env.steward(&project_a).is_none());
        assert_eq!(env.steward(&project_b), Some(&updated_b));
    }

    #[test]
    fn scheduled_tasks_fold_upserts_deletes_and_cascades() {
        use s1_protocol::schedule::{ScheduledRunStatus, TaskSchedule};

        let mut env = EnvState::default();
        let task = ScheduledTaskSummary {
            task_id: ScheduledTaskId::from_raw("sch_1"),
            project_id: ProjectId::from_raw("prj_1"),
            thread_id: Some(ThreadId::from_raw("thr_1")),
            title: "Check".into(),
            prompt: "Run check".into(),
            schedule: TaskSchedule::Interval { every_ms: 60_000 },
            timezone: "UTC".into(),
            enabled: true,
            fresh_session: false,
            client_request_id: None,
            next_run_at: Some(120_000),
            last_scheduled_for: None,
            last_run_at: None,
            last_status: Some(ScheduledRunStatus::Pending),
            last_thread_id: None,
            last_error: None,
            created_at: 1,
            updated_at: 1,
        };
        assert!(
            env.apply(
                1,
                EnvEvent::ScheduledTaskUpserted {
                    task: Box::new(task.clone()),
                },
            )
            .scheduled_tasks
        );
        assert_eq!(env.scheduled_tasks().count(), 1);
        assert!(
            env.apply(
                2,
                EnvEvent::ThreadRemoved {
                    thread_id: ThreadId::from_raw("thr_1"),
                },
            )
            .scheduled_tasks
        );
        assert_eq!(env.scheduled_task(&task.task_id).unwrap().thread_id, None);
        assert!(
            env.apply(
                3,
                EnvEvent::ScheduledTaskDeleted {
                    task_id: task.task_id.clone(),
                },
            )
            .scheduled_tasks
        );
        assert_eq!(env.scheduled_tasks().count(), 0);
    }

    #[test]
    fn scheduled_tasks_sort_deterministically_by_created_at_title_and_id() {
        use s1_protocol::schedule::TaskSchedule;

        let make = |id: &str, title: &str, created_at: i64| ScheduledTaskSummary {
            task_id: ScheduledTaskId::from_raw(id),
            project_id: ProjectId::from_raw("prj_1"),
            thread_id: None,
            title: title.into(),
            prompt: "Run".into(),
            schedule: TaskSchedule::Interval { every_ms: 60_000 },
            timezone: "UTC".into(),
            enabled: true,
            fresh_session: true,
            client_request_id: None,
            next_run_at: None,
            last_scheduled_for: None,
            last_run_at: None,
            last_status: None,
            last_thread_id: None,
            last_error: None,
            created_at,
            updated_at: created_at,
        };

        let mut env = EnvState::default();
        for task in [
            make("sch_01", "Morning triage", 100),
            make("sch_03", "Check parser regressions", 100),
            make("sch_02", "Check parser regressions", 100),
            make("sch_04", "Later task", 200),
        ] {
            env.apply(
                env.env_seq + 1,
                EnvEvent::ScheduledTaskUpserted {
                    task: Box::new(task),
                },
            );
        }

        let ordered: Vec<(&str, &str)> = env
            .scheduled_tasks()
            .map(|task| (task.task_id.as_str(), task.title.as_str()))
            .collect();
        assert_eq!(
            ordered,
            vec![
                ("sch_02", "Check parser regressions"),
                ("sch_03", "Check parser regressions"),
                ("sch_01", "Morning triage"),
                ("sch_04", "Later task"),
            ]
        );
    }
}
