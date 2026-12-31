use crate::{
    codes::{FailureCode, HandoffPhase, HandoffProblem, PeerAccess},
    reads::{self, RecentMove},
    rpc::{self, Fallible},
    state::with_store,
};
use nsh_core::prelude::*;
use s1_protocol::{
    handoff::{Action, Decision, OptionsRequest, Proposal, State},
    ids::{ItemId, ProjectId, ThreadId},
    ops::{PeerHandoff, PeerHandoffOptions},
};

#[derive(Clone, Debug, PartialEq, JsObject)]
pub struct MoveView {
    pub id: String,
    pub phase: HandoffPhase,
    pub label: String,
    pub environment_id: String,
    pub thread_id: Option<String>,
    pub problem: Option<HandoffProblem>,
    pub frozen: bool,
    pub active: bool,
    pub fenced: bool,
}

impl From<&State> for MoveView {
    fn from(state: &State) -> Self {
        Self {
            id: state.id.clone(),
            phase: state.phase.into(),
            label: state.label.clone(),
            environment_id: state.environment_id.clone(),
            thread_id: state.other_thread.as_ref().map(ToString::to_string),
            problem: state.error.map(Into::into),
            frozen: state.phase.frozen(),
            active: state.phase.active(),
            fenced: state.fenced,
        }
    }
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct MoveProposal {
    pub environment_id: Option<String>,
    pub label: Option<String>,
    pub prompt: Option<String>,
}

impl From<&Proposal> for MoveProposal {
    fn from(p: &Proposal) -> Self {
        Self {
            environment_id: p.environment_id.clone(),
            label: p.label.clone(),
            prompt: p.continuation_prompt.clone(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, JsObject)]
pub struct DestinationProject {
    pub id: String,
    pub name: String,
    pub root: String,
}

#[derive(Clone, Debug, PartialEq, JsObject)]
pub struct MoveTarget {
    pub env_id: String,
    pub label: String,
    pub access: PeerAccess,
    pub reason: Option<HandoffProblem>,
    pub projects: Vec<DestinationProject>,
    pub selected: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, JsObject)]
pub struct MoveOptions {
    pub scratch: bool,
    pub targets: Vec<MoveTarget>,
    pub problem: Option<HandoffProblem>,
    pub error: Option<FailureCode>,
}

#[derive(Clone, Default, JsObject)]
pub struct MoveResult {
    pub problem: Option<HandoffProblem>,
    pub error: Option<FailureCode>,
}

#[derive(Clone, Copy, PropEnum)]
pub enum MoveAction {
    Start,
    Cancel,
    Check,
    Decline,
    Adopt,
}

#[derive(Clone, JsObject)]
pub struct MoveInput {
    pub action: MoveAction,
    pub environment_id: Option<String>,
    pub project_id: Option<String>,
    pub item_id: Option<String>,
    pub move_id: Option<String>,
}

rpc::fallible!(MoveOptions, MoveResult);

fn options_key(env: &str, id: &str, card: bool) -> Option<String> {
    let id = ThreadId::from_raw(id);
    let project = with_store(env, |store| {
        Some(store.env().thread(&id)?.project_id.clone())
    });
    Some(serde_json::json!([env, project.flatten()?, card]).to_string())
}

pub fn recent(env: &str, id: &str, card: bool) -> Option<RecentMove> {
    options_key(env, id, card).and_then(RecentMove::get)
}

pub async fn options(env: &str, id: String, card: Option<String>) -> MoveOptions {
    let Some(key) = options_key(env, &id, card.is_some()) else {
        return ask(env, id, card).await;
    };
    let (machine, chat) = (env.to_owned(), id.clone());
    let read = async move { ask(&machine, chat, card).await };
    reads::load_moves(env.to_owned(), key, id, read).await
}

async fn ask(env: &str, id: String, card: Option<String>) -> MoveOptions {
    let params = OptionsRequest {
        thread_id: ThreadId::from_raw(id),
        item_id: card.map(ItemId::from_raw),
    };
    let result = match rpc::call::<PeerHandoffOptions>(env, &params).await {
        Ok(Ok(options)) => options,
        Ok(Err(problem)) => {
            return MoveOptions {
                problem: Some(problem.into()),
                ..Default::default()
            };
        }
        Err(failure) => return MoveOptions::failed(failure),
    };
    let targets = result
        .targets
        .into_iter()
        .map(|target| MoveTarget {
            env_id: target.environment_id,
            label: target.label,
            access: target.access.into(),
            reason: target.reason.map(Into::into),
            selected: target.selected.map(ProjectId::into_string),
            projects: target
                .projects
                .into_iter()
                .map(|project| DestinationProject {
                    id: project.id.into_string(),
                    name: project.name,
                    root: project.root,
                })
                .collect(),
        })
        .collect();
    MoveOptions {
        scratch: result.scratch,
        targets,
        ..Default::default()
    }
}

impl MoveInput {
    fn action(self) -> Option<Action> {
        let item = self.item_id.map(ItemId::from_raw);
        Some(match self.action {
            MoveAction::Start => Action::Start {
                environment_id: self.environment_id?,
                project_id: self.project_id.map(ProjectId::from_raw),
                item_id: item,
            },
            MoveAction::Decline => Action::Decline { item_id: item? },
            MoveAction::Cancel => Action::Cancel { id: self.move_id? },
            MoveAction::Adopt => Action::Adopt { id: self.move_id? },
            MoveAction::Check => Action::Check { id: self.move_id? },
        })
    }
}

pub async fn decide(env: &str, id: String, input: MoveInput) -> MoveResult {
    let Some(action) = input.action() else {
        return MoveResult::failed(FailureCode::InvalidParams.into());
    };
    let direct = match &action {
        Action::Start { environment_id, .. } => intention(env, &id, environment_id),
        Action::Decline { .. }
        | Action::Adopt { .. }
        | Action::Check { .. }
        | Action::Cancel { .. } => None,
    };
    let request = Decision {
        thread_id: ThreadId::from_raw(id),
        action,
    };
    match rpc::call::<PeerHandoff>(env, &request).await {
        Ok(Ok(Some(id))) => {
            if let Some(mut visit) = direct {
                visit.id = id;
                ACCEPTED.with_borrow_mut(|pending| {
                    pending
                        .retain(|prior| prior.from != visit.from || prior.thread != visit.thread);
                    pending.push(visit);
                });
                follow();
            }
            MoveResult::default()
        }
        Ok(result) => MoveResult {
            problem: result.err().map(Into::into),
            error: None,
        },
        Err(failure) => MoveResult::failed(failure),
    }
}

struct Accepted {
    preceding: Option<String>,
    source_generation: u64,
    target_generation: u64,
    id: String,
    from: String,
    to: String,
    thread: ThreadId,
    source_id: String,
    target_id: String,
}

thread_local! {
    static ACCEPTED:std::cell::RefCell<Vec<Accepted>>=const{std::cell::RefCell::new(Vec::new())};
}

fn intention(from: &str, thread: &str, target: &str) -> Option<Accepted> {
    let hosts = crate::topics::environment_list();
    let source = hosts
        .iter()
        .find(|host| host.env_id == from)?
        .machine_id
        .as_ref()?;
    let destination = hosts.iter().find(|host| {
        host.machine_id.as_deref() == Some(target)
            && host.connection == crate::codes::Connection::Online
            && host.thread_handoff
            && host
                .permissions
                .as_ref()
                .is_none_or(|rights| rights.operate && rights.access_write)
    })?;
    let thread = ThreadId::from_raw(thread);
    let (preceding, source_generation, target_generation) =
        crate::state::STATE.with_borrow(|state| {
            let source = state.slots.get(from)?;
            let target = state.slots.get(&destination.env_id)?;
            let last = source
                .store
                .env()
                .thread(&thread)?
                .handoff
                .as_ref()
                .map(|visit| visit.id.clone());
            Some((last, source.generation, target.generation))
        })?;
    Some(Accepted {
        preceding,
        source_generation,
        target_generation,
        id: String::new(),
        from: from.into(),
        to: destination.env_id.clone(),
        thread,
        source_id: source.clone(),
        target_id: target.into(),
    })
}

#[derive(Debug, PartialEq)]
enum Progress<'a> {
    Pending,
    Moved(&'a ThreadId),
    Closed,
}

fn progress<'a>(
    current: Option<&'a State>,
    previous: Option<&str>,
    id: &str,
    environment: &str,
) -> Progress<'a> {
    use s1_protocol::handoff::Phase;
    if current.map(|s| s.id.as_str()) == previous {
        return Progress::Pending;
    }
    let Some(state) = current.filter(|state| state.id == id && state.environment_id == environment)
    else {
        return Progress::Closed;
    };
    match state.phase {
        Phase::Waiting | Phase::Preparing | Phase::Sending | Phase::Checking => Progress::Pending,
        Phase::Moved => state
            .other_thread
            .as_ref()
            .map_or(Progress::Closed, Progress::Moved),
        Phase::Failed | Phase::Received => Progress::Closed,
    }
}

pub fn follow() {
    use s1_protocol::handoff::Phase;
    let mut ready = Vec::new();
    ACCEPTED.with_borrow_mut(|pending| {
        if pending.is_empty() {
            return;
        }
        crate::state::STATE.with_borrow(|state| {
            pending.retain(|visit| {
                let Some(from) = state
                    .slots
                    .get(&visit.from)
                    .filter(|slot| slot.generation == visit.source_generation)
                else {
                    return false;
                };
                let Some(to) = state.slots.get(&visit.to).filter(|slot| {
                    slot.link == s1_client_core::Link::Online
                        && slot.generation == visit.target_generation
                }) else {
                    return false;
                };
                let Some(source) = from.store.env().thread(&visit.thread) else {
                    return false;
                };
                let id = match progress(
                    source.handoff.as_deref(),
                    visit.preceding.as_deref(),
                    &visit.id,
                    &visit.target_id,
                ) {
                    Progress::Pending => return true,
                    Progress::Moved(id) => id,
                    Progress::Closed => return false,
                };
                let Some(there) = to.store.env().thread(id) else {
                    return true;
                };
                if there.handoff.as_ref().is_some_and(|arrival| {
                    arrival.id == visit.id
                        && arrival.environment_id == visit.source_id
                        && arrival.other_thread.as_ref() == Some(&visit.thread)
                        && arrival.phase == Phase::Received
                        && arrival.fenced
                }) {
                    ready.push((
                        visit.to.clone(),
                        Decision {
                            thread_id: id.clone(),
                            action: Action::Adopt {
                                id: visit.id.clone(),
                            },
                        },
                    ));
                }
                false
            });
        })
    });
    for (target, input) in ready {
        crate::background::run(async move {
            match rpc::call::<PeerHandoff>(&target, &input).await {
                Ok(Ok(_)) => (),
                Ok(Err(error)) => eprintln!("adopt moved thread {}: {error}", input.thread_id),
                Err(error) => eprintln!("adopt moved thread {}: {:?}", input.thread_id, error.code),
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use s1_protocol::handoff::Phase;

    #[test]
    fn a_second_move_waits_for_its_own_snapshot_even_when_the_first_receipt_is_still_visible() {
        let mut state = State {
            id: "first".into(),
            phase: Phase::Received,
            label: "A".into(),
            environment_id: "a".into(),
            project_id: None,
            item_id: None,
            other_thread: Some(ThreadId::new()),
            error: None,
            fenced: false,
            after_seq: 0,
        };
        let check = |s: &State| match progress(Some(s), Some("first"), "next", "c") {
            Progress::Closed => "closed",
            Progress::Pending => "pending",
            Progress::Moved(_) => "moved",
        };
        assert_eq!(check(&state), "pending");
        state.id = "next".into();
        state.environment_id = "c".into();
        state.phase = Phase::Preparing;
        assert_eq!(check(&state), "pending");
        state.phase = Phase::Moved;
        assert_eq!(check(&state), "moved");
        state.environment_id = "other".into();
        assert_eq!(check(&state), "closed");
        state.environment_id = "c".into();
        state.id = "later".into();
        assert_eq!(check(&state), "closed");
    }
}
