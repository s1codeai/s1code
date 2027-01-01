use s1_protocol::ids::ProjectTaskId;
use s1_protocol::model::{Actor, Timestamp};
use s1_protocol::workstream::task::{
    CheckState, ProjectTask, ProjectTasks, TaskCheck, TaskEdit, TaskEvent, TaskEventKind,
    TaskStage, conditions, first_title,
};

fn noted(id: &ProjectTaskId, text: &str, stage: TaskStage, at: Timestamp) -> ProjectTask {
    let mut task = ProjectTask {
        task_id: id.clone(),
        title: first_title(text),
        stage,
        body: text.trim().to_owned(),
        said: Vec::new(),
        checks: Vec::new(),
        question: None,
        stuck: None,
        summary: None,
        filling: true,
        asks: false,
        waits_for_checks: false,
        goes_on: false,
        note: None,
        after: Vec::new(),
        area: Vec::new(),
        weight: None,
        chat: None,
        reviewer: None,
        events: Vec::new(),
        created_at: at,
        updated_at: at,
    };
    recheck(&mut task);
    task
}

fn recheck(task: &mut ProjectTask) {
    let known = std::mem::take(&mut task.checks);
    task.checks = conditions(&task.body)
        .into_iter()
        .map(|condition| {
            known
                .iter()
                .find(|check| check.text == condition.text && check.yours == condition.yours)
                .cloned()
                .unwrap_or_else(|| TaskCheck {
                    text: condition.text.to_owned(),
                    yours: condition.yours,
                    state: CheckState::Open,
                    proof: None,
                })
        })
        .collect();
}

fn log(task: &mut ProjectTask, kind: TaskEventKind, text: Option<&str>, at: Timestamp) {
    task.events.push(TaskEvent {
        at,
        by: Actor::User,
        kind,
        text: text.map(str::to_owned),
        thread_id: None,
    });
}

fn start(task: &mut ProjectTask, at: Timestamp) {
    if task.stuck.take().is_some() {
        if task.stage != TaskStage::Queue {
            task.stage = TaskStage::Work;
        }
    } else if task.stage == TaskStage::Idea && task.question.is_none() {
        task.stage = match task.chat {
            Some(_) => TaskStage::Work,
            None => TaskStage::Queue,
        };
    } else {
        return;
    }
    log(task, TaskEventKind::Started, None, at);
}

pub(super) fn show(edit: &TaskEdit, at: Timestamp, shown: &mut ProjectTasks) {
    let tasks = &mut shown.tasks;
    let place = |tasks: &[ProjectTask], id: &ProjectTaskId| {
        tasks.iter().position(|task| task.task_id == *id)
    };
    match edit {
        TaskEdit::Create {
            task_id,
            text,
            start,
        } => {
            if place(tasks, task_id).is_some() {
                return;
            }
            let stage = match start {
                true => TaskStage::Queue,
                false => TaskStage::Idea,
            };
            let mut task = noted(task_id, text, stage, at);
            log(&mut task, TaskEventKind::Noted, None, at);
            if *start {
                log(&mut task, TaskEventKind::Started, None, at);
            }
            tasks.push(task);
        }
        TaskEdit::Write {
            task_id,
            title,
            body,
        } => {
            let Some(index) = place(tasks, task_id) else {
                return;
            };
            let task = &mut tasks[index];
            if let Some(title) = title {
                title.trim().clone_into(&mut task.title);
            }
            if let Some(body) = body {
                body.text.trim().clone_into(&mut task.body);
                recheck(task);
            }
        }
        TaskEdit::Start { task_ids } => {
            for task in tasks
                .iter_mut()
                .filter(|task| task_ids.contains(&task.task_id))
            {
                start(task, at);
            }
        }
        TaskEdit::Shelve { task_id } => {
            if let Some(index) = place(tasks, task_id) {
                let task = &mut tasks[index];
                task.stage = TaskStage::Idea;
                task.stuck = None;
                log(task, TaskEventKind::Shelved, None, at);
            }
        }
        TaskEdit::First { task_id } => {
            if let Some(index) = place(tasks, task_id) {
                tasks[..=index].rotate_right(1);
            }
        }
        TaskEdit::Drop { task_id } => {
            if let Some(index) = place(tasks, task_id) {
                let gone = tasks.remove(index);
                shown.done -= u32::from(gone.stage == TaskStage::Done && shown.done > 0);
            }
        }
        TaskEdit::Answer { task_id, text } => {
            let Some(index) = place(tasks, task_id) else {
                return;
            };
            let task = &mut tasks[index];
            let Some(asked) = task.question.take() else {
                return;
            };
            let text = text.trim();
            task.body = format!("{}\n\n{} {text}", task.body, asked.title)
                .trim()
                .to_owned();
            recheck(task);
            task.filling = task.checks.is_empty();
            log(task, TaskEventKind::Answered, Some(text), at);
        }
        TaskEdit::Join { note } => {
            let parts = |task: &ProjectTask| task.note.as_ref() == Some(note);
            let Some(first) = tasks.iter().position(parts) else {
                return;
            };
            let text: Vec<&str> = tasks
                .iter()
                .filter(|task| parts(task))
                .flat_map(|task| &task.said)
                .map(String::as_str)
                .collect();
            let mut whole = noted(note, &text.join("\n"), TaskStage::Idea, at);
            log(&mut whole, TaskEventKind::Joined, None, at);
            tasks.insert(first, whole);
            tasks.retain(|task| !parts(task));
        }
        TaskEdit::Accept { task_id } => {
            let Some(index) = place(tasks, task_id) else {
                return;
            };
            let task = &mut tasks[index];
            if task.stage != TaskStage::Ready {
                return;
            }
            task.stage = TaskStage::Done;
            task.stuck = None;
            task.updated_at = at;
            for check in task.checks.iter_mut().filter(|check| check.yours) {
                check.state = CheckState::Met;
            }
            log(task, TaskEventKind::Accepted, None, at);
            shown.done += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use s1_protocol::ids::ThreadId;
    use s1_protocol::workstream::task::{BodyEdit, TaskQuestion, TaskStuck, TaskTrouble};

    use super::*;

    fn id(name: &str) -> ProjectTaskId {
        ProjectTaskId::from_raw(name)
    }

    fn list(stages: &[(&str, TaskStage)]) -> ProjectTasks {
        ProjectTasks {
            revision: 1,
            tasks: stages
                .iter()
                .map(|(name, stage)| noted(&id(name), "Slow\n- [ ] fast", *stage, 1))
                .collect(),
            done: 0,
            order: Vec::new(),
        }
    }

    fn names(shown: &ProjectTasks) -> Vec<&str> {
        shown.tasks.iter().map(|t| t.task_id.as_str()).collect()
    }

    #[test]
    fn a_note_shows_before_the_daemon_answers_and_only_once() {
        let mut shown = list(&[]);
        for start in [false, true] {
            let edit = TaskEdit::Create {
                task_id: id(if start { "b" } else { "a" }),
                text: "Search drops a letter\n- [ ] both boxes wait".into(),
                start,
            };
            show(&edit, 5, &mut shown);
            show(&edit, 5, &mut shown);
        }
        assert_eq!(names(&shown), ["a", "b"]);
        let [idea, order] = &shown.tasks[..] else {
            panic!("{shown:?}")
        };
        assert_eq!(
            (idea.stage, order.stage),
            (TaskStage::Idea, TaskStage::Queue)
        );
        assert!(idea.filling && idea.title == "Search drops a letter");
        assert_eq!(idea.checks.len(), 1);
    }

    #[test]
    fn starting_follows_where_the_task_stands() {
        use TaskStage::{Idea, Queue, Ready, Review, Work};
        let mut shown = list(&[
            ("new", Idea),
            ("old", Idea),
            ("asked", Idea),
            ("stuck", Review),
            ("full", Queue),
            ("ready", Ready),
        ]);
        shown.tasks[1].chat = Some(ThreadId::from_raw("thr_1"));
        shown.tasks[2].question = Some(TaskQuestion {
            title: "Which?".into(),
            detail: None,
            options: Vec::new(),
            post_id: None,
        });
        for at in [3, 4] {
            shown.tasks[at].stuck = Some(TaskStuck {
                trouble: TaskTrouble::Failed,
                text: None,
            });
        }
        let all = TaskEdit::Start {
            task_ids: shown.tasks.iter().map(|t| t.task_id.clone()).collect(),
        };
        show(&all, 2, &mut shown);
        let stages: Vec<_> = shown.tasks.iter().map(|task| task.stage).collect();
        assert_eq!(stages, [Queue, Work, Idea, Work, Queue, Ready]);
        assert!(shown.tasks.iter().all(|task| task.stuck.is_none()));
    }

    #[test]
    fn a_changed_condition_is_open_again_and_the_others_keep_their_result() {
        let mut shown = list(&[("a", TaskStage::Work)]);
        let task = &mut shown.tasks[0];
        task.body = "- [ ] one\n- [ ] two".into();
        recheck(task);
        for check in &mut task.checks {
            check.state = CheckState::Met;
        }
        let edit = TaskEdit::Write {
            task_id: id("a"),
            title: Some(" Faster ".into()),
            body: Some(BodyEdit {
                before: task.body.clone(),
                text: "- [ ] one\n- [ ] two, twice".into(),
            }),
        };
        show(&edit, 2, &mut shown);
        let states: Vec<_> = shown.tasks[0].checks.iter().map(|c| c.state).collect();
        assert_eq!(states, [CheckState::Met, CheckState::Open]);
        assert_eq!(shown.tasks[0].title, "Faster");
    }

    #[test]
    fn answering_joining_ordering_accepting_and_dropping_show_at_once() {
        let mut shown = list(&[
            ("a", TaskStage::Queue),
            ("b", TaskStage::Idea),
            ("c", TaskStage::Idea),
            ("d", TaskStage::Ready),
        ]);
        for (at, said) in [(1, "one"), (2, "two")] {
            shown.tasks[at].note = Some(id("n"));
            shown.tasks[at].said = vec![said.into()];
        }
        shown.tasks[0].question = Some(TaskQuestion {
            title: "Which part?".into(),
            detail: None,
            options: Vec::new(),
            post_id: None,
        });
        let answer = TaskEdit::Answer {
            task_id: id("a"),
            text: " Opening ".into(),
        };
        show(&answer, 2, &mut shown);
        assert!(shown.tasks[0].body.ends_with("\n\nWhich part? Opening"));
        assert!(shown.tasks[0].question.is_none() && !shown.tasks[0].filling);
        show(&TaskEdit::Join { note: id("n") }, 2, &mut shown);
        assert_eq!(names(&shown), ["a", "n", "d"]);
        assert_eq!(shown.tasks[1].body, "one\ntwo");
        show(&TaskEdit::First { task_id: id("d") }, 2, &mut shown);
        assert_eq!(names(&shown), ["d", "a", "n"]);
        show(&TaskEdit::Accept { task_id: id("d") }, 9, &mut shown);
        assert_eq!((shown.tasks[0].stage, shown.done), (TaskStage::Done, 1));
        show(&TaskEdit::Drop { task_id: id("d") }, 9, &mut shown);
        assert_eq!((names(&shown), shown.done), (vec!["a", "n"], 0));
    }
}
