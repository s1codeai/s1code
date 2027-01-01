use s1_protocol::ids::ThreadId;

use super::registry::Capability;
use super::tools::ToolName;
use crate::store::{Store, StoreResult};

s1_protocol::string_enum! {
    pub enum Role {
        Chat => "chat",
        ProjectLead => "project_lead",
        ProjectChat => "project_chat",
    }
}

const EVERY: &[Role] = Role::ALL;
const CHAT: &[Role] = &[Role::Chat];
const PROJECT: &[Role] = &[Role::ProjectLead, Role::ProjectChat];
const TASK_CHAT: &[Role] = &[Role::ProjectChat];
const LEAD: &[Role] = &[Role::ProjectLead];
const DELEGATES: &[Role] = &[Role::Chat, Role::ProjectLead];
const NOT_THE_LEAD: &[Role] = &[Role::Chat, Role::ProjectChat];

pub(super) const ROLE_ARGUMENTS: &[(ToolName, &str, &[Role])] = &[
    (ToolName::PreviewOpen, "show", CHAT),
    (ToolName::DelegateTask, "weight", LEAD),
    (ToolName::ThreadSend, "weight", LEAD),
];

const ON_THE_LIST_NOW: &[ToolName] = &[
    ToolName::OrchestratorCapabilities,
    ToolName::DelegateTask,
    ToolName::TaskStatus,
    ToolName::TaskCancel,
];

impl Role {
    pub(crate) fn of(store: &Store, thread: &ThreadId) -> StoreResult<Self> {
        Ok(match store.workstream_root(thread)? {
            Some(project) if project == *thread => Self::ProjectLead,
            Some(_) => Self::ProjectChat,
            None => Self::Chat,
        })
    }

    pub(crate) fn may_use(self, tool: ToolName) -> bool {
        tool.roles().contains(&self)
    }

    pub(crate) fn lists(self, tool: ToolName) -> bool {
        self.may_use(tool) && !(self == Self::ProjectLead && ON_THE_LIST_NOW.contains(&tool))
    }

    pub(super) fn refusal(self) -> &'static str {
        match self {
            Self::Chat => "Only a Project and its chats have this tool.",
            Self::ProjectLead => "A Project's main chat does not have this tool.",
            Self::ProjectChat => {
                "A Project's chat does not have this tool. Name what is missing in your last message, the main chat takes it from there."
            }
        }
    }
}

impl ToolName {
    pub(super) fn roles(self) -> &'static [Role] {
        match self {
            Self::ThreadList
            | Self::ThreadRead
            | Self::WorkspaceList
            | Self::WorkspaceRead
            | Self::ThreadSend
            | Self::ThreadInterrupt
            | Self::SubmitOutput
            | Self::Queue
            | Self::PendingRequest
            | Self::ThreadUpdate
            | Self::ThreadOrganize
            | Self::ThreadConfigure
            | Self::ThreadSearch
            | Self::WorktreeStatus
            | Self::WorktreeList
            | Self::AttachmentPrepareUpload
            | Self::AttachmentDiscard
            | Self::ThreadSendAttachments
            | Self::BackgroundWait
            | Self::LinkPullRequest
            | Self::LinkPullRequests
            | Self::UnlinkPullRequest
            | Self::UnlinkPullRequests
            | Self::ListThreadPullRequests
            | Self::ReadPullRequest
            | Self::CreatePullRequest
            | Self::UpdatePullRequest
            | Self::MergePullRequest
            | Self::RespondToPullRequest
            | Self::ReviewPullRequest
            | Self::WatchPullRequest
            | Self::UnwatchPullRequest
            | Self::CiLogs
            | Self::CiRerun
            | Self::ListIssues
            | Self::ReadIssue
            | Self::CreateIssue
            | Self::CommentOnIssue
            | Self::SetIssueState
            | Self::LinkIssue
            | Self::UnlinkIssue
            | Self::ListThreadIssues
            | Self::EnvironmentLinks
            | Self::EnvironmentLink
            | Self::EnvironmentUnlink
            | Self::EnvironmentRead
            | Self::EnvironmentPreferencesUpdate
            | Self::WritePullRequestGuides
            | Self::ReadPullRequestGuide
            | Self::RequestSecret
            | Self::PreviewOpen
            | Self::PreviewStatus
            | Self::PreviewSnapshot
            | Self::PreviewNavigate
            | Self::PreviewAct
            | Self::PreviewWaitFor
            | Self::ToolSearch => EVERY,
            Self::OrchestratorCapabilities
            | Self::DelegateTask
            | Self::TaskStatus
            | Self::TaskCancel => DELEGATES,
            Self::ThreadWait | Self::WorktreeHandoff => NOT_THE_LEAD,
            Self::HtmlRender
            | Self::SendToUser
            | Self::ThreadLaunch
            | Self::CreateThreads
            | Self::ThreadTransfer
            | Self::ThreadHandoff
            | Self::WorkspaceClone
            | Self::WorkspaceCreate
            | Self::WorkspaceUpdate
            | Self::WorkspaceDelete => CHAT,
            Self::WorkstreamPost
            | Self::WorkstreamAsk
            | Self::WorkstreamMemory
            | Self::WorkstreamFiles => PROJECT,
            Self::WorkstreamBrief
            | Self::WorkstreamGoal
            | Self::WorkstreamSchedule
            | Self::WorkstreamWatch
            | Self::WorkstreamModels
            | Self::ProjectTasks => LEAD,
            Self::ProjectReport => TASK_CHAT,
        }
    }

    pub(super) fn needs(self) -> Option<Capability> {
        if self.preview() {
            return Some(Capability::Browser);
        }
        if self.issue() {
            return Some(Capability::Issues);
        }
        if self.pull_request() {
            return Some(Capability::PullRequests);
        }
        if self.linked_environment() {
            return Some(Capability::PeerLinks);
        }
        (self == Self::BackgroundWait).then_some(Capability::BackgroundWait)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn missing(role: Role) -> Vec<&'static str> {
        ToolName::ALL
            .iter()
            .filter(|tool| !role.may_use(**tool))
            .map(|tool| tool.as_str())
            .collect()
    }

    #[test]
    fn each_role_lacks_what_it_cannot_use() {
        assert_eq!(
            missing(Role::ProjectLead),
            [
                "s1_workspace_clone",
                "s1_thread_wait",
                "s1_thread_launch",
                "create_threads",
                "s1_thread_transfer",
                "s1_worktree_handoff",
                "s1_workspace_create",
                "s1_workspace_update",
                "s1_workspace_delete",
                "s1_thread_handoff",
                "send_to_user",
                "html_render",
                "project_report",
            ]
        );
        assert_eq!(
            missing(Role::ProjectChat),
            [
                "orchestrator_capabilities",
                "delegate_task",
                "task_status",
                "task_cancel",
                "s1_workspace_clone",
                "s1_thread_launch",
                "create_threads",
                "s1_thread_transfer",
                "s1_workspace_create",
                "s1_workspace_update",
                "s1_workspace_delete",
                "s1_thread_handoff",
                "send_to_user",
                "html_render",
                "project_brief",
                "project_goal",
                "project_schedule",
                "project_watch",
                "project_models",
                "project_tasks",
            ]
        );
        assert!(
            missing(Role::Chat)
                .iter()
                .all(|tool| tool.starts_with("project_"))
        );
    }
}
