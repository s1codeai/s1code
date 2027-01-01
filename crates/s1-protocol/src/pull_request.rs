use std::num::NonZeroU32;

use serde::{Deserialize, Serialize};

use crate::settings::deserialize_nullable_update;
use crate::{ProjectId, ThreadId};

mod chains;
pub use chains::derived_parents;
pub mod panel;
pub mod tools;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThreadWatchPullRequestParams {
    #[serde(flatten)]
    pub target: panel::PullRequestPanelTarget,
    pub watching: bool,
}

crate::string_enum! {
    pub enum PullRequestState { Open => "open", Closed => "closed", Merged => "merged" }
}

crate::string_enum! {
    pub enum PullRequestChecksState { Passing => "passing", Failing => "failing", Pending => "pending" }
}

crate::string_enum! {
    pub enum PullRequestMergeability {
        Mergeable => "mergeable", Conflicting => "conflicting", Unknown => "unknown",
    }
}

crate::string_enum! {
    pub enum PullRequestReviewDecision {
        Approved => "approved", ChangesRequested => "changes-requested", ReviewRequired => "review-required",
    }
}

crate::string_enum! {
    pub enum PullRequestMergeMethod {
        Merge => "merge", Squash => "squash", Rebase => "rebase", FastForward => "fast-forward",
    }
}

crate::string_enum! {
    pub enum PullRequestWatchUntil { Checks => "checks", Merged => "merged" }
}

crate::string_enum! {
    pub enum PullRequestCheckStatus {
        Pending => "pending", ActionRequired => "action-required", Success => "success",
        Failure => "failure", Skipped => "skipped", Neutral => "neutral", Cancelled => "cancelled",
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PullRequestCheck {
    pub name: String,
    pub status: PullRequestCheckStatus,
    pub description: Option<String>,
    pub url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub required: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub placeholder: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub run_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub started_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub completed_at: Option<String>,
}

crate::string_enum! {
    pub enum ThreadPullRequestLinkSource {
        Manual => "manual", Created => "created", Agent => "agent", Stack => "stack",
        StackDismissed => "stack-dismissed",
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GitStatusPullRequest {
    pub number: NonZeroU32,
    pub title: String,
    pub url: String,
    pub base_ref: String,
    pub head_ref: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub head_sha: Option<String>,
    pub state: PullRequestState,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub is_draft: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub merged_at: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ThreadPullRequestKey {
    pub host: String,
    pub repository: String,
    pub number: NonZeroU32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThreadLinkPullRequestParams {
    pub thread_id: ThreadId,
    pub url: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThreadUnlinkPullRequestParams {
    pub thread_id: ThreadId,
    #[serde(flatten)]
    pub key: ThreadPullRequestKey,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PullRequestIdentity {
    #[serde(flatten)]
    pub key: ThreadPullRequestKey,
    pub url: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PullRequestActor {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub is_bot: Option<bool>,
    pub login: String,
    pub name: Option<String>,
    pub avatar_url: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThreadPullRequestSnapshot {
    pub state: PullRequestState,
    pub title: String,
    pub head_branch: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub head_sha: Option<String>,
    pub base_branch: String,
    pub is_draft: bool,
    pub updated_at: Option<String>,
    pub synced_at: String,
    pub author: Option<PullRequestActor>,
    pub closed_at: Option<String>,
    pub merged_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub additions: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub deletions: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub changed_files: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub comment_count: Option<u32>,
    pub review_decision: Option<PullRequestReviewDecision>,
    pub checks_state: Option<PullRequestChecksState>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub check_statuses: Option<Vec<PullRequestCheckStatus>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mergeability: Option<PullRequestMergeability>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rebase_required: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThreadPullRequestLink {
    #[serde(flatten)]
    pub identity: PullRequestIdentity,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub repository_web_url: Option<String>,
    pub source: ThreadPullRequestLinkSource,
    pub linked_at: String,
    pub snapshot: Option<ThreadPullRequestSnapshot>,
    pub stack: Option<ThreadPullRequestStack>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub watch: Option<ThreadPullRequestWatch>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ended_watch: Option<ThreadPullRequestWatch>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub merge_wait: Option<PullRequestMergeWait>,
}

impl ThreadPullRequestLink {
    pub fn watch_task(&self) -> Option<crate::task::BackgroundWork> {
        let watch = self
            .watch
            .as_ref()
            .filter(|_| self.source != ThreadPullRequestLinkSource::StackDismissed)?;
        let key = &self.identity.key;
        Some(crate::task::BackgroundWork {
            task_id: format!(
                "pull-request-watch:{}/{}#{}",
                key.host.to_ascii_lowercase(),
                key.repository.to_ascii_lowercase(),
                key.number
            ),
            item_id: None,
            kind: crate::task::BackgroundKind::Monitor,
            label: None,
            command: None,
            progress: None,
            child_thread_id: None,
            pull_request_number: Some(u64::from(key.number.get())),
            started_at: None,
            scheduled_at: None,
            awaited: watch.checks_pending != Some(false)
                || watch.until == Some(PullRequestWatchHold::Merged)
                || self
                    .snapshot
                    .as_ref()
                    .is_some_and(|snapshot| snapshot.state == PullRequestState::Merged),
            needs_user_action: false,
            delegated: false,
            queued: false,
        })
    }
}

impl ThreadPullRequestKey {
    pub fn matches(&self, other: &Self) -> bool {
        self.number == other.number
            && self.host.eq_ignore_ascii_case(&other.host)
            && self.repository.eq_ignore_ascii_case(&other.repository)
    }
}

pub(crate) fn numbered_page<'a>(
    url: &'a str,
    kind: &str,
) -> Option<(&'a str, &'a str, NonZeroU32)> {
    let (host, path) = url.trim().strip_prefix("https://")?.split_once('/')?;
    let (repository, rest) = path.rsplit_once(kind)?;
    let number = rest.trim_end_matches('/').parse().ok()?;
    (repository.split('/').count() == 2).then_some((host, repository, number))
}

impl PullRequestIdentity {
    pub fn read(url: &str) -> Option<Self> {
        let (host, repository, number) = numbered_page(url, "/pull/")?;
        Some(Self {
            key: ThreadPullRequestKey {
                host: host.to_owned(),
                repository: repository.to_owned(),
                number,
            },
            url: url.trim().to_owned(),
        })
    }
}

impl ThreadPullRequestLink {
    pub fn new(
        identity: PullRequestIdentity,
        source: ThreadPullRequestLinkSource,
        linked_at: String,
    ) -> Self {
        Self {
            identity,
            repository_web_url: None,
            source,
            linked_at,
            snapshot: None,
            stack: None,
            watch: None,
            ended_watch: None,
            merge_wait: None,
        }
    }
}

impl GitStatusPullRequest {
    pub fn branch_link(&self) -> Option<ThreadPullRequestLink> {
        let identity =
            PullRequestIdentity::read(&self.url).filter(|read| read.key.number == self.number)?;
        let at = self.updated_at.clone().unwrap_or_default();
        let source = ThreadPullRequestLinkSource::Created;
        let link = ThreadPullRequestLink::new(identity, source, at.clone());
        Some(ThreadPullRequestLink {
            snapshot: Some(ThreadPullRequestSnapshot {
                state: self.state,
                title: self.title.clone(),
                head_branch: self.head_ref.clone(),
                head_sha: self.head_sha.clone(),
                base_branch: self.base_ref.clone(),
                is_draft: self.is_draft.unwrap_or_default(),
                updated_at: self.updated_at.clone(),
                synced_at: at,
                closed_at: None,
                merged_at: self.merged_at.clone(),
                author: None,
                additions: None,
                deletions: None,
                changed_files: None,
                comment_count: None,
                review_decision: None,
                checks_state: None,
                check_statuses: None,
                mergeability: None,
                rebase_required: None,
            }),
            ..link
        })
    }
}

impl crate::model::ThreadSummary {
    pub fn can_watch_pull_requests(&self) -> bool {
        !self.archived
            && !self.worktree_removed
            && !self.organization.is_done()
            && self.organization.done_at.is_none()
            && (self.parent_thread_id.is_none()
                || self.creation_source == crate::model::CreationSource::SideChat)
    }
}

pub fn visible_pull_requests(thread: &crate::model::ThreadSummary) -> Vec<ThreadPullRequestLink> {
    let mut links: Vec<_> = thread
        .pull_requests
        .iter()
        .filter(|link| link.source != ThreadPullRequestLinkSource::StackDismissed)
        .cloned()
        .collect();
    if let Some(branch) = thread
        .git_status
        .as_ref()
        .and_then(|status| status.pr.as_deref())
        .and_then(GitStatusPullRequest::branch_link)
        && !thread
            .pull_requests
            .iter()
            .any(|link| link.identity.key.matches(&branch.identity.key))
    {
        links.insert(0, branch);
    }
    links
}

pub fn upsert_pull_request(
    thread: &mut crate::model::ThreadSummary,
    link: ThreadPullRequestLink,
) -> &mut ThreadPullRequestLink {
    let key = link.identity.key.clone();
    let saved = thread.pull_requests.iter().position(|saved| {
        saved.source != ThreadPullRequestLinkSource::StackDismissed
            && saved.identity.key.matches(&key)
    });
    let index = saved.unwrap_or_else(|| {
        thread
            .pull_requests
            .retain(|saved| !saved.identity.key.matches(&key));
        thread.pull_requests.push(link);
        thread.pull_requests.len() - 1
    });
    &mut thread.pull_requests[index]
}

pub fn dismiss_pull_request(
    thread: &mut crate::model::ThreadSummary,
    key: &ThreadPullRequestKey,
) -> bool {
    let shown = visible_pull_requests(thread);
    let Some(mut link) = shown
        .into_iter()
        .find(|link| link.identity.key.matches(key))
    else {
        return false;
    };
    thread
        .pull_requests
        .retain(|existing| !existing.identity.key.matches(key));
    link.source = ThreadPullRequestLinkSource::StackDismissed;
    link.watch = None;
    link.merge_wait = None;
    thread.pull_requests.push(link);
    true
}

crate::string_enum! {
    pub enum PullRequestWatchBaseline { All => "all", Checks => "checks" }
}

crate::string_enum! {
    pub enum PullRequestWatchHold { Merged => "merged" }
}

crate::string_enum! {
    pub enum PullRequestMergeStop {
        HeadChanged => "head-changed", ChecksFailed => "checks-failed", Conflicts => "conflicts",
        ChangesRequested => "changes-requested", Draft => "draft", Behind => "behind",
        Rejected => "rejected",
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PullRequestMergeWait {
    pub method: PullRequestMergeMethod,
    pub head_sha: String,
    pub requested_at: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub delete_branch: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stopped: Option<PullRequestMergeStop>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThreadPullRequestWatch {
    pub started_at: String,
    pub head_sha: Option<String>,
    pub failed_checks: Vec<String>,
    pub passed: bool,
    #[serde(default)]
    pub passed_checks: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub owed_checks: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub awaiting_approval: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub approval_announced: Option<bool>,
    pub remarks_through: String,
    pub remark_ids: Vec<String>,
    pub conflicting: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rebase_required: Option<bool>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_nullable_update"
    )]
    pub merge_queue_removal_id: Option<Option<String>>,
    pub wakes: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repairs: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub awaiting_baseline: Option<PullRequestWatchBaseline>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_nullable_update"
    )]
    pub checks_awaited_since: Option<Option<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub checks_pending: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub until: Option<PullRequestWatchHold>,
}

crate::string_enum! {
    pub enum ThreadPullRequestStackKind { Native => "native" }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThreadPullRequestStack {
    pub kind: ThreadPullRequestStackKind,
    #[serde(flatten)]
    pub stack: PullRequestStack,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PullRequestStack {
    pub id: String,
    pub number: NonZeroU32,
    pub url: String,
    pub base: String,
    pub layers: Vec<PullRequestStackLayer>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PullRequestStackLayer {
    pub number: NonZeroU32,
    pub head_branch: String,
    pub state: PullRequestState,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub is_draft: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub head_sha: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PullRequestRef {
    pub project_id: ProjectId,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub host: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expected_account_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub allow_stale: Option<bool>,
    pub repository: String,
    pub number: NonZeroU32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PullRequestStackHead {
    pub number: NonZeroU32,
    pub head_sha: String,
}

crate::string_enum! {
    pub enum PullRequestAction {
        Merge => "merge", Ready => "ready", Draft => "draft", Close => "close", Reopen => "reopen",
        DeleteBranch => "delete-branch", UpdateBranch => "update-branch",
        EnableAutoMerge => "enable-auto-merge", DisableAutoMerge => "disable-auto-merge",
        Revert => "revert", ApproveWorkflows => "approve-workflows",
    }
}

crate::string_enum! {
    pub enum PullRequestUpdateMethod { Merge => "merge", Rebase => "rebase" }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PullRequestActionInput {
    #[serde(flatten)]
    pub reference: PullRequestRef,
    pub action: PullRequestAction,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stack_number: Option<NonZeroU32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expected_stack_heads: Option<Vec<PullRequestStackHead>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expected_head_sha: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub merge_method: Option<PullRequestMergeMethod>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub update_method: Option<PullRequestUpdateMethod>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reply_with_summary: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GitPullRequestRefInput {
    pub cwd: String,
    pub reference: String,
}

pub fn checkout_reference(input: &str) -> Option<String> {
    let input = input.trim();
    if reference_url_number(input).is_some() {
        return Some(input.to_owned());
    }
    let tokens = crate::shell::effective_words(input)?;
    let value = match tokens.as_slice() {
        [_, pr, checkout, reference]
            if crate::shell::program(&tokens) == Some("gh")
                && pr == "pr"
                && checkout == "checkout" =>
        {
            reference.as_str()
        }
        [value] if value == input => input,
        _ => return None,
    };
    let number = value.strip_prefix('#').unwrap_or(value);
    if number.bytes().all(|byte| byte.is_ascii_digit())
        && let Ok(number) = number.parse::<NonZeroU32>()
    {
        return Some(number.get().to_string());
    }
    reference_url_number(value).map(|_| value.to_owned())
}

fn reference_url_number(value: &str) -> Option<NonZeroU32> {
    let (host, path) = value
        .strip_prefix("https://")
        .or_else(|| value.strip_prefix("http://"))?
        .split_once('/')?;
    if host.is_empty() || value.chars().any(char::is_whitespace) {
        return None;
    }
    let mut parts = path.split(['?', '#']).next()?.split('/');
    let owner = parts.next()?;
    let repo = parts.next()?;
    if owner.is_empty() || repo.is_empty() || parts.next()? != "pull" {
        return None;
    }
    let number = parts.next()?;
    number
        .bytes()
        .all(|byte| byte.is_ascii_digit())
        .then_some(number)?
        .parse()
        .ok()
}

crate::string_enum! {
    pub enum GitPreparePullRequestThreadMode { Local => "local", Worktree => "worktree" }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GitPreparePullRequestThreadInput {
    #[serde(flatten)]
    pub target: GitPullRequestRefInput,
    pub mode: GitPreparePullRequestThreadMode,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub thread_id: Option<ThreadId>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GitResolvedPullRequest {
    pub number: NonZeroU32,
    pub title: String,
    pub url: String,
    pub base_branch: String,
    pub head_branch: String,
    pub state: PullRequestState,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GitPullRequestLocation {
    pub project_id: crate::ProjectId,
    pub branch: String,
    pub head_sha: String,
    pub worktree_path: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GitResolvePullRequestResult {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub checkout: Option<GitPullRequestLocation>,
    pub head_sha: Option<String>,
    pub pull_request: GitResolvedPullRequest,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GitPreparePullRequestThreadResult {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub head_sha: Option<String>,
    pub pull_request: GitResolvedPullRequest,
    pub branch: String,
    pub worktree_path: Option<String>,
    #[serde(default = "on_pull_request_head")]
    pub is_on_pull_request_head: bool,
}

fn on_pull_request_head() -> bool {
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::issue::ThreadIssueKey;

    #[test]
    fn a_link_is_read_the_same_way_everywhere() {
        let read = PullRequestIdentity::read(" https://github.com/Org/Repo/pull/42/ ").unwrap();
        assert_eq!(read.key.host, "github.com");
        assert_eq!(read.key.repository, "Org/Repo");
        assert_eq!(read.key.number.get(), 42);
        assert_eq!(read.url, "https://github.com/Org/Repo/pull/42/");
        let issue = ThreadIssueKey::read("https://github.com/Org/Repo/issues/7").unwrap();
        assert_eq!(
            (issue.scope.as_str(), issue.key.as_str()),
            ("Org/Repo", "7")
        );
        for other in [
            "http://github.com/Org/Repo/pull/42",
            "https://github.com/Repo/pull/42",
            "https://github.com/Org/Repo/pull/0",
            "https://github.com/Org/Repo/pull/42/files",
            "https://github.com/Org/Repo/issues/42",
            "#42",
        ] {
            assert!(PullRequestIdentity::read(other).is_none(), "{other}");
        }
    }

    #[test]
    fn a_dismissed_link_stays_hidden_until_it_is_linked_again() {
        let mut thread: crate::model::ThreadSummary = serde_json::from_value(serde_json::json!({
            "thread_id": "t", "project_id": "p", "title": "Links", "agent_id": "a",
            "agent_kind": "claude", "permission_mode": "auto-accept-edits", "status": "completed",
            "last_seq": 1, "created_at": 1, "updated_at": 1
        }))
        .unwrap();
        let identity = PullRequestIdentity::read("https://github.com/Org/Repo/pull/42").unwrap();
        let key = ThreadPullRequestKey {
            host: "GitHub.com".into(),
            repository: "org/repo".into(),
            number: identity.key.number,
        };
        let source = ThreadPullRequestLinkSource::Manual;
        let link = ThreadPullRequestLink::new(identity, source, "2027-01-01T00:00:00Z".into());
        upsert_pull_request(&mut thread, link.clone()).watch =
            Some(ThreadPullRequestWatch::default());
        upsert_pull_request(&mut thread, link.clone());
        assert_eq!(visible_pull_requests(&thread).len(), 1);
        assert!(thread.pull_requests[0].watch.is_some());

        assert!(dismiss_pull_request(&mut thread, &key));
        assert!(!dismiss_pull_request(&mut thread, &key));
        assert!(visible_pull_requests(&thread).is_empty());
        assert!(thread.pull_requests[0].watch.is_none());

        upsert_pull_request(&mut thread, link);
        assert_eq!(visible_pull_requests(&thread).len(), 1);
        assert_eq!(thread.pull_requests.len(), 1);
    }
}
