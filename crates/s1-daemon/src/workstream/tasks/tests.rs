use std::path::PathBuf;

use s1_protocol::checkpoint::{Checkpoint, CheckpointStatus};
use s1_protocol::event::{StopReason, ThreadEvent, TurnTrigger, Usage};
use s1_protocol::ids::TurnId;
use s1_protocol::item::{ActionCode, CommandOutput, Item, ItemBody, ItemStatus};
use s1_protocol::model::{Actor, CreationSource};
use s1_protocol::workstream::task::TASKS_DONE_SHOWN;
use s1_provider::{AgentRegistry, Env};
use serde_json::{Value, json};

use super::*;
use crate::agent::launcher::Launcher;
use crate::checkpoint::snapshot::tests::{git, repository};
use crate::mcp::tools::{self, ToolName};
use crate::mcp::wake::LEAD_RESULTS_CHARS;
use crate::store::fixtures::{make_project, new_thread};
use crate::store::{Checked, NewThread, Outcome, Passed, Report};

mod news;

struct Fixture {
    engine: Arc<Engine>,
    lead: ThreadId,
    chat: ThreadId,
    turn: TurnId,
    root: PathBuf,
    _dir: tempfile::TempDir,
}

fn task(title: &str) -> TaskRow {
    let mut row = fresh(ProjectTaskId::new(), title.into(), 1, 1);
    row.body = "- [ ] median of 20".into();
    row.reads = true;
    row
}

impl Fixture {
    async fn new(in_git: bool) -> Self {
        let dir = match in_git {
            true => repository(true).await,
            false => tempfile::tempdir().unwrap(),
        };
        let root = dir.path().to_path_buf();
        let store = Arc::new(Store::open_in_memory().unwrap());
        let launcher = Arc::new(Launcher::new(AgentRegistry::empty(), Env::new()));
        let engine = Engine::new(store.clone(), launcher, "tasks");
        let place = store
            .create_project(root.to_str().unwrap(), "Demo", None, 1)
            .unwrap();
        let lead = store
            .create_thread(new_thread(place.project_id), 1)
            .unwrap();
        make_project(&store, &lead.thread_id);
        let chat = store
            .create_thread(
                NewThread::child_of(&lead, Actor::Agent, CreationSource::Mcp),
                2,
            )
            .unwrap()
            .thread_id;
        engine.checkpoints().baseline(&store, &chat, &root, 0).await;
        let turn = TurnId::new();
        store
            .start_turn(&chat, &turn, TurnTrigger::User, 3)
            .unwrap();
        Self {
            engine,
            lead: lead.thread_id,
            chat,
            turn,
            root,
            _dir: dir,
        }
    }

    fn store(&self) -> &Store {
        self.engine.store()
    }

    fn end_turn(&self) {
        self.store()
            .end_turn(&self.turn, StopReason::EndTurn, Usage::default(), 4)
            .unwrap();
    }

    fn did(&self, body: ItemBody) {
        let item = Item::new(self.turn.clone(), ItemStatus::Completed, body, 3);
        self.store()
            .append(&self.chat, &ThreadEvent::for_item(item), 3)
            .unwrap();
    }

    async fn captures(&self) {
        self.engine
            .checkpoints()
            .capture(self.store(), &self.turn, &self.root)
            .await;
    }

    fn handed_in(&self) -> ProjectTaskId {
        let store = self.store();
        let mut row = task("Measure");
        row.stage = TaskStage::Work;
        let id = row.id.clone();
        store
            .save_tasks(&self.lead, &[(row, Vec::new())], 1)
            .unwrap();
        store
            .open_task_run(&id, &self.chat, false, None, 1)
            .unwrap();
        let mut run = store.run_of_chat(&self.chat).unwrap().unwrap();
        run.report = Report {
            outcome: Some(Outcome::Done),
            summary: Some("2.4 s".into()),
            needs: None,
            checks: vec![Checked {
                text: "median of 20".into(),
                met: true,
                proof: "20 runs".into(),
            }],
            caused: Vec::new(),
        };
        store.write_task_run(&self.lead, &run).unwrap();
        id
    }

    fn row(&self, id: &ProjectTaskId) -> TaskRow {
        self.store().task_row(&self.lead, id).unwrap().unwrap()
    }

    async fn stage_after_its_turn(&self) -> TaskStage {
        let id = self.handed_in();
        self.end_turn();
        turn_ended(&self.engine, &self.chat, StopReason::EndTurn)
            .await
            .unwrap();
        self.row(&id).stage
    }

    async fn read(&self, id: &ProjectTaskId) -> Value {
        let (scope, _) =
            self.engine
                .mcp()
                .registry
                .issue(&self.lead, "fake", false, Default::default());
        let args = json!({ "action": "read", "id": id });
        tools::call(
            &tools::Context::new(&self.engine, &scope),
            ToolName::ProjectTasks,
            args.as_object().unwrap().clone(),
        )
        .await
        .unwrap()
    }

    fn told(&self) -> Vec<String> {
        self.store()
            .queued(&self.lead)
            .unwrap()
            .into_iter()
            .map(|entry| entry.text)
            .collect()
    }

    fn finish(&self, count: usize) -> Vec<ProjectTaskId> {
        let rows: Vec<Change> = (0..count)
            .map(|_| {
                let mut row = task(&"标题".repeat(40));
                row.stage = TaskStage::Done;
                row.summary = Some("结果".repeat(1_000));
                row.passed = Some(Passed::Untold);
                (row, Vec::new())
            })
            .collect();
        let ids = rows.iter().map(|(row, _)| row.id.clone()).collect();
        self.store().save_tasks(&self.lead, &rows, 5).unwrap();
        ids
    }
}

fn command() -> ItemBody {
    ItemBody::ExecCommand {
        command: "./measure.sh".into(),
        cwd: None,
        exit_code: Some(0),
        duration_ms: None,
        output: CommandOutput::default(),
    }
}

#[tokio::test]
async fn a_change_whose_comparison_failed_is_reviewed() {
    for changes in [false, true] {
        let f = Fixture::new(true).await;
        if changes {
            std::fs::write(f.root.join("kept.txt"), "changed\n").unwrap();
        }
        f.captures().await;
        let unknown = Checkpoint {
            files: Vec::new(),
            ..f.store().checkpoint(&f.chat, 1).unwrap().unwrap()
        };
        assert_eq!(unknown.status, CheckpointStatus::Ready);
        f.store().record_checkpoint_event(&unknown, 4).unwrap();
        let expected = if changes {
            TaskStage::Review
        } else {
            TaskStage::Done
        };
        assert_eq!(f.stage_after_its_turn().await, expected);
    }
}

#[tokio::test]
async fn a_snapshot_that_is_gone_is_reviewed() {
    let f = Fixture::new(true).await;
    f.captures().await;
    let reference = crate::checkpoint::checkpoint_ref(&f.chat, 0);
    git(&f.root, &["update-ref", "-d", &reference]).await;
    assert_eq!(f.stage_after_its_turn().await, TaskStage::Review);
}

#[tokio::test]
async fn outside_git_only_work_that_cannot_write_passes_without_a_review() {
    let reads = ItemBody::ReadSearch {
        action: ActionCode::Read,
        target: "notes.md".into(),
        locations: Vec::new(),
        lines: None,
        matches: None,
        files: None,
        preview: None,
        viewed_image_path: None,
    };
    let calls = |server: &str| ItemBody::Generic {
        action: ActionCode::Call,
        tool: "project_report".into(),
        server: Some(server.into()),
        target: None,
        input: None,
        result: None,
        viewed_image_path: None,
    };
    for (did, expected) in [
        (reads, TaskStage::Done),
        (calls("s1code"), TaskStage::Done),
        (calls("files"), TaskStage::Review),
        (command(), TaskStage::Review),
    ] {
        let f = Fixture::new(false).await;
        f.did(did.clone());
        f.captures().await;
        assert_eq!(f.stage_after_its_turn().await, expected, "{did:?}");
    }
}

#[tokio::test]
async fn work_cut_off_while_it_is_settled_is_settled_after_a_restart_and_not_repeated() {
    let f = Fixture::new(true).await;
    let id = f.handed_in();
    f.end_turn();
    f.engine
        .checkpoints()
        .spawn_capture(f.engine.store().clone(), f.turn.clone(), f.root.clone());
    let cut = tokio::time::timeout(
        std::time::Duration::ZERO,
        turn_ended(&f.engine, &f.chat, StopReason::EndTurn),
    );
    assert!(cut.await.is_err());
    assert_eq!(f.row(&id).stage, TaskStage::Work);
    f.captures().await;
    pick_up(&f.engine, &f.lead).await.unwrap();
    let row = f.row(&id);
    assert_eq!(
        (row.stage, row.passed),
        (TaskStage::Done, Some(Passed::Untold))
    );
    let runs = f.store().task_runs(&id).unwrap();
    assert!(runs.len() == 1 && runs[0].closed, "{runs:?}");
}

#[tokio::test]
async fn more_results_than_fit_wait_in_further_messages_and_each_page_can_be_read() {
    let f = Fixture::new(false).await;
    let ids = f.finish(TASKS_DONE_SHOWN + 15);
    tell::news(&f.engine, &f.lead).await.unwrap();
    let told = f.told();
    let lengths: Vec<usize> = told.iter().map(|text| text.chars().count()).collect();
    assert!(
        lengths.len() == 2 && lengths.iter().all(|length| *length <= LEAD_RESULTS_CHARS),
        "{lengths:?}"
    );
    for id in &ids {
        let named = told.iter().filter(|text| text.contains(id.as_str()));
        assert_eq!(named.count(), 1, "{id}");
        assert_eq!(f.row(id).passed, Some(Passed::Told));
        assert_eq!(f.read(id).await["page"]["task_id"], id.as_str());
    }

    let late = f.finish(1);
    tell::news(&f.engine, &f.lead).await.unwrap();
    let after = f.told();
    assert_eq!(after.len(), told.len());
    assert_eq!(after[..told.len() - 1], told[..told.len() - 1]);
    assert!(after.last().unwrap().contains(late[0].as_str()));
}

#[tokio::test]
async fn work_is_counted_and_saved_together_also_after_a_restart_of_the_turn() {
    let f = Fixture::new(false).await;
    let store = f.store();
    f.finish(1);
    tell::news(&f.engine, &f.lead).await.unwrap();
    let mut told = store.next_queued(&f.lead).unwrap().unwrap();
    store.start_queued_turn(&mut told, 6).unwrap();
    store.deliver_queued(&told, &told.turn_id, 6).unwrap();
    let starts = |gone: &[ProjectTaskId]| {
        let row = task("Next");
        let id = row.id.clone();
        let saved = store.start_work(&f.lead, gone, &[(row, Vec::new())], 7);
        (saved.unwrap(), id)
    };
    let (_, first) = starts(&[]);
    store
        .end_turn(&told.turn_id, StopReason::Failed, Usage::default(), 8)
        .unwrap();
    store
        .start_turn(&f.lead, &TurnId::new(), TurnTrigger::Restart, 9)
        .unwrap();
    assert!(starts(&[]).0 && starts(&[]).0);
    assert!(!store.may_start_work(&f.lead).unwrap());
    let (saved, refused) = starts(std::slice::from_ref(&first));
    assert!(!saved);
    assert!(store.task_row(&f.lead, &first).unwrap().is_some());
    assert!(store.task_row(&f.lead, &refused).unwrap().is_none());

    store
        .enqueue_message(&f.lead, &ClientMsgId::new(), "Go on", 10)
        .unwrap();
    for _ in 0..4 {
        assert!(starts(&[]).0);
    }
}
