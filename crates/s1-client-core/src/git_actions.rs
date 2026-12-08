use s1_protocol::workbench::GitActionInfo;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GitQuickAction {
    #[default]
    Unavailable,
    Initialize,
    Busy,
    Detached,
    Commit,
    CommitPush,
    CommitPushPr,
    CreatePr,
    Push,
    Pull,
    Diverged,
    NoRemote,
    NoCommitsToPush,
    UpToDate,
}

pub fn can_commit(info: &GitActionInfo) -> bool {
    info.repo && !info.busy && info.branch.is_some() && (info.dirty_files > 0 || info.merging)
}

pub fn can_push(info: &GitActionInfo) -> bool {
    info.repo
        && !info.busy
        && info.branch.is_some()
        && info.has_remote
        && info.behind == 0
        && (info.ahead > 0 || (!info.has_upstream && info.ahead_of_default > 0))
}

pub fn can_publish(info: &GitActionInfo) -> bool {
    info.repo && !info.busy && info.branch.is_some() && !info.has_remote && !info.merging
}

fn pr_branch(info: &GitActionInfo) -> bool {
    info.can_create_pr && info.has_remote && !info.is_default_branch && info.behind == 0
}

pub fn can_create_pr(info: &GitActionInfo) -> bool {
    pr_branch(info)
        && info.repo
        && !info.busy
        && info.branch.is_some()
        && !info.merging
        && (info.ahead > 0 || info.ahead_of_default > 0)
}

pub fn resolve_quick_action(info: &GitActionInfo) -> GitQuickAction {
    use GitQuickAction::*;
    if info.busy {
        return Busy;
    }
    if !info.repo {
        return Initialize;
    }
    if info.branch.is_none() {
        return Detached;
    }
    if info.dirty_files > 0 || info.merging {
        return if info.behind > 0 || !info.has_remote || info.merging {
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
    if can_create_pr(info) {
        return CreatePr;
    }
    if !info.has_upstream {
        return if info.ahead > 0 || info.ahead_of_default > 0 {
            Push
        } else {
            NoCommitsToPush
        };
    }
    if info.behind > 0 && info.ahead > 0 {
        return Diverged;
    }
    if info.behind > 0 {
        return Pull;
    }
    if info.ahead > 0 {
        return Push;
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
        info.busy = true;
        assert_eq!(resolve_quick_action(&info), GitQuickAction::Busy);
        assert!(!can_commit(&info));
        assert!(!can_push(&info));
    }

    #[test]
    fn github_feature_branches_offer_pull_request_actions() {
        use GitQuickAction::*;
        let mut info = GitActionInfo {
            repo: true,
            branch: Some("topic".into()),
            can_create_pr: true,
            has_remote: true,
            has_upstream: true,
            ahead_of_default: 1,
            dirty_files: 1,
            ..Default::default()
        };
        assert_eq!(resolve_quick_action(&info), CommitPushPr);
        info.dirty_files = 0;
        assert_eq!(resolve_quick_action(&info), CreatePr);
        info.can_create_pr = false;
        assert_eq!(resolve_quick_action(&info), UpToDate);
    }
}
