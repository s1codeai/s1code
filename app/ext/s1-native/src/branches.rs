use nsh_core::prelude::*;
use s1_client_core::branch_picker::{self, BranchPicker};
use s1_protocol::ids::{ProjectId, ThreadId};
use s1_protocol::ops::{ThreadSelectBranch, VcsCreateRef, VcsListRefs, VcsSwitchRef};
use s1_protocol::workbench::{VcsRef, VcsRefFailure, WorkspaceSearchRoot};

use crate::codes::{BranchFailure, FailureCode};
use crate::rpc::{self, Failure};
use crate::state::with_store;

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct BranchEntryView {
    pub name: String,
    pub current: bool,
    pub default_branch: bool,
    pub remote: bool,
    pub other_worktree: bool,
    pub worktree_path: Option<String>,
}

impl From<&VcsRef> for BranchEntryView {
    fn from(entry: &VcsRef) -> Self {
        let worktree_path = if entry.current {
            None
        } else {
            entry.worktree_path.clone()
        };
        Self {
            name: entry.name.clone(),
            current: entry.current,
            default_branch: entry.is_default,
            remote: entry.is_remote == Some(true),
            other_worktree: worktree_path.is_some(),
            worktree_path,
        }
    }
}

#[derive(Default, JsObject)]
pub struct BranchPickerView {
    pub entries: Vec<BranchEntryView>,
    pub has_more: bool,
    pub create_candidate: Option<String>,
    pub pull_request_reference: Option<String>,
    pub invalid_query: bool,
    pub error: Option<FailureCode>,
}

#[derive(JsObject)]
pub struct BranchActionView {
    pub error: Option<FailureCode>,
    pub reason: Option<BranchFailure>,
}

impl From<Failure> for BranchActionView {
    fn from(failure: Failure) -> Self {
        Self {
            error: Some(failure.code),
            reason: failure
                .text("reason")
                .and_then(VcsRefFailure::parse)
                .map(Into::into),
        }
    }
}

pub fn known(env_id: &str, root: &WorkspaceSearchRoot, query: &str) -> Option<BranchPickerView> {
    let refs = with_store(env_id, |store| store.known_branches(root, query)).flatten()?;
    Some(BranchPickerView {
        entries: refs.iter().map(BranchEntryView::from).collect(),
        ..Default::default()
    })
}

pub async fn load(
    env_id: &str,
    root: WorkspaceSearchRoot,
    query: &str,
    more: bool,
    refresh: bool,
) -> Option<BranchPickerView> {
    if !more
        && !refresh
        && let Some(local) = crate::live::with_live(env_id, |live| {
            let picker = &mut live.store.branches;
            picker
                .filter_loaded(&root, query)
                .then(|| picker_view(picker, true))
        })
        .flatten()
    {
        return Some(local);
    }
    let (slot, (generation, params)) = crate::live::with_live(env_id, |live| {
        Some((
            live.generation,
            live.store.branches.begin(&root, query, more, refresh)?,
        ))
    })??;
    let response = rpc::call::<VcsListRefs>(env_id, &params).await;
    match response {
        Ok(page) => crate::live::with_live(env_id, |live| {
            let repo = page.is_repo;
            let picker = &mut live.store.branches;
            (live.generation == slot && picker.complete(generation, page))
                .then(|| picker_view(picker, repo))
        })?,
        Err(failure) => Some(BranchPickerView {
            error: Some(failure.code),
            ..Default::default()
        }),
    }
}

fn picker_view(picker: &BranchPicker, repo: bool) -> BranchPickerView {
    BranchPickerView {
        entries: picker.refs().iter().map(BranchEntryView::from).collect(),
        has_more: picker.has_more(),
        create_candidate: repo.then(|| picker.create_candidate()).flatten(),
        pull_request_reference: repo.then(|| picker.pull_request_reference()).flatten(),
        invalid_query: picker.invalid_query(),
        error: None,
    }
}

pub async fn pick(env_id: &str, thread: ThreadId, text: String, create: bool) -> BranchActionView {
    action_view(pick_branch(env_id, &thread, text, create).await)
}

pub async fn pick_in_project(
    env_id: &str,
    project: ProjectId,
    text: String,
    create: bool,
) -> BranchActionView {
    action_view(pick_project_branch(env_id, &project, text, create).await)
}

fn action_view(result: Result<(), Failure>) -> BranchActionView {
    match result {
        Ok(()) => BranchActionView {
            error: None,
            reason: None,
        },
        Err(failure) => failure.into(),
    }
}

async fn pick_project_branch(
    env_id: &str,
    project: &ProjectId,
    text: String,
    create: bool,
) -> Result<(), Failure> {
    let session = rpc::session(env_id)?;
    if create {
        let params =
            branch_picker::create_in_project(project, &text).ok_or(FailureCode::InvalidParams)?;
        session.request::<VcsCreateRef>(&params).await?;
    } else {
        let params = branch_picker::select_in_project(project, text);
        session.request::<VcsSwitchRef>(&params).await?;
    }
    Ok(())
}

async fn pick_branch(
    env_id: &str,
    id: &ThreadId,
    text: String,
    create: bool,
) -> Result<(), Failure> {
    let session = rpc::session(env_id)?;
    let (thread, status) = with_store(env_id, |store| {
        let thread = store.env().thread(id)?;
        Some((thread.clone(), store.status(thread)))
    })
    .flatten()
    .ok_or(FailureCode::UnknownThread)?;
    if !branch_picker::can_pick(&thread, status) {
        return Err(FailureCode::ThreadBusy.into());
    }
    if create {
        let params =
            branch_picker::create(&thread, status, &text).ok_or(FailureCode::InvalidParams)?;
        session.request::<VcsCreateRef>(&params).await?;
    } else {
        let params =
            branch_picker::select(&thread, status, text).ok_or(FailureCode::InvalidParams)?;
        session.request::<ThreadSelectBranch>(&params).await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn worktree_path_identifies_other_checkouts_only() {
        let mut reference = VcsRef {
            name: "feature".into(),
            is_remote: None,
            remote_name: None,
            upstream_ref: None,
            current: true,
            is_default: false,
            worktree_path: Some("/workspace/feature".into()),
        };
        let current = BranchEntryView::from(&reference);
        assert!(!current.other_worktree);
        assert_eq!(current.worktree_path, None);

        reference.current = false;
        let other = BranchEntryView::from(&reference);
        assert!(other.other_worktree);
        assert_eq!(other.worktree_path.as_deref(), Some("/workspace/feature"));

        reference.worktree_path = None;
        let unclaimed = BranchEntryView::from(&reference);
        assert!(!unclaimed.other_worktree);
        assert_eq!(unclaimed.worktree_path, None);
    }
}
