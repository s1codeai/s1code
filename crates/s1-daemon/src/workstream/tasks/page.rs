use s1_protocol::workstream::task::{CheckState, TaskCheck, condition, conditions};

use crate::store::TaskRun;

#[derive(Clone, Debug, serde::Deserialize)]
pub(crate) struct Amendment {
    pub old: Option<String>,
    pub below: Option<String>,
    pub text: String,
}

pub(crate) fn lines(text: &str) -> Vec<String> {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(str::to_owned)
        .collect()
}

pub(crate) fn mine_after(before: &str, mine: &[String], now: &str) -> Vec<String> {
    let known = lines(before);
    lines(now)
        .into_iter()
        .filter(|line| mine.contains(line) || !known.contains(line))
        .collect()
}

pub(crate) fn amend(body: &str, mine: &[String], edits: &[Amendment]) -> Result<String, String> {
    let mut page = body.to_owned();
    for edit in edits {
        let text = edit.text.trim_end();
        match (&edit.old, &edit.below) {
            (Some(old), _) => {
                if old.trim().is_empty() || !page.contains(old.as_str()) {
                    return Err(format!("The page does not contain “{old}”."));
                }
                page = page.replacen(old.as_str(), text, 1);
            }
            (None, Some(below)) => {
                let Some(at) = page
                    .find(below.as_str())
                    .filter(|_| !below.trim().is_empty())
                else {
                    return Err(format!("The page does not contain “{below}”."));
                };
                let end = page[at + below.len()..]
                    .find('\n')
                    .map_or(page.len(), |next| at + below.len() + next);
                page.insert_str(end, &format!("\n{text}"));
            }
            (None, None) => {
                let gap = match (page.lines().last(), text.lines().next()) {
                    (None, _) => "",
                    (Some(last), Some(next))
                        if condition(last).is_some() && condition(next).is_some() =>
                    {
                        "\n"
                    }
                    _ => "\n\n",
                };
                page = format!("{}{gap}{text}", page.trim_end());
            }
        }
    }
    let kept = lines(&page);
    match mine.iter().find(|line| !kept.contains(line)) {
        Some(line) => Err(format!(
            "The user wrote “{line}”, it stays as it is. Put a suggestion on a line below it."
        )),
        None => Ok(page.trim().to_owned()),
    }
}

pub(crate) fn checks(body: &str, runs: &[TaskRun], accepted: bool) -> Vec<TaskCheck> {
    conditions(body)
        .into_iter()
        .map(|condition| {
            let found = runs.iter().rev().find_map(|run| {
                let checked = run
                    .report
                    .checks
                    .iter()
                    .find(|checked| checked.text == condition.text)?;
                let state = match (checked.met, run.review) {
                    (true, true) => CheckState::Met,
                    (true, false) => CheckState::Claimed,
                    (false, _) => CheckState::Unmet,
                };
                Some((state, checked.proof.clone()))
            });
            let (state, proof) = found.map_or((CheckState::Open, None), |(state, proof)| {
                (state, Some(proof).filter(|proof| !proof.is_empty()))
            });
            TaskCheck {
                text: condition.text.to_owned(),
                yours: condition.yours,
                state: match (condition.yours, accepted) {
                    (true, true) => CheckState::Met,
                    (true, false) => CheckState::Open,
                    (false, _) => state,
                },
                proof,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use s1_protocol::ids::{ProjectTaskId, ThreadId};

    use super::*;
    use crate::store::{Checked, Report};

    fn put(old: Option<&str>, below: Option<&str>, text: &str) -> Amendment {
        Amendment {
            old: old.map(str::to_owned),
            below: below.map(str::to_owned),
            text: text.into(),
        }
    }

    #[test]
    fn what_the_user_wrote_stays() {
        let body = "Slow to open\n\nReads the list again\n\n- [ ] under 100 ms";
        let mine = lines("Slow to open\n- [ ] under 100 ms");
        let below = amend(
            body,
            &mine,
            &[put(None, Some("Slow to open"), "建议：420 ms")],
        );
        assert!(below.unwrap().starts_with("Slow to open\n建议：420 ms\n"));
        let end = amend(
            body,
            &mine,
            &[put(None, None, "- [ ] the list stays fresh")],
        )
        .unwrap();
        assert!(end.ends_with("under 100 ms\n- [ ] the list stays fresh"));
        let theirs = amend(body, &mine, &[put(Some("Reads the list again"), None, "x")]);
        assert!(theirs.is_ok());
        for edit in [
            put(Some("Slow to open"), None, "Quick"),
            put(Some("under 100 ms"), None, "under 500 ms"),
            put(Some("nowhere"), None, "x"),
            put(None, Some("nowhere"), "x"),
        ] {
            assert!(amend(body, &mine, &[edit]).is_err());
        }
    }

    #[test]
    fn a_line_belongs_to_who_wrote_it_last() {
        let mine = lines("one");
        assert_eq!(
            mine_after("one\ntwo", &mine, "one\ntwo\nthree"),
            ["one", "three"]
        );
        assert_eq!(
            mine_after("one\ntwo", &mine, "two, really"),
            ["two, really"]
        );
    }

    fn run(review: bool, checks: &[(&str, bool)]) -> TaskRun {
        TaskRun {
            run_id: 1,
            task_id: ProjectTaskId::from_raw("ptk_1"),
            thread_id: ThreadId::from_raw("thr_1"),
            review,
            nudged: false,
            closed: true,
            head: None,
            report: Report {
                checks: checks
                    .iter()
                    .map(|(text, met)| Checked {
                        text: (*text).into(),
                        met: *met,
                        proof: "ran it".into(),
                    })
                    .collect(),
                ..Report::default()
            },
        }
    }

    #[test]
    fn a_result_counts_only_for_the_words_it_was_given_for() {
        let states = |body: &str, runs: &[TaskRun]| -> Vec<CheckState> {
            checks(body, runs, false)
                .into_iter()
                .map(|check| check.state)
                .collect()
        };
        let body = "- [ ] a\n- [ ] b\n- [ ] @you c";
        let first = run(false, &[("a", true), ("b", true), ("c", true)]);
        assert_eq!(
            states(body, std::slice::from_ref(&first)),
            [CheckState::Claimed, CheckState::Claimed, CheckState::Open]
        );
        let review = run(true, &[("a", true), ("b", false)]);
        assert_eq!(
            states(body, &[first.clone(), review.clone()]),
            [CheckState::Met, CheckState::Unmet, CheckState::Open]
        );
        let again = run(false, &[("b", true)]);
        assert_eq!(
            states(body, &[first, review.clone(), again]),
            [CheckState::Met, CheckState::Claimed, CheckState::Open]
        );
        assert_eq!(states("- [ ] a, faster", &[review]), [CheckState::Open]);
        assert_eq!(checks(body, &[], true)[2].state, CheckState::Met);
    }
}
