use s1_protocol::event::{StopReason, Usage};
use s1_protocol::ids::ProjectTaskId;
use s1_protocol::ops::{WorkstreamTaskEdit, WorkstreamTasksGet};
use s1_protocol::workstream::task::{
    BodyEdit, CheckState, ProjectTask, ProjectTasks, TaskEdit, TaskEditParams, TaskEventKind,
    TaskGroup, TaskStage, TaskTrouble, TasksParams,
};

use super::lead::{Led, Session, say};
use super::*;

const SEARCH: &str = "- [ ] `npm test` passes\n- [ ] both boxes wait";

impl Led {
    fn project(&self) -> ThreadId {
        self.h.thread.thread_id.clone()
    }

    fn folder(&self, chat: &ThreadId) -> std::path::PathBuf {
        let store = self.h.engine.store();
        let chat = store.thread(chat).unwrap();
        let root = store.project(&chat.project_id).unwrap().workspace_root;
        chat.worktree_path.unwrap_or(root).into()
    }

    async fn list(&self) -> ProjectTasks {
        let thread_id = self.project();
        ask::<WorkstreamTasksGet>(
            &self.h.engine,
            &TasksParams {
                thread_id,
                known: Vec::new(),
            },
        )
        .await
        .unwrap()
    }

    async fn change_task(&self, edit: TaskEdit) -> Result<ProjectTasks, ErrorCode> {
        let thread_id = self.project();
        ask::<WorkstreamTaskEdit>(
            &self.h.engine,
            &TaskEditParams {
                thread_id,
                edit,
                known: Vec::new(),
            },
        )
        .await
    }

    async fn task(&self, title: &str) -> ProjectTask {
        let list = self.list().await;
        let found = list.tasks.iter().find(|task| task.title == title);
        found
            .unwrap_or_else(|| panic!("{title} in {list:?}"))
            .clone()
    }

    async fn until_task(&self, title: &str, reached: impl Fn(&ProjectTask) -> bool) -> ProjectTask {
        let mut events = self.h.engine.hub().subscribe_env();
        tokio::time::timeout(EVENT_WAIT, async {
            loop {
                let task = self.task(title).await;
                if reached(&task) {
                    return task;
                }
                let _ = events.recv().await;
            }
        })
        .await
        .unwrap_or_else(|_| panic!("{title} did not get there"))
    }

    async fn tasks(&self, args: Value) -> Value {
        call(&self.h, &self.token, "project_tasks", args).await
    }

    async fn add(&self, tasks: Value) -> Value {
        let added = self.tasks(json!({ "action": "add", "tasks": tasks })).await;
        assert!(added["tasks"].is_array(), "{added}");
        added
    }

    async fn hand_in(&self, chat: &ThreadId, args: Value) -> Value {
        let chat = self.h.engine.store().thread(chat).unwrap();
        call(&self.h, &token_for(&self.h, &chat), "project_report", args).await
    }

    fn turns(&self) -> usize {
        self.h.engine.store().runs(&self.project()).unwrap().len()
    }

    async fn two_chats(&mut self, first: &str) -> [Session; 2] {
        let mut one = self.started().await;
        let text = one.prompted().await;
        let two = self.next_chat().await;
        if text.contains(&format!("# {first}\n")) {
            [one, two]
        } else {
            [two, one]
        }
    }

    async fn settles(&self) {
        self.lead.end(StopReason::EndTurn, None);
        until_run_ended(&self.h, &self.project()).await;
    }
}

fn search() -> Value {
    json!({
        "title": "Search drops a letter", "said": ["Look after launch speed"], "body": SEARCH,
        "area": ["src/search"], "weight": "light"
    })
}

fn all(met: [bool; 2]) -> Value {
    json!([
        { "n": 1, "met": met[0], "proof": "ran it" },
        { "n": 2, "met": met[1], "proof": "settings still drops it" }
    ])
}

fn done() -> Value {
    json!({ "outcome": "done", "summary": "No letter is lost.", "checks": all([true, true]) })
}

fn kinds(task: &ProjectTask) -> Vec<TaskEventKind> {
    task.events.iter().map(|event| event.kind).collect()
}

async fn finish(p: &Led, chat: &Session, thread: &ThreadId, args: Value) {
    let handed = p.hand_in(thread, args).await;
    assert!(handed["conditions"].is_array(), "{handed}");
    chat.end(StopReason::EndTurn, None);
}

#[tokio::test]
async fn a_task_is_done_checked_sent_back_and_passed_without_the_lead() {
    let mut p = Led::new().await;
    p.add(json!([search()])).await;
    p.settles().await;
    let mut worker = p.next_chat().await;
    assert!(worker.instructions.contains("You do one task of a Project"));
    assert!(!worker.instructions.contains("project_post"));
    let task = p.task("Search drops a letter").await;
    assert_eq!(
        (task.stage, task.group()),
        (TaskStage::Work, TaskGroup::Working)
    );
    let chat = task.chat.clone().unwrap();

    let one = json!({ "checks": [{ "n": 1, "met": true, "proof": "48 tests" }] });
    let handed = p.hand_in(&chat, one).await;
    assert_eq!(handed["conditions"][0]["state"], "met", "{handed}");
    let claimed = p.task("Search drops a letter").await;
    assert_eq!(claimed.checks[0].state, CheckState::Claimed);
    assert_eq!(claimed.checks[1].state, CheckState::Open);
    let early = json!({ "outcome": "done", "summary": "x" });
    let refused = p.hand_in(&chat, early).await;
    assert!(
        refused.to_string().contains("No entry for condition 2"),
        "{refused}"
    );
    finish(&p, &worker, &chat, done()).await;

    let mut reviewer = p.next_chat().await;
    assert!(reviewer.instructions.contains("You check one task"));
    let checking = p.task("Search drops a letter").await;
    assert_eq!(checking.stage, TaskStage::Review);
    assert_eq!(checking.summary.as_deref(), Some("No letter is lost."));
    let second = checking.reviewer.clone().unwrap();
    assert_ne!(second, chat);
    let fails = json!({ "outcome": "done", "checks": all([true, false]) });
    finish(&p, &reviewer, &second, fails).await;

    let back = worker.prompted().await;
    assert!(
        back.contains("- both boxes wait\n  settings still drops it"),
        "{back}"
    );
    assert!(!back.contains("npm test"), "{back}");
    finish(&p, &worker, &chat, done()).await;
    let again = reviewer.prompted().await;
    assert!(again.contains("The author changed it"), "{again}");
    let good = json!({ "outcome": "done", "checks": all([true, true]) });
    finish(&p, &reviewer, &second, good).await;

    let passed = p
        .until_task("Search drops a letter", |task| {
            task.stage == TaskStage::Ready
        })
        .await;
    assert_eq!(passed.group(), TaskGroup::You);
    assert!(
        passed
            .checks
            .iter()
            .all(|check| check.state == CheckState::Met)
    );
    use TaskEventKind::{Passed, Reviewing, Said, SentBack, Working};
    assert_eq!(
        kinds(&passed),
        [
            Said, Working, Reviewing, SentBack, Working, Reviewing, Passed
        ]
    );
    let told = p.lead.prompted().await;
    assert!(
        told.contains("“Search drops a letter” is done. Another model checked it. The user still has to look at it and accept it.]"),
        "{told}"
    );
    assert!(
        told.contains("No letter is lost.\n- [x] `npm test` passes\n  ran it"),
        "{told}"
    );
    p.settles().await;
    assert_eq!(p.turns(), 2);

    let accepted = TaskEdit::Accept {
        task_id: passed.task_id.clone(),
    };
    let list = p.change_task(accepted).await.unwrap();
    assert_eq!(
        (list.done, list.tasks.last().unwrap().stage),
        (1, TaskStage::Done)
    );
    say(&p.h, "Thanks").await;
    assert!(p.lead.prompted().await.ends_with("Thanks"));
    assert_eq!(p.turns(), 3);
}

#[tokio::test]
async fn what_was_seen_beside_the_work_is_one_note_of_the_task_and_reaches_the_lead_once() {
    let mut p = Led::new().await;
    p.add(json!([search()])).await;
    p.settles().await;
    let mut worker = p.next_chat().await;
    let chat = p.task("Search drops a letter").await.chat.unwrap();
    let with = |mut report: Value, found: &[&str]| {
        report["found"] = json!(found);
        report
    };
    let slow = "The settings page is slow.";
    finish(&p, &worker, &chat, with(done(), &[slow])).await;
    let mut reviewer = p.next_chat().await;
    let checker = p.task("Search drops a letter").await.reviewer.unwrap();
    let fails = json!({ "outcome": "done", "checks": all([true, false]) });
    finish(
        &p,
        &reviewer,
        &checker,
        with(fails, &["the settings page is slow"]),
    )
    .await;
    worker.prompted().await;
    finish(&p, &worker, &chat, with(done(), &[slow])).await;
    let again = reviewer.prompted().await;
    assert!(
        again.contains("already noted") && again.matches(slow).count() == 1,
        "{again}"
    );
    let good = with(passes(), &[slow, "The logo is blurred."]);
    finish(&p, &reviewer, &checker, good).await;

    let told = p.lead.prompted().await;
    assert_eq!(
        told.to_lowercase().matches("settings page").count(),
        1,
        "{told}"
    );
    assert!(
        told.contains(
            "not part of the change:\n- The settings page is slow.\n- The logo is blurred."
        ),
        "{told}"
    );
    let list = p.list().await;
    assert_eq!(list.tasks.len(), 1, "{list:?}");
    assert_eq!(list.tasks[0].found, [slow, "The logo is blurred."]);
    let read = json!({ "action": "read", "id": list.tasks[0].task_id });
    let page = p.tasks(read).await;
    assert_eq!(page["page"]["found"][0], slow, "{page}");

    let grow = json!({
        "action": "write", "id": list.tasks[0].task_id, "edits": [{ "text": "- [ ] the phone too" }]
    });
    p.tasks(grow).await;
    p.settles().await;
    worker.prompted().await;
    let more = json!({
        "outcome": "done", "summary": "The phone too.",
        "checks": [
            { "n": 1, "met": true, "proof": "x" }, { "n": 2, "met": true, "proof": "x" },
            { "n": 3, "met": true, "proof": "x" }
        ]
    });
    finish(&p, &worker, &chat, more.clone()).await;
    reviewer.prompted().await;
    finish(&p, &reviewer, &checker, more).await;
    let told = p.lead.prompted().await;
    assert!(told.contains("The phone too."), "{told}");
    assert!(!told.contains("not part of the change"), "{told}");
}

#[tokio::test]
async fn a_note_waits_for_the_result_when_the_task_was_stuck_before() {
    let mut p = Led::new().await;
    p.add(json!([search()])).await;
    p.settles().await;
    let mut worker = p.next_chat().await;
    let chat = p.task("Search drops a letter").await.chat.unwrap();
    let slow = "The settings page is slow.";
    let with = |mut report: Value| {
        report["found"] = json!([slow]);
        report
    };
    finish(&p, &worker, &chat, with(done())).await;
    let mut reviewer = p.next_chat().await;
    let checker = p.task("Search drops a letter").await.reviewer.unwrap();
    let stuck = json!({
        "outcome": "stuck", "needs": "a phone", "checks": all([true, false])
    });
    finish(&p, &reviewer, &checker, with(stuck)).await;
    let told = p.lead.prompted().await;
    assert!(told.contains("a phone") && !told.contains(slow), "{told}");
    p.settles().await;
    let task = p.task("Search drops a letter").await;
    p.tasks(json!({ "action": "start", "ids": [task.task_id] }))
        .await;
    p.settles().await;
    worker.prompted().await;
    finish(&p, &worker, &chat, with(done())).await;
    reviewer.prompted().await;
    finish(&p, &reviewer, &checker, with(passes())).await;
    let told = p.lead.prompted().await;
    assert_eq!(told.matches(slow).count(), 1, "{told}");
    let list = p.list().await;
    assert_eq!(list.tasks.len(), 1, "{list:?}");
    assert_eq!(list.tasks[0].found, [slow]);
}

#[tokio::test]
async fn a_problem_the_change_brought_sends_it_back_although_every_condition_is_met() {
    let mut p = Led::new().await;
    p.add(json!([search()])).await;
    p.settles().await;
    let mut worker = p.next_chat().await;
    let chat = p.task("Search drops a letter").await.chat.unwrap();
    let broke = "The sidebar no longer opens.";
    let mut own = done();
    own["caused"] = json!([broke]);
    let refused = p.hand_in(&chat, own).await;
    assert!(
        refused.to_string().contains("Fix what your change broke"),
        "{refused}"
    );
    finish(&p, &worker, &chat, done()).await;
    let mut reviewer = p.next_chat().await;
    let checker = p.task("Search drops a letter").await.reviewer.unwrap();
    let mut caused = passes();
    caused["caused"] = json!([broke]);
    finish(&p, &reviewer, &checker, caused).await;
    let back = worker.prompted().await;
    assert!(
        back.contains(&format!("Your change caused this: {broke}")),
        "{back}"
    );
    let task = p.task("Search drops a letter").await;
    assert_eq!((task.stage, task.found.len()), (TaskStage::Work, 0));
    let last = task
        .events
        .iter()
        .rev()
        .find(|event| event.kind == TaskEventKind::SentBack);
    assert_eq!(last.unwrap().text.as_deref(), Some(broke));
    assert_eq!(p.list().await.tasks.len(), 1);

    finish(&p, &worker, &chat, done()).await;
    reviewer.prompted().await;
    pass(&p, &reviewer).await;
}

#[tokio::test]
async fn an_order_starts_an_idea_waits_and_tasks_in_one_place_take_turns() {
    let mut p = Led::new().await;
    let idea = json!({ "title": "New icon", "said": ["Look after launch speed"], "idea": true, "reads": true });
    let beside = json!({
        "title": "Search by keyboard", "said": ["launch speed"], "body": "- [ ] arrows move",
        "area": ["src/search/keys.rs"]
    });
    let vague = json!({
        "title": "Nicer settings", "said": ["launch speed"],
        "question": { "title": "Which part?", "options": [{ "label": "Opening" }] }
    });
    p.add(json!([search(), beside, idea, vague])).await;
    p.settles().await;
    let _worker = p.next_chat().await;
    let stages = |list: &ProjectTasks| -> Vec<(String, TaskGroup)> {
        list.tasks
            .iter()
            .map(|task| (task.title.clone(), task.group()))
            .collect()
    };
    let list = p.list().await;
    assert_eq!(
        stages(&list),
        [
            ("Search drops a letter".to_owned(), TaskGroup::Working),
            ("Search by keyboard".to_owned(), TaskGroup::Queued),
            ("New icon".to_owned(), TaskGroup::Idea),
            ("Nicer settings".to_owned(), TaskGroup::You),
        ]
    );
    assert_eq!(kinds(&list.tasks[2]), [TaskEventKind::Said]);

    let id = |title: &str| {
        let task = list.tasks.iter().find(|task| task.title == title);
        task.unwrap().task_id.clone()
    };
    let start = TaskEdit::Start {
        task_ids: vec![id("New icon")],
    };
    p.change_task(start).await.unwrap();
    let mut icon = p.next_chat().await;
    let text = icon.instructions.clone();
    assert!(text.contains("You do one task"), "{text}");
    let started = p.task("New icon").await;
    assert_eq!(started.stage, TaskStage::Work);
    let handed = json!({ "outcome": "done", "summary": "Three icons are drawn." });
    finish(&p, &icon, &started.chat.unwrap(), handed).await;
    let _ = &mut icon;
    let told = p.lead.prompted().await;
    assert!(told.contains("“New icon” is done"), "{told}");
    assert!(told.contains("The list:\n- ptk_"), "{told}");
    assert!(
        told.contains("“Nicer settings”: queued, waits for the user's answer"),
        "{told}"
    );
    p.settles().await;

    say(&p.h, "How does it stand?").await;
    let told = p.lead.prompted().await;
    assert!(!told.contains("The list:"), "{told}");
    p.settles().await;
    let answer = TaskEdit::Answer {
        task_id: id("Nicer settings"),
        text: "Opening".into(),
    };
    p.change_task(answer).await.unwrap();
    let asked = p.lead.prompted().await;
    assert!(asked.contains("Which part? Opening"), "{asked}");
    let written = p
        .tasks(json!({
            "action": "write", "id": id("Nicer settings"), "area": ["src/settings"],
            "edits": [{ "text": "- [ ] opens in 100 ms" }]
        }))
        .await;
    assert_eq!(written["tasks"][0]["state"], "queued", "{written}");
}

#[tokio::test]
async fn words_nobody_said_and_pages_without_a_condition_are_refused() {
    let p = Led::new().await;
    for (task, why) in [
        (
            json!({ "title": "a", "said": ["Make it blue"], "body": SEARCH, "area": ["a"] }),
            "is not in the user's messages",
        ),
        (
            json!({ "title": "a", "said": ["launch speed"], "area": ["a"] }),
            "has no condition",
        ),
        (
            json!({ "title": "a", "said": ["launch speed"], "body": SEARCH }),
            "`area` is missing",
        ),
        (
            json!({ "title": "a", "body": SEARCH, "area": ["a"] }),
            "Post your own idea with `project_post`",
        ),
        (
            json!({ "title": "a", "idea": true, "body": "Two copies" }),
            "Post your own idea with `project_post`",
        ),
        (
            json!({ "title": "a", "idea": true, "said": [""] }),
            "Post your own idea with `project_post`",
        ),
        (
            json!({ "title": "a", "idea": true, "said": [" \n ", "  "] }),
            "Post your own idea with `project_post`",
        ),
        (
            json!({ "title": "a", "idea": true, "said": ["."] }),
            "Post your own idea with `project_post`",
        ),
        (
            json!({ "title": "a", "said": ["launch speed"], "idea": true, "after": ["nope"] }),
            "nope",
        ),
        (
            json!({ "title": "a", "said": ["launch speed"], "idea": true, "later": true }),
            "later",
        ),
    ] {
        let refused = p
            .tasks(json!({ "action": "add", "tasks": [search(), task] }))
            .await;
        assert!(refused.to_string().contains(why), "{refused}");
    }
    assert!(p.list().await.tasks.is_empty());
    p.add(json!([{ "title": "a", "said": ["launch speed"], "idea": true }]))
        .await;
    assert_eq!(p.task("a").await.stage, TaskStage::Idea);
    let listed = rpc(&p.h, &p.token, "tools/list", json!({})).await;
    let listed = listed["result"]["tools"].to_string();
    assert!(listed.contains("project_tasks"));
    assert!(!listed.contains("delegate_task") && !listed.contains("project_report"));
}

#[tokio::test]
async fn a_note_is_shown_at_once_completed_by_the_lead_and_started_by_the_user() {
    let mut p = Led::new().await;
    p.settles().await;
    let note = ProjectTaskId::new();
    let text = "侧栏会跳\n时间对不齐\n点通知没反应";
    let create = TaskEdit::Create {
        task_id: note.clone(),
        text: text.into(),
        start: false,
    };
    let list = p.change_task(create.clone()).await.unwrap();
    assert_eq!(list.tasks.len(), 1);
    assert_eq!(list.tasks[0].title, "侧栏会跳");
    assert!(list.tasks[0].filling);
    assert_eq!(p.change_task(create).await.unwrap().tasks.len(), 1);
    let asked = p.lead.prompted().await;
    assert!(
        asked.contains(note.as_str()) && asked.contains("点通知没反应"),
        "{asked}"
    );

    let split = json!({ "action": "add", "from": note, "tasks": [
        { "title": "侧栏的两处", "said": ["侧栏会跳", "时间对不齐"], "body": "- [ ] 不跳", "area": ["side"] },
        { "title": "点通知没反应", "said": ["点通知没反应"], "body": "- [ ] 会跳过去", "area": ["note"] }
    ]});
    p.tasks(split.clone()).await;
    p.settles().await;
    let list = p.list().await;
    let ideas = list.tasks.iter().all(|task| task.stage == TaskStage::Idea);
    assert!(ideas && list.tasks.len() == 2, "{list:?}");
    assert_eq!(list.tasks[0].note.as_ref(), Some(&note));

    let joined = p
        .change_task(TaskEdit::Join { note: note.clone() })
        .await
        .unwrap();
    assert_eq!(joined.tasks.len(), 1);
    assert_eq!(
        (joined.tasks[0].body.as_str(), joined.tasks[0].filling),
        (text, true)
    );
    let whole = p.lead.prompted().await;
    assert!(whole.contains("do not split it"), "{whole}");
    let theirs = p
        .tasks(json!({ "action": "write", "id": note, "edits": [{ "old": "侧栏会跳", "text": "好了" }] }))
        .await;
    assert!(theirs.to_string().contains("it stays as it is"), "{theirs}");
    p.settles().await;
    let given_up = p.until_task("侧栏会跳", |task| !task.filling).await;
    assert_eq!(given_up.stage, TaskStage::Idea);

    p.change_task(TaskEdit::Start {
        task_ids: vec![note.clone()],
    })
    .await
    .unwrap();
    let _chat = p.next_chat().await;
    assert_eq!(p.task("侧栏会跳").await.stage, TaskStage::Work);
    let body = BodyEdit {
        before: "old".into(),
        text: "new".into(),
    };
    let stale = TaskEdit::Write {
        task_id: note.clone(),
        title: None,
        body: Some(body),
    };
    assert_eq!(
        p.change_task(stale).await.unwrap_err(),
        ErrorCode::WorkstreamRefused
    );
    p.change_task(TaskEdit::Shelve {
        task_id: note.clone(),
    })
    .await
    .unwrap();
    assert_eq!(p.task("侧栏会跳").await.stage, TaskStage::Idea);
    p.change_task(TaskEdit::Drop { task_id: note })
        .await
        .unwrap();
    assert!(p.list().await.tasks.is_empty());
}

#[tokio::test]
async fn words_of_another_agent_are_not_words_of_the_user() {
    let mut p = Led::new().await;
    let other = create(&p.h, PermissionMode::Auto, "two").await.unwrap();
    ask::<MessageSend>(&p.h.engine, &message(&other.thread_id, "Look around"))
        .await
        .unwrap();
    let _busy = p.next_chat().await;
    let purple = "Paint the sidebar purple";
    let send = json!({ "threadId": p.project(), "message": purple });
    let sent = call(&p.h, &token_for(&p.h, &other), "s1_thread_send", send).await;
    assert!(sent["threadId"].is_string(), "{sent}");
    p.lead.end(StopReason::EndTurn, None);
    let heard = p.lead.prompted().await;
    assert!(heard.contains(purple), "{heard}");
    let idea = json!([{ "title": "Purple", "said": [purple], "idea": true }]);
    let refused = p.tasks(json!({ "action": "add", "tasks": idea })).await;
    assert!(
        refused
            .to_string()
            .contains("is not in the user's messages"),
        "{refused}"
    );
    assert!(p.list().await.tasks.is_empty());
}

#[tokio::test]
async fn silence_is_asked_about_once_and_then_told_to_the_lead() {
    let mut p = Led::new().await;
    p.add(json!([search()])).await;
    p.settles().await;
    let mut worker = p.next_chat().await;
    worker.end(StopReason::EndTurn, None);
    let nudge = worker.prompted().await;
    assert!(nudge.contains("without a complete hand-in"), "{nudge}");
    worker.end(StopReason::EndTurn, None);
    let told = p.lead.prompted().await;
    assert!(told.contains("is stuck (silent)"), "{told}");
    let stuck = p.task("Search drops a letter").await;
    assert_eq!(stuck.stuck.clone().unwrap().trouble, TaskTrouble::Silent);
    assert_eq!(stuck.group(), TaskGroup::You);

    let beside = json!({ "threadId": stuck.chat, "message": "Use another colour" });
    let beside = call(&p.h, &p.token, "s1_thread_send", beside).await;
    assert!(beside.to_string().contains("on its page"), "{beside}");
    let again = json!({ "action": "start", "ids": [stuck.task_id] });
    let again = p.tasks(again).await;
    assert_eq!(again["tasks"][0]["state"], "in work", "{again}");
    let more = worker.prompted().await;
    assert!(more.contains("stopped before it was handed in"), "{more}");
    let chat = stuck.chat.unwrap();
    let needs = json!({ "outcome": "stuck", "needs": "a signing key" });
    finish(&p, &worker, &chat, needs).await;
    let needs = p
        .until_task("Search drops a letter", |task| task.stuck.is_some())
        .await;
    assert_eq!(needs.stuck.unwrap().text.as_deref(), Some("a signing key"));
}

#[tokio::test]
async fn a_change_of_the_page_reaches_running_work_and_reopens_finished_work() {
    let mut p = Led::new().await;
    p.add(json!([search()])).await;
    p.settles().await;
    let worker = p.next_chat().await;
    let task = p.task("Search drops a letter").await;
    let chat = task.chat.clone().unwrap();
    finish(&p, &worker, &chat, done()).await;
    let reviewer = p.next_chat().await;
    let second = p.task("Search drops a letter").await.reviewer.unwrap();
    let good = json!({ "outcome": "done", "checks": all([true, true]) });
    finish(&p, &reviewer, &second, good).await;
    p.until_task("Search drops a letter", |task| {
        task.stage == TaskStage::Ready
    })
    .await;

    let text = format!("{SEARCH}\n- [ ] the phone too");
    let body = BodyEdit {
        before: task.body,
        text,
    };
    let more = TaskEdit::Write {
        task_id: task.task_id,
        title: None,
        body: Some(body),
    };
    p.change_task(more).await.unwrap();
    let mut worker = worker;
    let told = worker.prompted().await;
    assert!(told.contains("the phone too"), "{told}");
    let open = p.task("Search drops a letter").await;
    assert_eq!(open.stage, TaskStage::Work);
    let states: Vec<_> = open.checks.iter().map(|check| check.state).collect();
    assert_eq!(states, [CheckState::Met, CheckState::Met, CheckState::Open]);
}

#[tokio::test]
async fn work_goes_on_after_a_restart() {
    let mut p = Led::new().await;
    p.add(json!([search()])).await;
    p.settles().await;
    let _worker = p.next_chat().await;
    let chat = p.task("Search drops a letter").await.chat.unwrap();
    let one = json!({ "checks": [{ "n": 1, "met": true, "proof": "48 tests" }] });
    p.hand_in(&chat, one).await;
    p.restart().await;
    let mut worker = p.started().await;
    let told = worker.prompted().await;
    assert!(
        told.contains("stopped before it was handed in") && told.contains("both boxes wait"),
        "{told}"
    );
    let goes_on = p.task("Search drops a letter").await;
    assert_eq!(goes_on.stage, TaskStage::Work);
    assert_eq!(goes_on.chat.as_ref(), Some(&chat));
    assert_eq!(goes_on.checks[0].state, CheckState::Claimed);
    use TaskEventKind::{Said, Working};
    assert_eq!(kinds(&goes_on), [Said, Working, Working]);
}

#[tokio::test]
async fn a_task_that_only_read_passes_without_a_second_model() {
    let mut p = Led::new().await;
    let look = json!([{
        "title": "New icon", "said": ["launch speed"], "reads": true,
        "body": "- [ ] three drawings\n- [ ] @you looks calm"
    }]);
    p.add(look).await;
    p.settles().await;
    let worker = p.next_chat().await;
    let chat = p.task("New icon").await.chat.unwrap();
    finish(&p, &worker, &chat, done()).await;
    let ready = p
        .until_task("New icon", |task| task.stage == TaskStage::Ready)
        .await;
    let states =
        |task: &ProjectTask| -> Vec<_> { task.checks.iter().map(|c| (c.yours, c.state)).collect() };
    assert_eq!(
        states(&ready),
        [(false, CheckState::Claimed), (true, CheckState::Open)]
    );
    use TaskEventKind::{Accepted, Said, Working};
    assert_eq!(kinds(&ready), [Said, Working]);
    assert_eq!(ready.reviewer, None);
    let told = p.lead.prompted().await;
    assert!(
        told.contains("is done. Nobody else checked it. The user still has to look at it"),
        "{told}"
    );
    let task_id = ready.task_id;
    p.change_task(TaskEdit::Accept { task_id }).await.unwrap();
    let accepted = p.task("New icon").await;
    assert_eq!(states(&accepted)[1], (true, CheckState::Met));
    assert_eq!(kinds(&accepted), [Said, Working, Accepted]);
}

fn git(at: &std::path::Path, args: &[&str]) -> String {
    let out = std::process::Command::new("git")
        .current_dir(at)
        .args(["-c", "user.name=Test", "-c", "user.email=test@example.com"])
        .args(args)
        .output()
        .unwrap();
    assert!(out.status.success(), "{args:?} {out:?}");
    String::from_utf8(out.stdout).unwrap().trim().to_owned()
}

fn commit(at: &std::path::Path, file: &str, text: &str) {
    std::fs::write(at.join(file), text).unwrap();
    git(at, &["add", "-A"]);
    git(at, &["commit", "-qm", file]);
}

fn passes() -> Value {
    json!({ "outcome": "done", "checks": all([true, true]) })
}

async fn to_ready(p: &mut Led, worker: &Session, chat: &ThreadId) -> ProjectTask {
    finish(p, worker, chat, done()).await;
    let reviewer = p.next_chat().await;
    pass(p, &reviewer).await
}

async fn pass(p: &Led, reviewer: &Session) -> ProjectTask {
    let checker = p.task("Search drops a letter").await.reviewer.unwrap();
    finish(p, reviewer, &checker, passes()).await;
    p.until_task("Search drops a letter", |task| {
        task.stage == TaskStage::Ready
    })
    .await
}

#[tokio::test]
async fn finished_work_without_a_pull_request_is_merged_into_the_folder() {
    let mut p = Led::new().await;
    let root = p.folder(&p.project());
    git(&root, &["init", "-qb", "main"]);
    git(&root, &["config", "user.name", "Test"]);
    git(&root, &["config", "user.email", "test@example.com"]);
    commit(&root, "search.txt", "one");
    p.add(json!([search()])).await;
    p.settles().await;
    let mut worker = p.next_chat().await;
    let chat = p.task("Search drops a letter").await.chat.unwrap();
    let tree = p.folder(&chat);
    assert_ne!(tree, root);
    commit(&tree, "search.txt", "two");
    let ready = to_ready(&mut p, &worker, &chat).await;
    let accept = || TaskEdit::Accept {
        task_id: ready.task_id.clone(),
    };

    std::fs::write(root.join("search.txt"), "half done").unwrap();
    let refused = p.change_task(accept()).await;
    assert!(refused.is_err(), "{refused:?}");
    assert_eq!(
        p.task("Search drops a letter").await.stage,
        TaskStage::Ready
    );

    commit(&root, "search.txt", "mine");
    p.change_task(accept()).await.unwrap();
    let told = worker.prompted().await;
    assert!(
        told.contains("conflicts with `main`") && told.contains("- search.txt"),
        "{told}"
    );
    assert_eq!(git(&root, &["status", "--porcelain"]), "");
    let back = p.task("Search drops a letter").await;
    assert_eq!(back.stage, TaskStage::Work);

    git(&tree, &["merge", "-q", "-X", "ours", "main"]);
    std::fs::write(tree.join("left.txt"), "x").unwrap();
    finish(&p, &worker, &chat, done()).await;
    let mut reviewer = p.started().await;
    reviewer.prompted().await;
    pass(&p, &reviewer).await;
    p.change_task(accept()).await.unwrap();
    let told = worker.prompted().await;
    assert!(
        told.contains("not committed") && told.contains("- left.txt"),
        "{told}"
    );

    std::fs::remove_file(tree.join("left.txt")).unwrap();
    finish(&p, &worker, &chat, done()).await;
    reviewer.prompted().await;
    pass(&p, &reviewer).await;
    p.tasks(json!({ "action": "merge", "ids": [ready.task_id] }))
        .await;
    let merged = p.task("Search drops a letter").await;
    assert_eq!(merged.stage, TaskStage::Done);
    assert_eq!(kinds(&merged).last(), Some(&TaskEventKind::Merged));
    assert_eq!(
        std::fs::read_to_string(root.join("search.txt")).unwrap(),
        "two"
    );
}

#[tokio::test]
async fn a_change_made_during_the_check_is_checked_too() {
    let mut p = Led::new().await;
    let root = p.folder(&p.project());
    git(&root, &["init", "-qb", "main"]);
    commit(&root, "search.txt", "one");
    p.add(json!([search()])).await;
    p.settles().await;
    let worker = p.next_chat().await;
    let chat = p.task("Search drops a letter").await.chat.unwrap();
    let tree = p.folder(&chat);
    commit(&tree, "search.txt", "two");
    finish(&p, &worker, &chat, done()).await;
    let mut reviewer = p.next_chat().await;
    commit(&tree, "search.txt", "three");
    let checker = p.task("Search drops a letter").await.reviewer.unwrap();
    finish(&p, &reviewer, &checker, passes()).await;
    let told = reviewer.prompted().await;
    assert!(told.contains("Check every condition again"), "{told}");
    pass(&p, &reviewer).await;
}

#[tokio::test]
async fn work_that_is_sent_back_twice_goes_on_with_more_effort() {
    let mut p = Led::new().await;
    p.add(json!([search()])).await;
    p.settles().await;
    let mut worker = p.next_chat().await;
    let chat = p.task("Search drops a letter").await.chat.unwrap();
    let effort = |p: &Led| p.h.engine.store().thread(&chat).unwrap().effort;
    let first = effort(&p);
    finish(&p, &worker, &chat, done()).await;
    let mut reviewer = p.next_chat().await;
    let checker = p.task("Search drops a letter").await.reviewer.unwrap();
    let fails = || json!({ "outcome": "done", "checks": all([true, false]) });
    finish(&p, &reviewer, &checker, fails()).await;
    worker.prompted().await;
    assert_eq!(effort(&p), first);
    finish(&p, &worker, &chat, done()).await;
    reviewer.prompted().await;
    finish(&p, &reviewer, &checker, fails()).await;
    let told = worker.prompted().await;
    assert!(told.contains("Not right yet"), "{told}");
    assert_ne!(effort(&p), first);
}

fn measure(title: &str) -> Value {
    json!({
        "title": title, "said": ["launch speed"], "reads": true, "body": "- [ ] median of 20"
    })
}

fn measured() -> Value {
    json!({
        "outcome": "done", "summary": "2.4 s",
        "checks": [{ "n": 1, "met": true, "proof": "20 runs" }]
    })
}

async fn repository(p: &Led) -> std::path::PathBuf {
    let root = p.folder(&p.project());
    git(&root, &["init", "-qb", "main"]);
    commit(&root, "search.txt", "one");
    root
}

#[tokio::test]
async fn reading_that_changed_a_file_is_checked_like_any_change() {
    let mut p = Led::new().await;
    let root = repository(&p).await;
    std::fs::write(root.join("mine.txt"), "the user's own").unwrap();
    p.add(json!([measure("Only reads"), measure("Writes")]))
        .await;
    p.settles().await;
    let mut chats = p.two_chats("Only reads").await;
    let chat = p.task("Only reads").await.chat.unwrap();
    finish(&p, &chats[0], &chat, measured()).await;
    let done = p
        .until_task("Only reads", |task| task.stage == TaskStage::Done)
        .await;
    use TaskEventKind::{Finished, Said, Working};
    assert_eq!(kinds(&done), [Said, Working, Finished]);
    assert_eq!(done.checks[0].state, CheckState::Claimed);

    std::fs::write(root.join("search.txt"), "two").unwrap();
    let chat = p.task("Writes").await.chat.unwrap();
    finish(&p, &chats[1], &chat, measured()).await;
    let reviewer = p.next_chat().await;
    assert!(reviewer.instructions.contains("You check one task"));
    assert_eq!(p.task("Writes").await.stage, TaskStage::Review);
    let _ = &mut chats;
}

#[tokio::test]
async fn tasks_that_finish_close_together_wake_the_lead_once() {
    let mut p = Led::new().await;
    p.h.engine.gather_results_for(Duration::from_secs(3600));
    p.add(json!([measure("Cold"), measure("Warm")])).await;
    p.settles().await;
    let chats = p.two_chats("Cold").await;
    for (session, title) in chats.iter().zip(["Cold", "Warm"]) {
        assert_eq!(p.turns(), 1);
        let chat = p.task(title).await.chat.unwrap();
        finish(&p, session, &chat, measured()).await;
        p.until_task(title, |task| task.stage == TaskStage::Done)
            .await;
    }
    let told = p.lead.prompted().await;
    assert!(
        told.contains("“Cold” is done") && told.contains("“Warm” is done"),
        "{told}"
    );
    p.settles().await;
    assert_eq!(p.turns(), 2);
}

#[tokio::test]
async fn what_the_lead_has_not_read_yet_joins_the_next_result() {
    let mut p = Led::new().await;
    p.add(json!([measure("Cold"), measure("Warm")])).await;
    let chats = p.two_chats("Cold").await;
    for (session, title) in chats.iter().zip(["Cold", "Warm"]) {
        let chat = p.task(title).await.chat.unwrap();
        finish(&p, session, &chat, measured()).await;
        let (project, wanted) = (p.project(), format!("“{title}” is done"));
        p.until(|store| {
            let queued = store.queued(&project).unwrap();
            queued.len() == 1 && queued[0].text.contains(&wanted)
        })
        .await;
    }
    p.lead.end(StopReason::EndTurn, None);
    let told = p.lead.prompted().await;
    assert!(
        told.contains("“Cold” is done") && told.contains("“Warm” is done"),
        "{told}"
    );
}

#[tokio::test]
async fn a_result_the_lead_never_heard_of_reaches_it_after_a_restart() {
    let mut p = Led::new().await;
    p.h.engine.gather_results_for(Duration::from_secs(3600));
    p.add(json!([measure("Cold"), measure("Warm")])).await;
    p.settles().await;
    let [cold, _warm] = p.two_chats("Cold").await;
    let chat = p.task("Cold").await.chat.unwrap();
    finish(&p, &cold, &chat, measured()).await;
    p.until_task("Cold", |task| task.stage == TaskStage::Done)
        .await;
    assert_eq!(p.turns(), 1);
    p.restart().await;
    let mut sessions = [p.started().await, p.started().await];
    let mut told = Vec::new();
    for session in &mut sessions {
        told.push(session.prompted().await);
    }
    assert!(
        told.iter().any(|text| text.contains("“Cold” is done")),
        "{told:?}"
    );
}

#[tokio::test]
async fn the_lead_goes_on_alone_three_times() {
    let mut p = Led::new().await;
    p.add(json!([measure("Step 0")])).await;
    p.settles().await;
    for step in 0..4 {
        let session = p.next_chat().await;
        let title = format!("Step {step}");
        let chat = p.task(&title).await.chat.unwrap();
        finish(&p, &session, &chat, measured()).await;
        let told = p.lead.prompted().await;
        assert!(told.contains(&format!("“{title}” is done")), "{told}");
        let idea = json!({
            "title": format!("Idea {step}"), "said": ["launch speed"], "idea": true
        });
        p.add(json!([idea])).await;
        if step < 3 {
            p.add(json!([measure(&format!("Step {}", step + 1))])).await;
            p.settles().await;
        }
    }
    let more = json!({ "action": "add", "tasks": [measure("Step 4")] });
    let refused = p.tasks(more.clone()).await;
    assert!(
        refused.to_string().contains("went on three times"),
        "{refused}"
    );
    let first = p.task("Step 0").await.task_id;
    let grow = json!({
        "action": "write", "id": first, "edits": [{ "text": "- [ ] with a warm cache" }]
    });
    let refused = p.tasks(grow.clone()).await;
    assert!(
        refused.to_string().contains("went on three times"),
        "{refused}"
    );
    assert_eq!(p.task("Step 0").await.stage, TaskStage::Done);
    p.settles().await;

    say(&p.h, "Go on").await;
    p.lead.prompted().await;
    p.tasks(grow).await;
    assert_eq!(p.task("Step 0").await.stage, TaskStage::Work);
    let added = p.tasks(more).await;
    assert!(added["tasks"].is_array(), "{added}");
}

fn later(title: &str) -> Value {
    let mut idea = measure(title);
    idea["idea"] = json!(true);
    idea
}

async fn hands_in_to_the_lead(p: &mut Led, title: &str) {
    let session = p.next_chat().await;
    let chat = p.task(title).await.chat.unwrap();
    finish(p, &session, &chat, measured()).await;
    let told = p.lead.prompted().await;
    assert!(told.contains(&format!("“{title}” is done")), "{told}");
}

fn stopped(refused: &Value) {
    assert!(
        refused.to_string().contains("went on three times"),
        "{refused}"
    );
}

#[tokio::test]
async fn an_idea_the_lead_starts_by_itself_counts_as_going_on() {
    let mut p = Led::new().await;
    let ideas = ["A", "B", "C", "D"];
    let mut tasks = vec![measure("First")];
    tasks.extend(ideas.map(later));
    p.add(json!(tasks)).await;
    p.settles().await;
    hands_in_to_the_lead(&mut p, "First").await;
    let first = p.task("First").await.task_id;
    for title in &ideas[..3] {
        let start = json!({ "action": "start", "ids": [p.task(title).await.task_id] });
        let started = p.tasks(start).await;
        assert!(started["tasks"].is_array(), "{started}");
        p.settles().await;
        hands_in_to_the_lead(&mut p, title).await;
    }
    let last = p.task("D").await;
    let start = json!({ "action": "start", "ids": [last.task_id] });
    stopped(&p.tasks(start).await);
    assert_eq!(p.task("D").await.stage, TaskStage::Idea);

    let mut more = measure("Again");
    more["said"] = json!(["median of 20"]);
    let split = json!({ "action": "add", "from": first, "tasks": [more] });
    let refused = p.tasks(split).await;
    assert!(
        refused.to_string().contains("has not started or is stuck"),
        "{refused}"
    );
    assert_eq!(p.task("First").await.stage, TaskStage::Done);
}

#[tokio::test]
async fn splitting_stuck_work_counts_as_going_on_and_splitting_an_idea_does_not() {
    let mut p = Led::new().await;
    p.add(json!([measure("First"), measure("Second"), later("Idea")]))
        .await;
    p.settles().await;
    let [first, second] = p.two_chats("First").await;
    let chat = p.task("Second").await.chat.unwrap();
    let needs = json!({ "outcome": "stuck", "needs": "a phone" });
    finish(&p, &second, &chat, needs).await;
    let told = p.lead.prompted().await;
    assert!(told.contains("“Second” is stuck"), "{told}");
    p.settles().await;
    let chat = p.task("First").await.chat.unwrap();
    finish(&p, &first, &chat, measured()).await;
    p.lead.prompted().await;
    let split = async |title: &str, into: &str| {
        let mut part = measure(into);
        part["said"] = json!(["median of 20"]);
        let from = p.task(title).await.task_id;
        p.tasks(json!({ "action": "add", "from": from, "tasks": [part] }))
            .await
    };
    for step in ["Idea 1", "Idea 2", "Idea 3", "Idea 4"] {
        let from = if step == "Idea 1" {
            "Idea".to_owned()
        } else {
            let at: u32 = step[5..].parse().unwrap();
            format!("Idea {}", at - 1)
        };
        let parts = split(&from, step).await;
        assert_eq!(parts["tasks"][0]["state"], "idea", "{parts}");
    }
    for title in ["One", "Two"] {
        p.add(json!([measure(title)])).await;
    }
    let parts = split("Second", "Part").await;
    assert!(parts["tasks"].is_array(), "{parts}");
    stopped(
        &p.tasks(json!({ "action": "add", "tasks": [measure("Three")] }))
            .await,
    );
}

#[tokio::test]
async fn work_added_while_the_user_waits_to_be_heard_is_not_counted() {
    let mut p = Led::new().await;
    p.add(json!([measure("Step 0")])).await;
    p.settles().await;
    hands_in_to_the_lead(&mut p, "Step 0").await;
    let waits = MessageSendParams {
        follow_up: Some(s1_protocol::settings::FollowUp::Queue),
        ..message(&p.project(), "Go on")
    };
    ask::<MessageSend>(&p.h.engine, &waits).await.unwrap();
    p.add(json!([measure("Step 1")])).await;
    p.lead.end(StopReason::EndTurn, None);
    assert!(p.lead.prompted().await.ends_with("Go on"));
    p.settles().await;
    hands_in_to_the_lead(&mut p, "Step 1").await;
    for title in ["Step 2", "Step 3", "Step 4"] {
        p.add(json!([measure(title)])).await;
    }
    let more = json!({ "action": "add", "tasks": [measure("Step 5")] });
    stopped(&p.tasks(more).await);
}

#[tokio::test]
async fn going_on_still_counts_when_another_model_takes_the_turn_over() {
    let mut p = Led::new().await;
    let fallback = s1_protocol::model_selection::ModelSelection {
        agent_id: "fake".into(),
        model_id: "large".into(),
        ..Default::default()
    };
    let change = WorkstreamUpdateParams {
        thread_id: p.project(),
        change: WorkstreamChange::FallbackModel(Some(fallback)),
    };
    ask::<WorkstreamUpdate>(&p.h.engine, &change).await.unwrap();
    p.add(json!([measure("Step 0")])).await;
    p.settles().await;
    hands_in_to_the_lead(&mut p, "Step 0").await;
    for title in ["Step 1", "Step 2", "Step 3"] {
        p.add(json!([measure(title)])).await;
    }
    p.lead.fails("usage limit reached");
    let told = p.lead.prompted().await;
    assert!(told.contains("The model that was working"), "{told}");
    let more = json!({ "action": "add", "tasks": [measure("Step 4")] });
    stopped(&p.tasks(more).await);
}

#[tokio::test]
async fn a_lead_with_results_to_read_is_not_compacted() {
    let mut p = Led::new().await;
    p.h.engine.gather_results_for(Duration::from_secs(3600));
    p.add(json!([measure("Cold"), measure("Warm")])).await;
    let long = Usage {
        context_tokens: Some(120_000),
        ..Usage::default()
    };
    p.lead.end_with(StopReason::EndTurn, None, long);
    until_run_ended(&p.h, &p.project()).await;
    let [cold, _warm] = p.two_chats("Cold").await;
    let chat = p.task("Cold").await.chat.unwrap();
    finish(&p, &cold, &chat, measured()).await;
    p.until_task("Cold", |task| task.stage == TaskStage::Done)
        .await;
    let minutes = |count: i64| now_ms() + count * 60_000;
    for later in [5, 21] {
        p.h.engine
            .look_after_projects(minutes(later))
            .await
            .unwrap();
    }
    assert_eq!(p.turns(), 1);
    assert!(p.h.engine.store().queued(&p.project()).unwrap().is_empty());
}
