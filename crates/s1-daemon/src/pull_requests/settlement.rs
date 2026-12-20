use std::collections::HashMap;

use s1_protocol::ThreadId;
use s1_protocol::model::{ThreadSummary, parse_timestamp};
use s1_protocol::pull_request::{
    GitStatusPullRequest, PullRequestState, ThreadPullRequestKey, ThreadPullRequestLink,
    ThreadPullRequestLinkSource, ThreadPullRequestSnapshot,
};

use crate::engine::Engine;
use crate::forge::Priority;

pub(crate) fn settlement_branch(thread: &ThreadSummary) -> Option<&GitStatusPullRequest> {
    thread.worktree_path.as_ref()?;
    let branch = thread.branch.as_ref()?;
    let status = thread.git_status.as_ref()?;
    let pr = status.pr.as_deref()?;
    (thread.pull_requests.is_empty()
        && status.branch.as_ref() == Some(branch)
        && &pr.head_ref == branch)
        .then_some(pr)
}

enum Target {
    Link(Box<ThreadPullRequestLink>),
    Branch(GitStatusPullRequest),
}

impl Target {
    fn apply(
        self,
        current: &mut ThreadSummary,
        status: &GitStatusPullRequest,
        snapshot: &ThreadPullRequestSnapshot,
    ) {
        match self {
            Self::Link(previous) => {
                if let Some(link) = current
                    .pull_requests
                    .iter_mut()
                    .find(|link| **link == *previous)
                {
                    link.snapshot = Some(snapshot.clone());
                }
            }
            Self::Branch(previous) => {
                if settlement_branch(current) == Some(&previous)
                    && let Some(git) = &mut current.git_status
                {
                    git.pr = Some(Box::new(status.clone()));
                }
            }
        }
    }
}

fn needs_refresh(state: PullRequestState, merged_at: Option<&str>) -> bool {
    match state {
        PullRequestState::Open => true,
        PullRequestState::Merged => merged_at.and_then(parse_timestamp).is_none(),
        PullRequestState::Closed => false,
    }
}

fn targets(
    threads: impl Iterator<Item = ThreadSummary>,
) -> HashMap<ThreadPullRequestKey, Vec<(ThreadId, Target)>> {
    let mut groups = HashMap::<ThreadPullRequestKey, Vec<(ThreadId, Target)>>::new();
    for thread in threads {
        if let Some(pr) = settlement_branch(&thread)
            && needs_refresh(pr.state, pr.merged_at.as_deref())
            && let Some(link) = pr.branch_link()
        {
            groups
                .entry(link.identity.key)
                .or_default()
                .push((thread.thread_id.clone(), Target::Branch(pr.clone())));
        }
        for link in thread.pull_requests {
            if link.source != ThreadPullRequestLinkSource::StackDismissed
                && link.watch.is_none()
                && link
                    .snapshot
                    .as_ref()
                    .is_none_or(|s| needs_refresh(s.state, s.merged_at.as_deref()))
            {
                let mut key = link.identity.key.clone();
                key.host.make_ascii_lowercase();
                key.repository.make_ascii_lowercase();
                groups
                    .entry(key)
                    .or_default()
                    .push((thread.thread_id.clone(), Target::Link(Box::new(link))));
            }
        }
    }
    groups
}

impl Engine {
    pub(crate) async fn refresh_settlement_pulls(
        &self,
        threads: impl Iterator<Item = ThreadSummary>,
    ) {
        for (key, group) in targets(threads) {
            let pull = match self.linked_pull(&key, Priority::Background).await {
                Ok(pull) => pull,
                Err(error) => {
                    tracing::debug!(repository = %key.repository, number = %key.number, reason = %error.reason(), "could not refresh settlement pull request");
                    continue;
                }
            };
            let status = pull.status.clone();
            let snapshot = pull.linked_snapshot();
            for (id, target) in group {
                match self
                    .store()
                    .update_pull_requests(&id, |row| target.apply(row, &status, &snapshot))
                {
                    Ok(((), Some(thread))) => self.hub().thread_upserted(&thread),
                    Ok(((), None)) => {}
                    Err(error) => {
                        tracing::warn!(thread_id = %id, %error, "could not record settlement pull request")
                    }
                }
            }
        }
    }
}
