use s1_protocol::ids::ProjectTaskId;
use s1_protocol::workstream::task::TaskStage;

use crate::store::TaskRow;

fn overlap(a: &str, b: &str) -> bool {
    let parts = |path: &str| -> Vec<String> {
        path.split('/')
            .filter(|part| !part.is_empty() && *part != ".")
            .take_while(|part| !part.contains('*'))
            .map(str::to_lowercase)
            .collect()
    };
    let (a, b) = (parts(a), parts(b));
    a.iter().zip(&b).all(|(a, b)| a == b)
}

fn meets(a: &TaskRow, b: &TaskRow) -> bool {
    a.area
        .iter()
        .any(|one| b.area.iter().any(|other| overlap(one, other)))
}

pub(crate) fn may_start(row: &TaskRow) -> bool {
    row.stage == TaskStage::Queue && row.written && row.question.is_none() && row.stuck.is_none()
}

pub(crate) fn next(rows: &[TaskRow], room: usize, one_folder: bool) -> Vec<ProjectTaskId> {
    let waits = |row: &TaskRow| {
        row.after.iter().any(|id| {
            rows.iter().any(|other| {
                other.id == *id && !matches!(other.stage, TaskStage::Ready | TaskStage::Done)
            })
        })
    };
    let clashes = |a: &TaskRow, b: &TaskRow| !a.reads && !b.reads && (one_folder || meets(a, b));
    let mut busy: Vec<&TaskRow> = rows
        .iter()
        .filter(|row| matches!(row.stage, TaskStage::Work | TaskStage::Review))
        .collect();
    let mut chosen = Vec::new();
    for row in rows.iter().filter(|row| may_start(row)) {
        if chosen.len() == room {
            break;
        }
        if waits(row) || busy.iter().any(|other| clashes(row, other)) {
            continue;
        }
        busy.push(row);
        chosen.push(row.id.clone());
    }
    chosen
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(id: &str, stage: TaskStage, area: &[&str], after: &[&str]) -> TaskRow {
        TaskRow {
            id: ProjectTaskId::from_raw(id),
            title: id.into(),
            stage,
            body: String::new(),
            said: Vec::new(),
            mine: Vec::new(),
            area: area.iter().map(|path| (*path).into()).collect(),
            after: after
                .iter()
                .map(|id| ProjectTaskId::from_raw(*id))
                .collect(),
            weight: None,
            reads: false,
            place: 0,
            question: None,
            stuck: None,
            summary: None,
            found: Vec::new(),
            written: true,
            note: None,
            rounds: 0,
            passed: None,
            created_at: 1,
            updated_at: 1,
        }
    }

    fn names(rows: &[TaskRow], room: usize) -> Vec<String> {
        next(rows, room, false)
            .iter()
            .map(ToString::to_string)
            .collect()
    }

    #[test]
    fn work_in_the_same_place_or_after_another_waits() {
        use TaskStage::{Done, Idea, Queue, Ready, Review, Work};
        let mut rows = vec![
            row("busy", Work, &["src/search"], &[]),
            row("same", Queue, &["src/search/main.rs"], &[]),
            row("beside", Queue, &["src/searchbar"], &[]),
            row("twin", Queue, &["./src/searchbar/"], &[]),
            row("idea", Idea, &["docs"], &[]),
            row("later", Queue, &["docs"], &["busy"]),
            row("free", Queue, &["app"], &["passed", "gone"]),
            row("passed", Ready, &[], &[]),
            row("old", Done, &[], &[]),
        ];
        assert_eq!(names(&rows, 9), ["beside", "free"]);
        assert_eq!(names(&rows, 1), ["beside"]);
        assert!(names(&rows, 0).is_empty());
        rows[0].stage = Review;
        assert_eq!(names(&rows, 9), ["beside", "free"]);
        rows[0].stage = Ready;
        assert_eq!(names(&rows, 9), ["same", "beside", "later", "free"]);
        let alone: Vec<_> = next(&rows, 9, true)
            .iter()
            .map(ToString::to_string)
            .collect();
        assert_eq!(alone, ["same"]);
        rows[1].written = false;
        rows[2].reads = true;
        assert_eq!(names(&rows, 9), ["beside", "twin", "later", "free"]);
    }

    #[test]
    fn the_whole_repository_meets_everything() {
        assert!(overlap("", "src/a"));
        assert!(overlap("src/*.rs", "src/a.rs"));
        assert!(!overlap("src/a", "src/b"));
    }
}
