use s1_protocol::workbench::GitActionInfo;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GitQuickAction {
    #[default]
    Unavailable,
    Initialize,
    Detached,
    Conflicts,
    Commit,
    CommitPush,
    CommitPushPr,
    PushCreatePr,
    CreatePr,
    Push,
    Pull,
    Diverged,
    NoRemote,
    NoCommitsToPush,
    Merged,
    UpToDate,
}

fn remote_moved(info: &GitActionInfo) -> bool {
    info.behind > 0 && !info.behind_base
}

pub fn can_commit(info: &GitActionInfo) -> bool {
    info.repo
        && info.branch.is_some()
        && !info.unresolved_conflicts
        && (info.dirty_files > 0 || info.merging)
}

pub fn can_pull(info: &GitActionInfo) -> bool {
    info.repo
        && info.branch.is_some()
        && info.has_upstream
        && info.behind > 0
        && info.ahead == 0
        && info.dirty_files == 0
        && !info.unresolved_conflicts
        && !info.merging
}

pub fn can_push(info: &GitActionInfo) -> bool {
    info.repo
        && info.branch.is_some()
        && info.has_remote
        && !info.merging
        && !info.unresolved_conflicts
        && !remote_moved(info)
        && (info.ahead > 0 || (!info.has_upstream && info.ahead_of_default > 0))
}

pub fn can_publish(info: &GitActionInfo) -> bool {
    info.repo
        && info.branch.is_some()
        && !info.has_remote
        && !info.merging
        && !info.unresolved_conflicts
}

fn pr_branch(info: &GitActionInfo) -> bool {
    info.can_create_pr
        && info.can_generate
        && info.branch_pr_absent
        && info.has_remote
        && !info.is_default_branch
        && !remote_moved(info)
        && !info.unresolved_conflicts
}

pub fn can_create_pr(info: &GitActionInfo) -> bool {
    pr_branch(info)
        && info.repo
        && info.branch.is_some()
        && !info.merging
        && !info.pr_merged
        && (info.ahead > 0 || info.ahead_of_default > 0)
}

pub fn resolve_quick_action(info: &GitActionInfo) -> GitQuickAction {
    use GitQuickAction::*;
    if !info.repo {
        return Initialize;
    }
    if info.branch.is_none() {
        return Detached;
    }
    if info.unresolved_conflicts {
        return Conflicts;
    }
    if info.dirty_files > 0 || info.merging {
        return if remote_moved(info) || !info.has_remote || info.merging || !info.can_generate {
            Commit
        } else if pr_branch(info) {
            CommitPushPr
        } else {
            CommitPush
        };
    }
    if !info.has_remote {
        return NoRemote;
    }
    if info.pr_merged {
        return Merged;
    }
    if can_create_pr(info) {
        return if info.ahead > 0 || !info.has_upstream {
            PushCreatePr
        } else {
            CreatePr
        };
    }
    if !info.has_upstream {
        return if info.ahead > 0 || info.ahead_of_default > 0 {
            Push
        } else {
            NoCommitsToPush
        };
    }
    if info.ahead > 0 {
        return if remote_moved(info) { Diverged } else { Push };
    }
    if info.behind > 0 {
        return Pull;
    }
    UpToDate
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quick_action_uses_changes_upstream_and_default_ref() {
        use GitQuickAction::*;
        let base = GitActionInfo {
            repo: true,
            branch: Some("main".into()),
            has_remote: true,
            has_upstream: true,
            is_default_branch: true,
            can_generate: true,
            ..Default::default()
        };
        for (dirty_files, ahead, behind, has_remote, expected) in [
            (1, 0, 0, true, CommitPush),
            (1, 0, 1, true, Commit),
            (1, 0, 0, false, Commit),
            (0, 2, 0, true, Push),
            (0, 0, 2, true, Pull),
            (0, 2, 2, true, Diverged),
            (0, 0, 0, true, UpToDate),
            (0, 0, 0, false, NoRemote),
        ] {
            assert_eq!(
                resolve_quick_action(&GitActionInfo {
                    dirty_files,
                    ahead,
                    behind,
                    has_remote,
                    ..base.clone()
                }),
                expected,
            );
        }
        assert_eq!(
            resolve_quick_action(&GitActionInfo {
                has_upstream: false,
                ..base.clone()
            }),
            NoCommitsToPush
        );
        assert_eq!(
            resolve_quick_action(&GitActionInfo {
                has_upstream: false,
                ahead_of_default: 2,
                ..base
            }),
            Push
        );
    }

    #[test]
    fn checkout_state_gates_the_primary_action_and_menu() {
        let mut info = GitActionInfo {
            repo: true,
            can_generate: true,
            has_remote: true,
            branch: Some("topic".into()),
            dirty_files: 1,
            ahead: 1,
            ..Default::default()
        };
        assert_eq!(resolve_quick_action(&info), GitQuickAction::CommitPush);
        assert!(can_commit(&info));
        assert!(can_push(&info));
        info.behind = 2;
        assert_eq!(resolve_quick_action(&info), GitQuickAction::Commit);
        assert!(can_commit(&info));
        assert!(!can_push(&info));
        info.branch = None;
        assert_eq!(resolve_quick_action(&info), GitQuickAction::Detached);
        assert!(!can_commit(&info));
        assert!(!can_push(&info));
        info.repo = false;
        assert_eq!(resolve_quick_action(&info), GitQuickAction::Initialize);
    }

    #[test]
    fn a_running_turn_leaves_every_action_available() {
        let dirty = GitActionInfo {
            repo: true,
            can_generate: true,
            has_remote: true,
            has_upstream: true,
            branch: Some("topic".into()),
            dirty_files: 1,
            ahead: 1,
            busy: true,
            ..Default::default()
        };
        assert_eq!(resolve_quick_action(&dirty), GitQuickAction::CommitPush);
        assert!(can_commit(&dirty));
        assert!(can_push(&dirty));
        let behind = GitActionInfo {
            dirty_files: 0,
            ahead: 0,
            behind: 1,
            ..dirty.clone()
        };
        assert_eq!(resolve_quick_action(&behind), GitQuickAction::Pull);
        assert!(can_pull(&behind));
        let local = GitActionInfo {
            has_remote: false,
            has_upstream: false,
            dirty_files: 0,
            ahead: 0,
            ..dirty
        };
        assert_eq!(resolve_quick_action(&local), GitQuickAction::NoRemote);
        assert!(can_publish(&local));
    }

    #[test]
    fn conflicts_block_writes_even_when_a_branch_has_commits_to_push() {
        let info = GitActionInfo {
            repo: true,
            branch: Some("topic".into()),
            dirty_files: 1,
            ahead: 2,
            has_remote: true,
            has_upstream: true,
            merging: true,
            unresolved_conflicts: true,
            ..Default::default()
        };
        assert_eq!(resolve_quick_action(&info), GitQuickAction::Conflicts);
        assert!(!can_commit(&info));
        assert!(!can_push(&info));
        assert!(!can_create_pr(&info));
    }

    #[test]
    fn creation_requires_confirmation_that_the_branch_has_no_open_request() {
        let info = GitActionInfo {
            repo: true,
            branch: Some("topic".into()),
            has_remote: true,
            can_generate: true,
            can_create_pr: true,
            ahead_of_default: 1,
            ..Default::default()
        };
        assert!(!can_create_pr(&info));
        assert_eq!(resolve_quick_action(&info), GitQuickAction::Push);
    }

    #[test]
    fn a_merged_branch_offers_nothing_until_it_holds_new_work() {
        use GitQuickAction::*;
        let merged = GitActionInfo {
            repo: true,
            branch: Some("topic".into()),
            can_create_pr: true,
            can_generate: true,
            branch_pr_absent: true,
            pr_merged: true,
            has_remote: true,
            has_upstream: true,
            ahead_of_default: 1,
            ..Default::default()
        };
        let remote_branch_deleted = GitActionInfo {
            has_upstream: false,
            ahead: 1,
            ..merged.clone()
        };
        let remote_branch_updated = GitActionInfo {
            behind: 1,
            ..merged.clone()
        };
        for info in [&merged, &remote_branch_deleted, &remote_branch_updated] {
            assert_eq!(resolve_quick_action(info), Merged);
            assert!(!can_create_pr(info));
        }
        assert_eq!(
            resolve_quick_action(&GitActionInfo {
                dirty_files: 1,
                ..merged.clone()
            }),
            CommitPushPr
        );
        assert_eq!(
            resolve_quick_action(&GitActionInfo {
                pr_merged: false,
                ahead: 1,
                ..merged
            }),
            PushCreatePr
        );
    }

    #[test]
    fn a_branch_that_only_trails_its_base_still_offers_push_and_pull_request() {
        use GitQuickAction::*;
        let tracks_base = GitActionInfo {
            repo: true,
            branch: Some("topic".into()),
            can_create_pr: true,
            can_generate: true,
            branch_pr_absent: true,
            has_remote: true,
            has_upstream: true,
            ahead: 14,
            behind: 3,
            behind_base: true,
            ahead_of_default: 14,
            ..Default::default()
        };
        assert_eq!(resolve_quick_action(&tracks_base), PushCreatePr);
        assert!(can_push(&tracks_base));
        assert!(can_create_pr(&tracks_base));
        for (change, expected) in [
            (
                GitActionInfo {
                    dirty_files: 1,
                    ..tracks_base.clone()
                },
                CommitPushPr,
            ),
            (
                GitActionInfo {
                    can_create_pr: false,
                    ..tracks_base.clone()
                },
                Push,
            ),
            (
                GitActionInfo {
                    ahead: 0,
                    ahead_of_default: 0,
                    ..tracks_base.clone()
                },
                Pull,
            ),
            (
                GitActionInfo {
                    behind_base: false,
                    ..tracks_base.clone()
                },
                Diverged,
            ),
        ] {
            assert_eq!(resolve_quick_action(&change), expected);
        }
    }

    #[test]
    fn github_feature_branches_offer_pull_request_actions() {
        use GitQuickAction::*;
        let mut info = GitActionInfo {
            repo: true,
            branch: Some("topic".into()),
            can_create_pr: true,
            can_generate: true,
            branch_pr_absent: true,
            has_remote: true,
            has_upstream: true,
            ahead_of_default: 1,
            dirty_files: 1,
            ..Default::default()
        };
        assert_eq!(resolve_quick_action(&info), CommitPushPr);
        info.dirty_files = 0;
        assert_eq!(resolve_quick_action(&info), CreatePr);
        info.ahead = 1;
        assert_eq!(resolve_quick_action(&info), PushCreatePr);
        info.ahead = 0;
        info.has_upstream = false;
        assert_eq!(resolve_quick_action(&info), PushCreatePr);
        info.has_upstream = true;
        info.can_create_pr = false;
        assert_eq!(resolve_quick_action(&info), UpToDate);
    }
}
