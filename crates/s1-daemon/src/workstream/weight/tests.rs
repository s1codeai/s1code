use std::sync::Arc;

use s1_protocol::model::{AgentStatus, Capabilities, LimitWindow, LimitWindowKind, UsageLimits};
use s1_protocol::settings::SettingsUpdateParams;
use s1_protocol::workstream::weight::{WorkModelChange, WorkModels};
use s1_protocol::workstream::{Workstream, WorkstreamLook};

use super::*;
use crate::store::{Store, fixtures};

const NOW: Timestamp = 1_800_000_000_000;
const LATER: i64 = 1_800_000_600;
const ALL: &[&str] = &["low", "medium", "high", "xhigh", "max"];

fn agent(kind: AgentKind, model: &str, efforts: &[&str]) -> AgentInfo {
    AgentInfo {
        capabilities: Capabilities::of(kind),
        agent_id: kind.as_str().into(),
        name: kind.as_str().into(),
        available: true,
        text_model: None,
        version: None,
        version_advisory: None,
        update: None,
        models: vec![ModelInfo {
            efforts: efforts.iter().map(|effort| (*effort).to_owned()).collect(),
            ..ModelInfo::new(model, model)
        }],
        status: AgentStatus::Ready,
        probe_pending: false,
        enabled: true,
        kind,
        command: None,
        efforts: Vec::new(),
        checked_at: None,
        health: None,
        removable: false,
        limits: None,
    }
}

fn selection(agent: &str, model: &str, effort: Option<&str>) -> ModelSelection {
    ModelSelection {
        agent_id: agent.into(),
        model_id: model.into(),
        options: ModelOptions {
            effort: effort.map(str::to_owned),
            service_tier: None,
        },
    }
}

struct Desk {
    engine: Arc<Engine>,
    agents: Vec<AgentInfo>,
    project: ThreadSummary,
}

impl Desk {
    fn new(agents: Vec<AgentInfo>) -> Self {
        let store = Arc::new(Store::open_in_memory().unwrap());
        let launcher = Arc::new(crate::agent::launcher::Launcher::new(
            s1_provider::AgentRegistry::builtin(),
            s1_provider::Env::new(),
        ));
        let engine = Engine::with_clock(
            store.clone(),
            launcher,
            "weight",
            crate::clock::Clock::fixed(
                std::time::UNIX_EPOCH + std::time::Duration::from_millis(1_800_000_000_000),
            ),
        );
        let folder = store
            .create_project("/tmp/weight", "repo", None, 0)
            .unwrap();
        let mut project = store
            .create_thread(fixtures::new_thread(folder.project_id), 1)
            .unwrap();
        project.agent_id.clone_from(&agents[0].agent_id);
        project.model_id = Some(agents[0].models[0].model_id.clone());
        project.effort = Some("max".into());
        project.workstream = Some(Box::new(Workstream::new(
            WorkstreamLook::default(),
            project.permission_mode,
        )));
        Self {
            engine,
            agents,
            project,
        }
    }

    fn stream(&mut self) -> &mut Workstream {
        self.project.workstream.as_mut().unwrap()
    }

    fn table(&self) -> Table<'_> {
        Table {
            engine: &self.engine,
            agents: &self.agents,
            project: &self.project,
        }
    }

    fn chosen(&self, row: WorkRow) -> (ModelSelection, WorkReason) {
        let choice = self.table().choose(row, false);
        assert_eq!(choice.work.row, row);
        (choice.selection, choice.work.reason)
    }

    fn raised(
        &self,
        now: &ModelSelection,
        row: WorkRow,
        reason: WorkReason,
        to: Weight,
    ) -> Option<(ModelSelection, WorkPick)> {
        let given = WorkPick { row, reason };
        match self.table().raise(now, Some(given), false, to) {
            Raise::To(choice) => Some((choice.selection, choice.work)),
            Raise::AlreadyThere | Raise::AtTheTop => None,
        }
    }
}

fn full(agent: &mut AgentInfo, scope: Option<&str>, used: f64, reset: i64) {
    agent.limits = Some(UsageLimits {
        windows: vec![LimitWindow {
            scope: scope.map(str::to_owned),
            ..LimitWindow::new(LimitWindowKind::Weekly, used, Some(reset))
        }],
        ..UsageLimits::default()
    });
}

fn claude_and_codex() -> Desk {
    Desk::new(vec![
        agent(AgentKind::Claude, "claude-opus-5-6", ALL),
        agent(
            AgentKind::Codex,
            "gpt-6",
            &["low", "medium", "high", "xhigh"],
        ),
    ])
}

#[test]
fn every_agent_gets_the_nearest_effort_it_has() {
    for (efforts, light, standard, heavy) in [
        (ALL, Some("medium"), Some("high"), Some("xhigh")),
        (
            &["low", "medium", "high", "xhigh"],
            Some("medium"),
            Some("high"),
            Some("xhigh"),
        ),
        (
            &["low", "medium", "high"],
            Some("medium"),
            Some("high"),
            Some("high"),
        ),
        (
            &["off", "low", "high", "max"],
            Some("low"),
            Some("high"),
            Some("max"),
        ),
        (
            &["off", "minimal", "low", "medium", "high"],
            Some("medium"),
            Some("high"),
            Some("high"),
        ),
        (&["high"], Some("high"), Some("high"), Some("high")),
        (&["off", "low"], Some("low"), Some("low"), Some("low")),
        (&["instant", "deep"], None, None, None),
        (&[], None, None, None),
    ] as [(&[&str], _, _, _); 9]
    {
        let efforts: Vec<String> = efforts.iter().map(|effort| (*effort).to_owned()).collect();
        for (row, expected) in [
            (WorkRow::Light, light),
            (WorkRow::Standard, standard),
            (WorkRow::Review, standard),
            (WorkRow::Heavy, heavy),
            (WorkRow::Stronger, heavy),
        ] {
            assert_eq!(
                effort_for(row, &efforts).as_deref(),
                expected,
                "{row} {efforts:?}"
            );
        }
    }
}

#[test]
fn nothing_set_uses_the_main_chats_model_and_another_vendor_reviews() {
    let desk = claude_and_codex();
    let main = |effort| selection("claude", "claude-opus-5-6", Some(effort));
    assert_eq!(
        desk.chosen(WorkRow::Light),
        (main("medium"), WorkReason::MainModel)
    );
    assert_eq!(
        desk.chosen(WorkRow::Standard),
        (main("high"), WorkReason::MainModel)
    );
    assert_eq!(
        desk.chosen(WorkRow::Heavy),
        (main("xhigh"), WorkReason::MainModel)
    );
    let other = selection("codex", "gpt-6", Some("high"));
    assert_eq!(
        desk.chosen(WorkRow::Review),
        (other, WorkReason::OtherVendor)
    );
}

#[test]
fn a_review_stays_with_the_main_model_without_another_vendor() {
    let main = |desk: &Desk| {
        (
            ModelSelection::from(&desk.project).model_id,
            WorkReason::MainModel,
        )
    };
    let reviewer = |desk: &Desk| {
        let (selection, reason) = desk.chosen(WorkRow::Review);
        (selection.model_id, reason)
    };
    let mut signed_out = claude_and_codex();
    signed_out.agents[1].status = AgentStatus::Unauthenticated;
    assert_eq!(reviewer(&signed_out), main(&signed_out));
    let same_vendor = Desk::new(vec![
        agent(AgentKind::Claude, "claude-opus-5-6", ALL),
        agent(AgentKind::Opencode, "anthropic/claude-sonnet-5-6", ALL),
    ]);
    assert_eq!(reviewer(&same_vendor), main(&same_vendor));
    let unknown = Desk::new(vec![
        agent(AgentKind::Pi, "house-model", ALL),
        agent(AgentKind::Codex, "gpt-6", ALL),
    ]);
    assert_eq!(reviewer(&unknown), main(&unknown));
    for kind in [AgentKind::Agy, AgentKind::Grok, AgentKind::Dsh] {
        let desk = Desk::new(vec![
            agent(AgentKind::Codex, "gpt-6", ALL),
            agent(kind, "house", &[]),
        ]);
        let expected = (
            selection(kind.as_str(), "house", None),
            WorkReason::OtherVendor,
        );
        assert_eq!(desk.chosen(WorkRow::Review), expected);
    }
}

#[tokio::test]
async fn the_project_comes_before_the_machine_and_the_machine_before_the_defaults() {
    let mut desk = claude_and_codex();
    let machine = selection("codex", "gpt-6", None);
    desk.engine
        .update_settings(SettingsUpdateParams {
            work_model: Some(WorkModelChange {
                row: WorkRow::Heavy,
                model: Some(machine.clone()),
            }),
            ..SettingsUpdateParams::default()
        })
        .await
        .unwrap();
    let codex = |effort| selection("codex", "gpt-6", Some(effort));
    assert_eq!(
        desk.chosen(WorkRow::Heavy),
        (codex("xhigh"), WorkReason::MachineRow)
    );
    desk.stream().child_model = Some(selection("claude", "claude-opus-5-6", Some("low")));
    let every = selection("claude", "claude-opus-5-6", Some("low"));
    assert_eq!(
        desk.chosen(WorkRow::Heavy),
        (every, WorkReason::ProjectModel)
    );
    desk.stream().work_models = WorkModels {
        heavy: Some(codex("medium")),
        ..WorkModels::default()
    };
    assert_eq!(
        desk.chosen(WorkRow::Heavy),
        (codex("medium"), WorkReason::ProjectRow)
    );
}

#[test]
fn work_goes_to_the_fallback_before_the_quota_is_gone() {
    let codex = || selection("codex", "gpt-6", Some("high"));
    let mut desk = claude_and_codex();
    desk.stream().fallback_model = Some(selection("codex", "gpt-6", None));
    full(&mut desk.agents[0], None, 89.0, LATER);
    assert_eq!(desk.chosen(WorkRow::Standard).1, WorkReason::MainModel);
    for (scope, leaves) in [
        (None, true),
        (Some("Opus"), true),
        (Some("Sonnet"), false),
        (Some("OAuth"), false),
    ] {
        full(&mut desk.agents[0], scope, 90.0, LATER);
        let expected = if leaves {
            WorkReason::Quota
        } else {
            WorkReason::MainModel
        };
        assert_eq!(desk.chosen(WorkRow::Standard).1, expected, "{scope:?}");
    }
    full(&mut desk.agents[0], None, 95.0, LATER);
    assert_eq!(desk.chosen(WorkRow::Standard), (codex(), WorkReason::Quota));
    full(&mut desk.agents[1], None, 95.0, LATER);
    assert_eq!(desk.chosen(WorkRow::Standard).1, WorkReason::MainModel);
    full(&mut desk.agents[0], None, 100.0, NOW / 1_000 - 60);
    assert_eq!(desk.chosen(WorkRow::Standard).1, WorkReason::MainModel);
}

#[test]
fn a_review_row_falls_back_to_the_main_chats_model() {
    let mut desk = claude_and_codex();
    desk.stream().work_models.review = Some(selection("codex", "gpt-6", None));
    assert_eq!(desk.chosen(WorkRow::Review).1, WorkReason::ProjectRow);
    full(&mut desk.agents[1], None, 97.0, LATER);
    let main = selection("claude", "claude-opus-5-6", Some("high"));
    assert_eq!(desk.chosen(WorkRow::Review), (main, WorkReason::Quota));
}

#[test]
fn a_raise_moves_effort_first_and_then_the_model() {
    let mut desk = claude_and_codex();
    let main = |effort| selection("claude", "claude-opus-5-6", Some(effort));
    let pick = |row| WorkPick {
        row,
        reason: WorkReason::Raised,
    };
    let standard = (WorkRow::Standard, WorkReason::MainModel);
    assert_eq!(
        desk.raised(&main("high"), standard.0, standard.1, Weight::Heavy),
        Some((main("xhigh"), pick(WorkRow::Heavy)))
    );
    for lower in [Weight::Light, Weight::Standard] {
        assert_eq!(
            desk.raised(&main("high"), standard.0, standard.1, lower),
            None
        );
    }
    let heavy = (WorkRow::Heavy, WorkReason::Raised);
    assert_eq!(
        desk.raised(&main("xhigh"), heavy.0, heavy.1, Weight::Heavy),
        None
    );
    desk.stream().work_models.stronger = Some(selection("codex", "gpt-6", None));
    let stronger = (
        selection("codex", "gpt-6", Some("xhigh")),
        pick(WorkRow::Stronger),
    );
    assert_eq!(
        desk.raised(&main("xhigh"), heavy.0, heavy.1, Weight::Heavy),
        Some(stronger.clone())
    );
    assert_eq!(
        desk.raised(&main("max"), standard.0, standard.1, Weight::Heavy),
        Some(stronger.clone())
    );
    assert_eq!(
        desk.raised(
            &stronger.0,
            WorkRow::Stronger,
            WorkReason::Raised,
            Weight::Heavy
        ),
        None
    );
}

#[test]
fn a_raise_never_replaces_a_model_the_user_named() {
    let mut desk = claude_and_codex();
    desk.stream().work_models.heavy = Some(selection("codex", "gpt-6", None));
    desk.stream().work_models.stronger = Some(selection("codex", "gpt-6", None));
    let own = |effort| selection("claude", "claude-opus-5-6", Some(effort));
    let named = WorkPick {
        row: WorkRow::Heavy,
        reason: WorkReason::Named,
    };
    assert_eq!(
        desk.raised(
            &own("high"),
            WorkRow::Standard,
            WorkReason::Named,
            Weight::Heavy
        ),
        Some((own("xhigh"), named))
    );
    assert_eq!(
        desk.raised(&own("xhigh"), named.row, named.reason, Weight::Heavy),
        None
    );
    let review = desk.raised(
        &own("high"),
        WorkRow::Review,
        WorkReason::OtherVendor,
        Weight::Heavy,
    );
    assert_eq!(
        review.map(|(model, work)| (model, work.row)),
        Some((own("xhigh"), WorkRow::Review))
    );
    let Raise::To(choice) = desk.table().raise(&own("high"), None, true, Weight::Heavy) else {
        panic!("the effort has room");
    };
    assert_eq!(choice.selection, own("xhigh"));
    let top = desk
        .table()
        .raise(&own("xhigh"), Some(choice.work), true, Weight::Heavy);
    assert!(matches!(top, Raise::AtTheTop));
}
