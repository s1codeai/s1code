use crate::{EnvState, Link};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FirstRunDecision {
    Pending,
    App,
    Wizard,
}

pub fn first_run<'a>(
    catalog_ready: bool,
    local_enabled: bool,
    started: bool,
    primary: Option<(&'a EnvState, &'a Link)>,
    others: impl Iterator<Item = (&'a EnvState, &'a Link, bool)>,
) -> (FirstRunDecision, bool) {
    if !local_enabled {
        return (FirstRunDecision::App, false);
    }
    if started {
        return (FirstRunDecision::Wizard, false);
    }
    let Some((env, link)) = primary else {
        return (FirstRunDecision::Pending, false);
    };
    let mut bootstrapped = catalog_ready && env.hydrated && *link == Link::Online;
    let mut live_evidence = true;
    let mut count = env.projects().count();
    let mut threads = env.threads().count();
    let mut fresh = env.projects().all(|p| p.is_scratch()) && threads == 0;
    for (remote, link, initial_retry) in others {
        bootstrapped &= remote.hydrated || (matches!(link, Link::Offline(_)) && !initial_retry);
        let projects = remote.projects().count();
        let rows = remote.threads().count();
        live_evidence &= *link == Link::Online || (projects == 0 && rows == 0);
        count += projects;
        threads += rows;
        fresh &= projects == 0 && rows == 0 && *link != Link::Online;
    }
    if count > 1 || threads > 1 {
        return (FirstRunDecision::App, bootstrapped && live_evidence);
    }
    if !bootstrapped {
        return (FirstRunDecision::Pending, false);
    }
    if fresh {
        (FirstRunDecision::Wizard, false)
    } else {
        (FirstRunDecision::App, live_evidence)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use s1_protocol::ops::EnvSnapshot;

    fn workspace(kind: Option<&str>) -> EnvState {
        let projects:Vec<_>=kind.into_iter().map(|k|serde_json::json!({"kind":k,"project_id":"p","workspace_root":"/p","name":"p","created_at":1,"updated_at":1})).collect();
        let snap:EnvSnapshot=serde_json::from_value(serde_json::json!({"env_seq":0,"agents":[],"permissions":[],"threads":[],"projects":projects})).unwrap();
        EnvState::from_snapshot(snap)
    }

    #[test]
    fn a_restored_online_computer_is_setup_even_before_either_side_adds_a_project() {
        let local = workspace(None);
        let remote = workspace(None);
        assert_eq!(
            first_run(
                true,
                true,
                false,
                Some((&local, &Link::Online)),
                [(&remote, &Link::Online, false)].into_iter()
            ),
            (FirstRunDecision::App, true)
        );
    }

    #[test]
    fn waits_for_catalog_and_primary_then_accepts_only_the_empty_primary_scratch_workspace() {
        let scratch = workspace(Some("scratch"));
        let actual = workspace(Some("workspace"));
        let empty = EnvState::default();
        let offline = Link::Offline(crate::OfflineReason::Disconnected);
        assert_eq!(
            first_run(
                true,
                true,
                false,
                Some((&scratch, &Link::Online)),
                [(&empty, &offline, true)].into_iter()
            ),
            (FirstRunDecision::Pending, false)
        );
        assert_eq!(
            first_run(
                true,
                true,
                false,
                Some((&scratch, &Link::Online)),
                [(&empty, &offline, false)].into_iter()
            ),
            (FirstRunDecision::Wizard, false)
        );
        assert_eq!(
            first_run(
                true,
                true,
                false,
                Some((&empty, &Link::Online)),
                std::iter::empty()
            ),
            (FirstRunDecision::Pending, false)
        );
        let run =
            |ready, env, link| first_run(ready, true, false, Some((env, link)), std::iter::empty());
        assert_eq!(
            run(false, &scratch, &Link::Online),
            (FirstRunDecision::Pending, false)
        );
        assert_eq!(
            run(true, &scratch, &Link::Connecting),
            (FirstRunDecision::Pending, false)
        );
        assert_eq!(
            run(true, &scratch, &Link::Online),
            (FirstRunDecision::Wizard, false)
        );
        assert_eq!(
            run(true, &actual, &Link::Online),
            (FirstRunDecision::App, true)
        );
        assert_eq!(
            first_run(
                true,
                true,
                false,
                Some((&scratch, &Link::Online)),
                [(&actual, &Link::Connecting, false)].into_iter()
            ),
            (FirstRunDecision::App, false)
        );
    }

    #[test]
    fn a_started_setup_stays_until_it_is_finished_whatever_the_workspace_holds() {
        let actual = workspace(Some("workspace"));
        let remote = workspace(Some("workspace"));
        let started = |local, primary, others: Vec<(&EnvState, &Link, bool)>| {
            first_run(false, local, true, primary, others.into_iter())
        };
        assert_eq!(
            started(true, None, Vec::new()),
            (FirstRunDecision::Wizard, false)
        );
        assert_eq!(
            started(
                true,
                Some((&actual, &Link::Online)),
                vec![(&remote, &Link::Online, false)]
            ),
            (FirstRunDecision::Wizard, false)
        );
        assert_eq!(
            started(false, Some((&actual, &Link::Online)), Vec::new()),
            (FirstRunDecision::App, false)
        );
    }
}
