use s1_protocol::ids::{ClientMsgId, ThreadId};
use s1_protocol::item::ItemBody;
use s1_protocol::model::{Actor, ThreadSummary};
use s1_protocol::workstream::InterfaceLanguage;

use super::feed;
use crate::engine::Engine;
use crate::store::{QueuedMessage, Store, StoreResult};

const STEPS: &str = r#"Open the Project so the user knows where to begin.

1. Look first, and only look. Read the name and the goal. If there is a workspace, read a few things in it: the README, AGENTS.md or CLAUDE.md, the last ten commits, and the files the name and the goal point at. Change no file, run nothing that changes anything, put nothing on the list, save nothing to instructions, memory, library or Activity.
2. Ask one question with `project_ask`:
   - With a goal: where to begin. Two or three directions that differ in kind, such as measuring first, a plan first, or fixing the one thing you saw. Not three wordings of one step.
   - Without a goal: what this Project looks after. Offer the two or three things the name and the workspace suggest, each with the fact that made you think so.
   - Each direction is something you can start at once. `label` says it in a few words, `detail` says in one short line what it starts and what it costs. The one you would pick comes first. Do not mark it as recommended, the first place says so.
   - Offer only directions. The card of the question ends with a row for the user's own words by itself, so never add an option such as "something else" or "I'll say it myself".
3. Your reply, at most three lines. Each line is one sentence with one fact, under 40 Chinese characters or 25 English words: the goal in your own words, then the one or two things you saw that matter most for it, each with a path or a number. Leave the rest for later. Without a workspace, say in one line that you cannot see any code. No greeting, no list of what you can do, no repeat of the options, no `NO_REPLY`.
4. End your turn. Nothing starts before the user chooses or writes.
5. After their answer:
   - With a goal, the direction they chose is their order, and the rules for the list apply.
   - Without a goal, their answer to your question is the goal: save it with `project_goal` and name in one or two lines the first steps you would take. Nothing starts and nothing goes on the list before they agree. When they write about something else instead, follow that and save no goal.

Write in the language of the goal, or of the name when there is no goal. When neither tells, use the interface language. Chinese sentences use full-width punctuation（，。：？）; digits and Latin letters stay half-width."#;

pub(crate) fn text(
    name: &str,
    goal: Option<&str>,
    workspace: Option<&str>,
    language: InterfaceLanguage,
) -> String {
    let goal = goal.unwrap_or("none");
    let workspace = workspace.unwrap_or(
        "none. This Project works without a code folder, and one cannot be added to it later",
    );
    format!(
        "[s1code: the user has just created this Project and has not written anything yet. This is your opening turn.]\n\nName: {name}\nGoal: {goal}\nWorkspace: {workspace}\nInterface language: {language}\n\n{STEPS}"
    )
}

fn heard(store: &Store, thread: &ThreadId) -> StoreResult<Option<Vec<ItemBody>>> {
    let Some(turn) = store.open_turn(thread)? else {
        return Ok(None);
    };
    let heard = store.messages_of_turn(thread, &turn.id)?;
    let opens = heard.first().is_some_and(|body| {
        matches!(body, ItemBody::UserMsg { client_msg_id: Some(id), .. } if *id == ClientMsgId::opening())
    });
    Ok(opens.then_some(heard))
}

pub(crate) fn runs(store: &Store, thread: &ThreadId) -> StoreResult<bool> {
    Ok(heard(store, thread)?.is_some())
}

pub(crate) fn user_came_first(store: &Store, project: &ThreadId) -> StoreResult<bool> {
    let Some(heard) = heard(store, project)? else {
        return Ok(false);
    };
    let own_words = |body: &ItemBody| {
        body.is_user_authored()
            && !matches!(body, ItemBody::UserMsg { client_msg_id: Some(id), .. } if id.answers().is_some())
    };
    Ok(heard.iter().any(own_words)
        || store
            .queued(project)?
            .iter()
            .any(QueuedMessage::is_user_authored))
}

pub(crate) fn user_wrote(engine: &Engine, thread: &ThreadSummary, message: &QueuedMessage) {
    let first = thread.workstream.is_some()
        && thread.latest_user_message_at.is_none()
        && message.is_user_authored();
    let answer = message
        .client_msg_id
        .as_ref()
        .and_then(ClientMsgId::answers);
    if first
        && answer.is_none()
        && let Err(error) = close_question(engine, thread)
    {
        tracing::warn!(thread = %thread.thread_id, %error, "the question of an opening stayed open");
    }
}

fn close_question(engine: &Engine, thread: &ThreadSummary) -> StoreResult<()> {
    let (store, project) = (engine.store(), &thread.thread_id);
    if store
        .accepted_item(project, &ClientMsgId::opening())?
        .is_none()
    {
        return Ok(());
    }
    for post in store.open_questions_of(project)? {
        feed::remove(engine, project, &post, Actor::System)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_goal_or_folder_is_said_and_words_of_the_user_stay_as_they_are() {
        let bare = text("Notes", None, None, InterfaceLanguage::English);
        assert!(bare.contains("\nGoal: none\nWorkspace: none. This Project works without"));
        assert!(bare.contains("\nInterface language: en\n\nOpen the Project"));
        let braces = text(
            "{{goal}}",
            Some("{{workspace}}"),
            Some("/notes"),
            InterfaceLanguage::Chinese,
        );
        assert!(braces.contains("\nName: {{goal}}\nGoal: {{workspace}}\nWorkspace: /notes\n"));
    }
}
