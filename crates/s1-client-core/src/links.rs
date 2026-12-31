use s1_protocol::issue::{ThreadIssueKey, ThreadIssueLink, ThreadIssueLinkSource};
use s1_protocol::model::{ThreadSummary, Timestamp, format_timestamp};
use s1_protocol::pull_request::{
    PullRequestIdentity, ThreadPullRequestKey, ThreadPullRequestLink, ThreadPullRequestLinkSource,
    dismiss_pull_request, upsert_pull_request, visible_pull_requests,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LinkChange {
    AddPullRequest(PullRequestIdentity),
    DropPullRequest(ThreadPullRequestKey),
    Watch {
        key: ThreadPullRequestKey,
        watching: bool,
    },
    AddIssue {
        key: ThreadIssueKey,
        url: String,
    },
    DropIssue(ThreadIssueKey),
}

fn pull_request(row: &ThreadSummary, key: &ThreadPullRequestKey) -> Option<ThreadPullRequestLink> {
    visible_pull_requests(row)
        .into_iter()
        .find(|link| link.identity.key.matches(key))
}

fn has_issue(row: &ThreadSummary, key: &ThreadIssueKey) -> bool {
    row.issues.iter().any(|link| link.key.matches(key))
}

impl LinkChange {
    pub(crate) fn show(&self, row: &mut ThreadSummary, at: Timestamp) {
        match self {
            Self::AddPullRequest(identity) => {
                let known = row
                    .pull_requests
                    .iter()
                    .find(|link| link.identity.key.matches(&identity.key))
                    .and_then(|link| link.snapshot.clone());
                let source = ThreadPullRequestLinkSource::Manual;
                upsert_pull_request(
                    row,
                    ThreadPullRequestLink {
                        snapshot: known,
                        ..ThreadPullRequestLink::new(identity.clone(), source, format_timestamp(at))
                    },
                );
            }
            Self::DropPullRequest(key) => {
                dismiss_pull_request(row, key);
            }
            Self::Watch { key, watching } => {
                if let Some(link) = pull_request(row, key) {
                    let link = upsert_pull_request(row, link);
                    link.watch = watching.then(|| link.watch.take().unwrap_or_default());
                }
            }
            Self::AddIssue { key, url } => {
                if !has_issue(row, key) {
                    let display_key = format!("#{}", key.key);
                    row.issues.push(ThreadIssueLink {
                        key: key.clone(),
                        project_id: row.project_id.clone(),
                        url: url.clone(),
                        source: ThreadIssueLinkSource::Manual,
                        linked_at: format_timestamp(at),
                        title: display_key.clone(),
                        display_key,
                    });
                }
            }
            Self::DropIssue(key) => row.issues.retain(|link| !link.key.matches(key)),
        }
    }

    pub(crate) fn replaces(&self, earlier: &Self) -> bool {
        match (self, earlier) {
            (
                Self::AddPullRequest(PullRequestIdentity { key, .. }) | Self::DropPullRequest(key),
                Self::AddPullRequest(PullRequestIdentity { key: other, .. })
                | Self::DropPullRequest(other)
                | Self::Watch { key: other, .. },
            )
            | (Self::Watch { key, .. }, Self::Watch { key: other, .. }) => key.matches(other),
            (
                Self::AddIssue { key, .. } | Self::DropIssue(key),
                Self::AddIssue { key: other, .. } | Self::DropIssue(other),
            ) => key.matches(other),
            (Self::Watch { .. }, _)
            | (Self::AddPullRequest(_) | Self::DropPullRequest(_), _)
            | (Self::AddIssue { .. } | Self::DropIssue(_), _) => false,
        }
    }

    pub(crate) fn landed(&self, row: &ThreadSummary) -> bool {
        match self {
            Self::AddPullRequest(identity) => pull_request(row, &identity.key).is_some(),
            Self::DropPullRequest(key) => pull_request(row, key).is_none(),
            Self::Watch { key, watching } => {
                pull_request(row, key).is_none_or(|link| link.watch.is_some() == *watching)
            }
            Self::AddIssue { key, .. } => has_issue(row, key),
            Self::DropIssue(key) => !has_issue(row, key),
        }
    }
}
