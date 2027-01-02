use std::collections::HashSet;
use std::path::Path;

use s1_protocol::ids::ProjectId;
use s1_protocol::model::{ThreadStatus, ThreadSummary};
use s1_protocol::workbench::{
    GitRef, ProjectWorktreeRefs, ThreadSelectBranchParams, VcsCreateRefParams, VcsListRefsParams,
    VcsListRefsResult, VcsRef, VcsSwitchRefParams, WorkspaceSearchRoot, fold_ref,
};

const PAGE_SIZE: u32 = 40;
const REMEMBERED_ROOTS: usize = 16;

pub fn displayed_branch(thread: &ThreadSummary) -> Option<&str> {
    match &thread.git_status {
        Some(status) => status.branch.as_deref(),
        None => thread.branch.as_deref(),
    }
}

pub fn available(thread: &ThreadSummary) -> bool {
    !thread.archived
        && !thread.handoff_frozen()
        && !thread.worktree_removed
        && thread.worktree_setup.is_none()
        && (thread.git_status.is_some() || thread.branch.is_some())
}

pub fn can_pick(thread: &ThreadSummary, status: ThreadStatus) -> bool {
    available(thread) && !status.is_busy()
}

pub fn local_checkout_drift(thread: &ThreadSummary) -> Option<(&str, &str)> {
    if thread.archived || thread.worktree_path.is_some() {
        return None;
    }
    let previous = thread.local_checkout_branch.as_deref()?;
    let current = thread.git_status.as_ref()?.branch.as_deref()?;
    (previous != current).then_some((previous, current))
}

pub fn target_worktree<'a>(
    project_checkout: &Path,
    active_worktree: Option<&'a Path>,
    occupied: Option<&'a Path>,
    default_branch: bool,
) -> Option<&'a Path> {
    match occupied {
        Some(checkout) => (checkout != project_checkout).then_some(checkout),
        None if default_branch => None,
        None => active_worktree,
    }
}

pub fn sanitize_new_ref(query: &str) -> String {
    query
        .split(|ch: char| ch.is_ascii_whitespace())
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("-")
}

fn valid_new_ref(name: &str) -> bool {
    !name.is_empty()
        && name != "HEAD"
        && !name.starts_with('-')
        && !name.ends_with('.')
        && !name.contains("..")
        && !name.contains("@{")
        && !name
            .bytes()
            .any(|byte| byte.is_ascii_control() || b" ~^:?*[\\".contains(&byte))
        && name
            .split('/')
            .all(|part| !part.is_empty() && !part.starts_with('.') && !part.ends_with(".lock"))
}

pub fn select(
    thread: &ThreadSummary,
    status: ThreadStatus,
    ref_name: String,
) -> Option<ThreadSelectBranchParams> {
    can_pick(thread, status).then(|| ThreadSelectBranchParams {
        thread_id: thread.thread_id.clone(),
        ref_name,
    })
}

pub fn create(
    thread: &ThreadSummary,
    status: ThreadStatus,
    query: &str,
) -> Option<VcsCreateRefParams> {
    can_pick(thread, status)
        .then(|| {
            create_in(
                WorkspaceSearchRoot::ThreadId(thread.thread_id.clone()),
                query,
            )
        })
        .flatten()
}

pub fn select_in_project(project: &ProjectId, ref_name: String) -> VcsSwitchRefParams {
    VcsSwitchRefParams {
        checkout: WorkspaceSearchRoot::ProjectId(project.clone()),
        ref_name,
    }
}

pub fn create_in_project(project: &ProjectId, query: &str) -> Option<VcsCreateRefParams> {
    create_in(WorkspaceSearchRoot::ProjectId(project.clone()), query)
}

fn create_in(checkout: WorkspaceSearchRoot, query: &str) -> Option<VcsCreateRefParams> {
    let ref_name = sanitize_new_ref(query);
    valid_new_ref(&ref_name).then_some(VcsCreateRefParams {
        checkout,
        ref_name,
        switch_ref: Some(true),
    })
}

#[derive(Clone, Debug, Default)]
pub struct BranchPicker {
    complete_refs: Option<Vec<VcsRef>>,
    root: Option<WorkspaceSearchRoot>,
    query: String,
    refs: Vec<VcsRef>,
    next_cursor: Option<u32>,
    generation: u64,
    remembered: Vec<(WorkspaceSearchRoot, Vec<VcsRef>)>,
}

fn matching(refs: &[VcsRef], search: &str) -> Vec<VcsRef> {
    let folded = fold_ref(search);
    refs.iter()
        .filter(|entry| fold_ref(&entry.name).contains(&folded))
        .cloned()
        .collect()
}

pub fn listed_refs(refs: &ProjectWorktreeRefs, current: Option<&str>) -> Vec<VcsRef> {
    let default = refs.refs.default_base.as_deref();
    let is_default = |entry: &GitRef| {
        default == Some(entry.name.as_str()) && entry.remote == refs.default_remote
    };
    let locals: HashSet<&str> = refs
        .refs
        .branches
        .iter()
        .filter_map(|entry| (!entry.remote).then_some(entry.name.as_str()))
        .collect();
    let shadowed = |entry: &GitRef| {
        entry.remote
            && entry
                .name
                .strip_prefix("origin/")
                .is_some_and(|name| locals.contains(name))
    };
    let mut listed: Vec<VcsRef> = refs
        .refs
        .branches
        .iter()
        .filter(|entry| !shadowed(entry))
        .map(|entry| VcsRef {
            name: entry.name.clone(),
            is_remote: Some(entry.remote),
            remote_name: None,
            upstream_ref: None,
            current: !entry.remote && current == Some(entry.name.as_str()),
            is_default: is_default(entry),
            worktree_path: None,
        })
        .collect();
    listed.sort_by_key(|entry| (!entry.current, !entry.is_default, entry.is_remote));
    listed
}

impl BranchPicker {
    pub fn reset(&mut self) {
        *self = Self {
            generation: self.generation.wrapping_add(1),
            remembered: std::mem::take(&mut self.remembered),
            ..Self::default()
        };
    }

    fn remembered(&self, root: &WorkspaceSearchRoot) -> Option<&[VcsRef]> {
        self.remembered
            .iter()
            .find_map(|(seen, refs)| (seen == root).then_some(refs.as_slice()))
    }

    pub fn known(
        &self,
        root: &WorkspaceSearchRoot,
        query: &str,
        learned: impl FnOnce() -> Option<Vec<VcsRef>>,
    ) -> Option<Vec<VcsRef>> {
        let search = sanitize_new_ref(query.trim_ascii());
        let mut refs = match self.remembered(root) {
            Some(refs) => matching(refs, &search),
            None => matching(&learned()?, &search),
        };
        refs.truncate(PAGE_SIZE as usize);
        Some(refs)
    }

    fn remember(&mut self, root: WorkspaceSearchRoot) {
        self.remembered.retain(|(seen, _)| *seen != root);
        if self.remembered.len() == REMEMBERED_ROOTS {
            self.remembered.remove(0);
        }
        self.remembered.push((root, self.refs.clone()));
    }

    pub fn filter_loaded(&mut self, root: &WorkspaceSearchRoot, query: &str) -> bool {
        let Some(all) = &self.complete_refs else {
            return false;
        };
        let query = query.trim_ascii();
        let search = sanitize_new_ref(query);
        if self.root.as_ref() != Some(root) || search.encode_utf16().count() > 4096 {
            return false;
        }
        self.generation = self.generation.wrapping_add(1);
        self.query = query.to_owned();
        self.refs = matching(all, &search);
        self.next_cursor = None;
        true
    }

    pub fn begin(
        &mut self,
        root: &WorkspaceSearchRoot,
        query: &str,
        more: bool,
        refresh: bool,
    ) -> Option<(u64, VcsListRefsParams)> {
        let query = query.trim_ascii();
        let search = sanitize_new_ref(query);
        let cursor = if more {
            if self.root.as_ref() != Some(root) || self.query != query {
                return None;
            }
            Some(self.next_cursor?)
        } else {
            self.complete_refs = None;
            self.root = Some(root.clone());
            self.query = query.to_owned();
            self.refs.clear();
            self.next_cursor = None;
            None
        };
        self.generation += 1;
        Some((
            self.generation,
            VcsListRefsParams {
                checkout: root.clone(),
                query: (!search.is_empty()).then_some(search),
                cursor,
                include_matching_remote_refs: None,
                ref_kind: None,
                refresh: refresh.then_some(true),
                limit: Some(PAGE_SIZE),
            },
        ))
    }

    pub fn complete(&mut self, generation: u64, page: VcsListRefsResult) -> bool {
        if generation != self.generation {
            return false;
        }
        for entry in page.refs {
            if !self.refs.iter().any(|seen| {
                seen.name == entry.name
                    && (seen.is_remote == Some(true)) == (entry.is_remote == Some(true))
            }) {
                self.refs.push(entry);
            }
        }
        self.next_cursor = page.next_cursor;
        if self.query.is_empty()
            && page.is_repo
            && self.next_cursor.is_none()
            && page.total_count <= PAGE_SIZE
            && page.total_count as usize == self.refs.len()
        {
            self.complete_refs = Some(self.refs.clone());
        }
        if self.query.is_empty()
            && page.is_repo
            && let Some(root) = self.root.clone()
        {
            self.remember(root);
        }
        true
    }

    pub fn refs(&self) -> &[VcsRef] {
        &self.refs
    }

    pub fn has_more(&self) -> bool {
        self.next_cursor.is_some()
    }

    pub fn create_candidate(&self) -> Option<String> {
        if self.pull_request_reference().is_some() {
            return None;
        }
        let name = sanitize_new_ref(&self.query);
        (valid_new_ref(&name)
            && !self
                .refs
                .iter()
                .any(|entry| entry.is_remote != Some(true) && entry.name == name))
        .then_some(name)
    }

    pub fn invalid_query(&self) -> bool {
        !self.query.is_empty()
            && self.pull_request_reference().is_none()
            && !valid_new_ref(&sanitize_new_ref(&self.query))
    }

    pub fn pull_request_reference(&self) -> Option<String> {
        (!self.query.bytes().all(|byte| byte.is_ascii_digit()))
            .then(|| s1_protocol::pull_request::checkout_reference(&self.query))
            .flatten()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn thread() -> ThreadSummary {
        serde_json::from_value(serde_json::json!({
            "thread_id":"thr_1", "project_id":"prj_1", "title":"test", "agent_id":"codex",
            "permission_mode":"approval-required", "status":"idle", "last_seq":0,
            "branch":"last", "local_checkout_branch":"last", "created_at":0,"updated_at":0
        }))
        .unwrap()
    }

    fn entry(name: &str) -> VcsRef {
        VcsRef {
            name: name.into(),
            is_remote: Some(false),
            remote_name: None,
            upstream_ref: None,
            current: false,
            is_default: false,
            worktree_path: None,
        }
    }

    #[test]
    fn live_detached_head_overrides_the_thread_branch_and_local_drift_requires_named_refs() {
        let mut thread = thread();
        assert_eq!(displayed_branch(&thread), Some("last"));
        thread.git_status = Some(Default::default());
        assert_eq!(displayed_branch(&thread), None);
        assert_eq!(local_checkout_drift(&thread), None);
        thread.git_status.as_mut().unwrap().branch = Some("current".into());
        assert_eq!(local_checkout_drift(&thread), Some(("last", "current")));
        thread.worktree_path = Some("/tree".into());
        assert_eq!(local_checkout_drift(&thread), None);
    }

    #[test]
    fn ref_selection_is_id_addressed_and_disabled_for_running_threads() {
        let thread = thread();
        let select = select(&thread, ThreadStatus::Idle, "feature/on-worktree".into()).unwrap();
        assert_eq!(select.thread_id, thread.thread_id);
        assert_eq!(select.ref_name, "feature/on-worktree");
        assert_eq!(
            create(&thread, ThreadStatus::Idle, "  feature  one\t two ")
                .unwrap()
                .ref_name,
            "feature-one-two"
        );
        for invalid in [
            "-f",
            "HEAD",
            "foo..bar",
            "foo/.hidden",
            "foo.lock/name",
            "/foo",
            "foo@{1}",
            "foo*",
        ] {
            assert!(
                create(&thread, ThreadStatus::Idle, invalid).is_none(),
                "{invalid}"
            );
        }
        assert!(create(&thread, ThreadStatus::Idle, "foo@").is_some());
        assert_eq!(sanitize_new_ref("topic\u{a0}one"), "topic\u{a0}one");
        assert!(super::select(&thread, ThreadStatus::Running, "main".into()).is_none());
        assert!(create(&thread, ThreadStatus::Running, "new").is_none());
    }

    #[test]
    fn only_a_complete_unfiltered_page_can_answer_other_queries() {
        let root = WorkspaceSearchRoot::ThreadId("thr_1".into());
        let other = WorkspaceSearchRoot::ThreadId("thr_2".into());
        let mut picker = BranchPicker::default();
        let mut page = VcsListRefsResult {
            is_repo: true,
            refs: vec![entry("main"), entry("Test-Branch"), entry("ΟΣ")],
            total_count: 3,
            ..Default::default()
        };
        let (generation, _) = picker.begin(&root, "", false, true).unwrap();
        assert!(picker.complete(generation, page.clone()));
        assert!(!picker.filter_loaded(&other, "test"));
        for (query, name) in [("test b", "Test-Branch"), ("οσ", "ΟΣ"), ("main", "main")] {
            assert!(picker.filter_loaded(&root, query));
            assert_eq!(picker.refs(), [entry(name)]);
        }
        assert_eq!(picker.create_candidate(), None);
        assert!(picker.filter_loaded(&root, ""));
        assert_eq!(picker.refs(), page.refs);
        let (generation, _) = picker.begin(&root, "", false, true).unwrap();
        page.next_cursor = Some(3);
        page.total_count = 4;
        picker.complete(generation, page.clone());
        assert!(!picker.filter_loaded(&root, "main"));
        let (generation, _) = picker.begin(&root, "test", false, false).unwrap();
        page.next_cursor = None;
        page.total_count = 3;
        picker.complete(generation, page.clone());
        assert!(!picker.filter_loaded(&root, "test"));
        let (generation, _) = picker.begin(&root, "", false, true).unwrap();
        picker.reset();
        assert!(!picker.complete(generation, page));
    }

    #[test]
    fn a_reopened_picker_lists_what_it_last_saw_while_the_next_page_is_on_its_way() {
        let root = WorkspaceSearchRoot::ProjectId("prj_1".into());
        let other = WorkspaceSearchRoot::ProjectId("prj_2".into());
        let mut picker = BranchPicker::default();
        assert_eq!(picker.known(&root, "", || None), None);
        let (generation, _) = picker.begin(&root, "", false, true).unwrap();
        let page = VcsListRefsResult {
            is_repo: true,
            refs: vec![entry("main"), entry("topic")],
            next_cursor: Some(40),
            total_count: 90,
            ..Default::default()
        };
        assert!(picker.complete(generation, page));
        picker.reset();
        picker.begin(&root, "", false, true).unwrap();
        assert!(picker.refs().is_empty());
        assert_eq!(
            picker.known(&root, "", || None),
            Some(vec![entry("main"), entry("topic")])
        );
        assert_eq!(
            picker.known(&root, " TOP", || None),
            Some(vec![entry("topic")])
        );
        assert_eq!(
            picker.known(&other, "", || Some(vec![entry("learned")])),
            Some(vec![entry("learned")])
        );
    }

    #[test]
    fn refs_learned_with_the_project_list_like_the_daemon_does() {
        let refs: ProjectWorktreeRefs = serde_json::from_value(serde_json::json!({
            "repository": true, "has_remote": true, "default_remote": true,
            "current_branch": "topic", "worktree_paths": [],
            "refs": { "default_base": "origin/main", "branches": [
                { "name": "newest", "remote": false },
                { "name": "topic", "remote": false },
                { "name": "origin/topic", "remote": true },
                { "name": "origin/main", "remote": true },
                { "name": "origin/other", "remote": true }
            ] }
        }))
        .unwrap();
        let listed = listed_refs(&refs, refs.current_branch.as_deref());
        let names: Vec<_> = listed.iter().map(|entry| entry.name.as_str()).collect();
        assert_eq!(names, ["topic", "origin/main", "newest", "origin/other"]);
        assert!(listed[0].current && listed[1].is_default);
    }

    #[test]
    fn pagination_keeps_unique_refs_and_rejects_old_search_results() {
        let thread = WorkspaceSearchRoot::ThreadId("thr_1".into());
        let project = WorkspaceSearchRoot::ProjectId("prj_1".into());
        let mut picker = BranchPicker::default();
        let (old, _) = picker.begin(&thread, "old", false, true).unwrap();
        let (new, params) = picker.begin(&thread, "new", false, false).unwrap();
        assert_eq!(params.query.as_deref(), Some("new"));
        assert!(!picker.complete(old, VcsListRefsResult::default()));
        assert_eq!(picker.create_candidate().as_deref(), Some("new"));
        assert!(picker.complete(
            new,
            VcsListRefsResult {
                refs: vec![entry("new")],
                next_cursor: Some(40),
                ..Default::default()
            }
        ));
        assert!(picker.create_candidate().is_none());
        let (more, params) = picker.begin(&thread, "new", true, false).unwrap();
        assert_eq!(params.cursor, Some(40));
        assert!(picker.complete(
            more,
            VcsListRefsResult {
                refs: vec![entry("new"), entry("new/another")],
                ..Default::default()
            }
        ));
        assert_eq!(picker.refs().len(), 2);
        assert!(!picker.has_more());
        assert!(picker.begin(&project, "new", true, false).is_none());
        let (_, params) = picker.begin(&project, "", false, false).unwrap();
        assert_eq!(params.checkout, project);
        assert!(picker.refs().is_empty());
    }

    #[test]
    fn project_checkouts_switch_and_create_refs_without_a_thread() {
        let project = ProjectId::from("prj_1");
        let switch = select_in_project(&project, "main".into());
        assert_eq!(
            switch.checkout,
            WorkspaceSearchRoot::ProjectId(project.clone())
        );
        assert_eq!(switch.ref_name, "main");
        let created = create_in_project(&project, " topic  one ").unwrap();
        assert_eq!(created.ref_name, "topic-one");
        assert_eq!(created.switch_ref, Some(true));
        assert!(create_in_project(&project, "HEAD").is_none());
    }

    #[test]
    fn reuses_a_branch_checkout_and_returns_to_the_project_for_the_default() {
        let project = Path::new("/repo");
        let current = Path::new("/tree/current");
        let other = Path::new("/tree/other");
        assert_eq!(
            target_worktree(project, Some(current), Some(other), true),
            Some(other)
        );
        assert_eq!(
            target_worktree(project, Some(current), Some(project), false),
            None
        );
        assert_eq!(target_worktree(project, Some(current), None, true), None);
        assert_eq!(
            target_worktree(project, Some(current), None, false),
            Some(current)
        );
    }
}
