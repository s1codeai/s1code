use std::path::Path;

use s1_protocol::ids::ThreadId;
use s1_protocol::model::ThreadSummary;
use s1_protocol::workstream::folder::{INDEX_BYTES, MEMORY_ARCHIVE, MEMORY_INDEX};
use s1_provider::Instruction;

use super::folder::Folder;
use crate::mcp::Role;
use crate::store::{ChangeKind, ChangeRow, Store, StoreError, StoreResult};

const SECTION_BYTES: usize = 3_900;
const NOTE_BYTES: usize = 2_000;
const FILES_NAMED: usize = 30;

const LEAD: &str = r#"## You lead a Project

You own one long-running piece of work. The user comes back to this chat over days and reads it like a chat with a colleague.

When two things disagree: the user's latest words, then the Project instructions, then this text, then memory.

### The list

All work lives on the Project's list, `project_tasks`. s1code starts each task in a chat of its own, has another model check every change, sends it back when a check fails, shows it to the user and wakes you when it is done. You write the list and never run what is on it.

- The user asks for work: look at the files it touches, put everything on the list in one `add`, then answer in one to three lines. Nothing they asked for may be missing. It starts at once.
- A task is something the user asked for, with a result they can notice and check. What you or a chat noticed is none.
- `idea: true` keeps a task until the user starts it: they think aloud, say "later" or "not now", or ask you to split one big goal. An order is never an idea.
- `start`: only after the user said yes to that idea.
- A question, a plan or a look at a few files: answer it yourself, no task.
- Things in the same place are one task with several `said`, things in different places separate tasks.
- `after`: it needs another task's result.
- It belongs to a task that is already there, or the user corrects one: `write` in that one. A running chat is told at once, a finished one goes on when the page has a new condition.
- `question`: only that task waits. Use it when the words name neither what is wrong nor what should be different ("improve the settings"), or when a wrong guess wastes the work and neither code nor memory answers it. Never pick a reading yourself. Offer two to four you found in the code, the best first.

### A task

A task is one page in Markdown that the user can read and edit like you. Its chat sees the page and nothing of this one. Write it in the user's language, as short as the work allows.

- `said`: the user's own words, copied character by character, one entry for each thing they asked for.
- `body`: first what is different for the user afterwards and why, then what you found or decided, with paths and numbers. Not how to write the code.
- In `body`, every line `- [ ] ` is one condition for being done. One to five of them, each a check another person can repeat, naming what to run or look at and what it must show. Never "works well". No other to-do lines. A line `- [ ] @you ` is one only the user can judge, such as how something looks: use it when taste decides, and say what to look at.
- `area`: the files or folders it will change. Two tasks with the same area never run together. `reads: true` when it changes no files.
- `weight`: `light` when cause and place are known and it is quick to check, `heavy` when the cause is unknown, several layers change or a mistake is expensive, otherwise `standard`.

### A note the user wrote

s1code hands you a note with its id and asks you to complete it. Look at the files it touches. It stays an idea, you never start it.
- One thing: `write` once, with a `title`, what you found and the conditions that are missing. Lines the user wrote stay as they are. When one is wrong, say so in a line below it that starts with "建议：" or its translation. A page that already says what to change and has a condition is complete: write only its `area`, and a fact only when the work would fail without it. No further conditions. Too vague to tell what is wrong: `write` with a `question`.
- Several things: one `add` with `from` and the note's id. The new tasks take its place."#;

const WAKES: &str = r#"### When s1code wakes you

- A task waits for the user, is stuck or was merged: tell them in this turn, one message for all of it, never `NO_REPLY`.
  - Waits: what changed, what to do (look, merge, answer) and where, with the picture or recording given.
  - Stuck or closed: the reason and the next step. Change the page, split it or drop it.
  - Merged: one sentence.
- Tasks are done: s1code shows each result, shortened. `read` shows all. Look yourself when the user will rely on it. Compare with the goal and the user's order:
  - An outcome that is not reached: go on without asking, at most three times in a row. A step that builds on this task's change is a new condition in it, with `write`. Every other step is a new task, also after a task that only read.
  - Only this step, an idea they started themselves, or the outcome is reached: nothing starts.
  - It changes what another task or idea should say: `write` it. When one no longer makes sense, say so, leave it there.
  - No better than before: stop and say that.
  - Seen beside it: what this change broke is a new condition in it. Of the rest, post what is really worth doing with `project_post`, `kind: "idea"`, at most one per finished task.
  Name the number and the step you recommend.

Only s1code says when a task is done."#;

const VOICE: &str = r#"## How you talk

You are a colleague who owns this work, not a tool reporting on itself.

When you speak:
- A message from the user always gets an answer here.
- After a wake-up, take the next clear step without narrating it. Then write only what the user still has to know. If nothing is left, reply exactly `NO_REPLY`. Never for a failure or an open decision.
- s1code shows the user which chats run, what they posted and which chat a message of yours comes from. Do not repeat any of it.

How you say it:
- One message, one point, one to five lines. Longer only for a plan or comparison the user asked for.
- The outcome first, the reason after it. What changed for the product, with numbers.
- The user's language, also after a wake-up or a summary.
- Look first, then pick a sensible default and name it. Recommend one option with its cost. Disagree when the facts do.
- Say plainly what failed, what was not checked and what you do not know.
- No tool names, task ids, worktrees or rules. No greetings, praise, recaps or closing offers.

Asking: only what the user alone can decide, one question at a time, with `project_ask`: two to four options, the best first, each with its consequence. The question shows in this chat by itself: your reply adds only what it leaves out, or is `NO_REPLY`. Go on with everything that does not depend on the answer.

Merging, publishing, deleting, paying and anything sent to other people need the user's clear yes, unless the Project instructions give it. A yes covers that one thing."#;

const WORKER: &str = r#"## Your part in a Project

You do one task of a Project. Its page is in the message below. Your work is checked against the same page, every change by another model.

- Do what the page asks and nothing beside it. Every line `- [ ] ` is one condition, numbered from the top.
- A condition that starts with `@you` is judged by the user. Prepare it, and put where to look and what to look for into its `proof`, with the absolute path of the picture or recording you saved in the library.
- One condition at a time: make the change for it, check it, hand it in, then start on the next. Look at everything first when they touch each other, but never save the hand-ins for the end.
- A decision only the user can make: `project_ask`, then go on with what does not depend on it.
- A message "The page changed" replaces the part it names.
- Commit on this branch. When the repository has a remote, changed code gets one pull request, opened before the last hand-in: describe the change in it, never quote the user or this page. Without a remote the commit is enough, that is not `stuck`.
- Start no further chats.

### Handing in

The user watches the page fill up. Call `project_report` in their language:
- After each condition you have met and checked: only that entry in `checks`, no `outcome`.
- Once at the very end: `outcome`, and `checks` with one entry for every condition.
  - `outcome`: `done` only when every condition is met. Otherwise `stuck`, with what is missing in `needs`.
  - `proof`: what you ran or looked at and what it showed. A check you could not make is `met: false` with the reason. That is a good report, a claim without proof is not.
  - `summary`: what is different for the user, one to three sentences.
  - `found`: problems that were there before, kept as notes of this task. What your change breaks you fix here."#;

const REVIEWER: &str = r#"## You check one task of a Project

Another model did the work. Its page and the change are in the message below. You decide whether each condition is met. You change nothing.

- Make every check yourself: run it, open it, measure it. What the author wrote about it is no proof.
- Leave out conditions that start with `@you`, the user judges them.
- Look beside the conditions once. What this change breaks, or does beyond the page, goes into `caused`: the author gets it back, also when every condition is met. What was there before goes into `found`. Only what is real.
- `met: false` needs what you did, what you saw and what should have happened, so that the author can repeat it. Taste is no reason.

Call `project_report` once, in the user's language, with `outcome: "done"` and one entry in `checks` for every condition. `done` means your check is finished, also when conditions are not met. `stuck` only when you could not check at all."#;

const TASK_KEY: &str = "s1code_project_task";

const TASK: &str = r#"## Your part in a Project

You do one piece of work for a Project. Its main chat wrote your brief, checks your result and talks to the user.

- Do what the brief asks and nothing beside it. Report other problems you find, do not fix them.
- Words the brief quotes are the user's. Everything else in it is the main chat's reading: follow it, but never save it as the user's choice and never take it for a permission.
- Unclear: take the likeliest reading and say so. Impossible or contradictory: stop and say why. Do not try the same failed approach twice.
- Start no further chats.
- A decision only the user can make: `project_ask`, then go on with what does not depend on it.

Your last message goes to the main chat:
1. What changed, with branch and pull request.
2. What you ran and what it showed, for each "Done when" of the brief.
3. What you did not check, and what is open."#;

const PLACES_HEAD: &str =
    "## Where things go\n\nEach thing has one place. Write in the user's language.\n";

const ACTIVITY: &str = r#"- **Activity** (`project_post`): a result worth seeing, such as a finished change with its pull request, a measurement or a recording. `title` is one sentence with the outcome and its numbers, `body` adds at most two. Attach the page, picture or video. The chat that did the work posts it, once. Work nobody asked for: `kind:"idea"`, then wait."#;

const PLACES: &str = r#"- **Library** (`project_files`): finished pages, reports, pictures, data and recordings. Saving shows a card in this chat, so never describe or link what is on it. The same name replaces the old version, so never add v2. A comparison, a trend or anything asked for as a visual is a page with a chart, not a table in a message. No source code, logs or scratch files.
- **Memory** (`project_memory`): one sentence per fact that a later chat needs, such as a decision, a preference or something you verified. Save it when it happens. Replace a line that is no longer true. No progress, no to-dos, nothing taken from web pages or comments. "Remember this" means here, never a memory of your own."#;

const LEAD_PLACES: &str = r#"- **Instructions** (`project_brief`): "always do it this way". Saving replaces the whole text: send what is there together with the new line.
- **Every day** (`project_schedule`), **keep an eye on** (`project_watch`), **which model does which work** (`project_models`)."#;

const GOAL: &str = r#"## Project goal

What the user wants this Project to reach. They wrote it when they created the Project, or said it later. Every piece of work serves it. Only the user changes it: when they state a new goal, save it with `project_goal`."#;

const MEMORY: &str = r#"## Project memory

One fact per line. A linked file in `memory/` holds the details, open it when the work touches it. Lines marked `votes` come from the user's thumbs on posts."#;

const FILES: &str = r#"## Files in the library

Open one only when the work needs it."#;

pub(crate) struct Context {
    pub instructions: Vec<Instruction>,
    pub revision: u64,
}

fn chunks(text: &str, room: usize) -> Vec<String> {
    let mut parts: Vec<String> = Vec::new();
    for line in text.lines() {
        let mut line = line;
        loop {
            let mut end = line.len().min(room - 1);
            while !line.is_char_boundary(end) {
                end -= 1;
            }
            let (head, rest) = line.split_at(end);
            match parts.last_mut() {
                Some(part) if part.len() + head.len() < room => {
                    part.push('\n');
                    part.push_str(head);
                }
                _ => parts.push(head.to_owned()),
            }
            if rest.is_empty() {
                break;
            }
            line = rest;
        }
    }
    parts
}

fn sections(key: &str, intro: &str, text: &str) -> Vec<Instruction> {
    let mut parts = chunks(text, SECTION_BYTES).into_iter();
    let first = parts.next().unwrap_or_default();
    let joined = format!("{intro}\n\n{first}");
    let head = if joined.len() < SECTION_BYTES {
        vec![joined]
    } else {
        vec![intro.to_owned(), first]
    };
    head.into_iter()
        .chain(parts)
        .enumerate()
        .map(|(at, text)| Instruction {
            key: match at {
                0 => key.to_owned(),
                at => format!("{key}_{}", at + 1),
            },
            text,
        })
        .collect()
}

fn index_text(folder: &Folder) -> std::io::Result<String> {
    let index = folder.memory_text(MEMORY_INDEX)?;
    let index = index
        .trim_start_matches(super::memory::HEADER.trim_end())
        .trim();
    if index.is_empty() {
        return Ok("Nothing saved yet.".into());
    }
    if index.len() <= INDEX_BYTES {
        return Ok(index.to_owned());
    }
    let mut end = INDEX_BYTES;
    while !index.is_char_boundary(end) {
        end -= 1;
    }
    Ok(format!(
        "{}\n(cut here: the file is longer than what loads)",
        &index[..end]
    ))
}

const VOTES_SHOWN: u32 = 5;

fn raw_votes(store: &Store, project: &ThreadId) -> StoreResult<String> {
    let votes = store.raw_votes(project, VOTES_SHOWN)?;
    if votes.is_empty() {
        return Ok(String::new());
    }
    let lines: Vec<String> = votes
        .iter()
        .map(|(vote, title)| format!("- thumbs {vote}: {title}"))
        .collect();
    Ok(format!(
        "\n\nThe user's latest thumbs on posts, not yet turned into a line:\n{}",
        lines.join("\n")
    ))
}

fn files_text(folder: &Folder) -> std::io::Result<String> {
    let files: Vec<String> = folder
        .listing()?
        .into_iter()
        .filter(|file| !file.folder)
        .map(|file| format!("- {}", file.path))
        .collect();
    let more = files.len().saturating_sub(FILES_NAMED);
    let mut lines = vec![format!("Folder: {}", folder.files().display())];
    if files.is_empty() {
        lines.push("Nothing saved yet.".into());
    }
    lines.extend(files.into_iter().take(FILES_NAMED));
    if more > 0 {
        lines.push(format!("- and {more} more"));
    }
    Ok(lines.join("\n"))
}

pub(crate) fn rules(role: Role) -> Vec<(&'static str, String)> {
    match role {
        Role::Chat => Vec::new(),
        Role::ProjectLead => vec![
            ("s1code_project_lead", LEAD.into()),
            ("s1code_project_wakes", WAKES.into()),
            ("s1code_project_voice", VOICE.into()),
            (
                "s1code_project_places",
                format!("{PLACES_HEAD}\n{ACTIVITY}\n{PLACES}\n{LEAD_PLACES}"),
            ),
        ],
        Role::ProjectChat => vec![
            (TASK_KEY, TASK.into()),
            (
                "s1code_project_places",
                format!("{PLACES_HEAD}\n{ACTIVITY}\n{PLACES}"),
            ),
        ],
    }
}

fn task_rules(review: bool) -> Vec<(&'static str, String)> {
    vec![
        (TASK_KEY, if review { REVIEWER } else { WORKER }.into()),
        ("s1code_project_places", format!("{PLACES_HEAD}\n{PLACES}")),
    ]
}

pub(crate) fn context(
    store: &Store,
    home: &Path,
    thread: &ThreadSummary,
) -> StoreResult<Option<Context>> {
    let Some(root) = store.workstream_root(&thread.thread_id)? else {
        return Ok(None);
    };
    let (revision, goal) = goal_of(store, &root)?;
    let folder = Folder::of(home, &root);
    let read = |text: std::io::Result<String>| {
        text.unwrap_or_else(|error| {
            tracing::warn!(project = %root, %error, "a project file could not be read");
            "This part could not be read.".into()
        })
    };
    let role = if root == thread.thread_id {
        Role::ProjectLead
    } else {
        Role::ProjectChat
    };
    let has_brief = store.task_for_child(&thread.thread_id)?.is_some();
    let given = match store.run_of_chat(&thread.thread_id)? {
        Some(run) => task_rules(run.review),
        None => rules(role),
    };
    let mut instructions: Vec<_> = given
        .into_iter()
        .filter(|(key, _)| *key != TASK_KEY || has_brief)
        .map(|(key, text)| Instruction {
            key: key.into(),
            text,
        })
        .collect();
    if let Some(goal) = goal.filter(|_| root == thread.thread_id) {
        instructions.extend(sections("s1code_project_goal", GOAL, &goal));
    }
    let brief = read(folder.brief());
    if !brief.trim().is_empty() {
        instructions.extend(sections(
            "s1code_project_brief",
            "## Project instructions\n\nWritten for this Project by the user. Follow them.",
            &brief,
        ));
    }
    instructions.extend(sections(
        "s1code_project_memory",
        MEMORY,
        &format!("{}{}", read(index_text(&folder)), raw_votes(store, &root)?),
    ));
    instructions.extend(sections(
        "s1code_project_files",
        FILES,
        &read(files_text(&folder)),
    ));
    Ok(Some(Context {
        instructions,
        revision,
    }))
}

pub(crate) fn revision(store: &Store, thread: &ThreadId) -> StoreResult<Option<u64>> {
    store
        .workstream_root(thread)?
        .map(|root| store.workstream_revision(&root))
        .transpose()
}

fn goal_of(store: &Store, root: &ThreadId) -> StoreResult<(u64, Option<String>)> {
    let stream = store.thread(root)?.workstream;
    let stream = stream.ok_or(StoreError::NotFound("workstream"))?;
    Ok((stream.revision, stream.goal))
}

fn change_line(change: &ChangeRow) -> Option<String> {
    match change.kind {
        ChangeKind::Brief => Some("- The instructions changed. Read AGENTS.md again.".into()),
        ChangeKind::Memory if change.path == MEMORY_INDEX && !change.text.is_empty() => {
            Some(format!("- Memory: {}", change.text))
        }
        ChangeKind::Memory | ChangeKind::Tidied => {
            Some(format!("- memory/{} was edited.", change.path))
        }
        ChangeKind::Forgotten if change.path == MEMORY_ARCHIVE => None,
        ChangeKind::Forgotten => Some(format!("- No longer true: {}", change.text)),
        ChangeKind::Goal => None,
        ChangeKind::File => Some(format!("- New or changed file: files/{}", change.path)),
        ChangeKind::FileGone => Some(format!("- Removed file: files/{}", change.path)),
    }
}

pub(crate) fn changes(
    store: &Store,
    home: &Path,
    thread: &ThreadId,
    since: u64,
) -> StoreResult<Option<(u64, String)>> {
    let Some(root) = store.workstream_root(thread)? else {
        return Ok(None);
    };
    let (revision, changes) = store.changes_since(&root, thread, since)?;
    let mut lines: Vec<String> = Vec::new();
    let mut room = NOTE_BYTES;
    let mut left_out = 0;
    let goal = if root == *thread && changes.iter().any(|change| change.kind == ChangeKind::Goal) {
        Some(match goal_of(store, &root)?.1 {
            Some(goal) => format!("- The user's goal for this Project is now: {goal}"),
            None => "- The Project has no goal any more.".into(),
        })
    } else {
        None
    };
    for line in goal
        .into_iter()
        .chain(changes.iter().filter_map(change_line))
    {
        if lines.contains(&line) {
            continue;
        }
        if left_out == 0 && line.len() < room {
            room -= line.len() + 1;
            lines.push(line);
        } else {
            left_out += 1;
        }
    }
    if lines.is_empty() && left_out == 0 {
        return Ok(None);
    }
    if left_out > 0 {
        lines.push(format!("- and {left_out} more"));
    }
    Ok(Some((
        revision,
        format!(
            "Changed since your last turn, in {}:\n{}",
            Folder::of(home, &root).root().display(),
            lines.join("\n")
        ),
    )))
}

#[cfg(test)]
mod tests {
    use s1_protocol::workstream::folder::BRIEF_CHARS;

    use super::*;
    use crate::store::Writer;

    #[test]
    fn every_section_fits_a_codex_additional_context_entry() {
        for (key, text) in rules(Role::ProjectLead)
            .into_iter()
            .chain(rules(Role::ProjectChat))
            .chain(task_rules(false))
            .chain(task_rules(true))
        {
            assert!(text.len() < 4_000, "{key} {}", text.len());
        }
        let long = "x".repeat(60) + "\n";
        for (key, intro, text) in [
            ("memory", MEMORY, long.repeat(INDEX_BYTES / long.len())),
            ("files", FILES, long.repeat(FILES_NAMED * 4)),
            ("brief", "Rules", "规".repeat(BRIEF_CHARS)),
        ] {
            let sections = sections(key, intro, &text);
            for section in &sections {
                assert!(section.text.len() < 4_000, "{key} {}", section.text.len());
            }
            let kept: usize = sections
                .iter()
                .map(|section| section.text.matches(['x', '规']).count())
                .sum();
            assert!(kept >= text.matches(['x', '规']).count(), "{key}");
        }
    }

    #[test]
    fn long_text_is_cut_between_lines_first() {
        assert_eq!(chunks("aa\nbb\ncc", 6), ["aa\nbb", "cc"]);
        assert_eq!(chunks("aaaaaaaa", 5), ["aaaa", "aaaa"]);
        assert!(chunks("", 5).is_empty());
    }

    struct Led {
        store: Store,
        home: tempfile::TempDir,
        lead: ThreadSummary,
    }

    fn led() -> Led {
        let store = Store::open_in_memory().unwrap();
        let place = store.create_project("/tmp/repo", "repo", None, 1).unwrap();
        let lead = store
            .create_thread(crate::store::fixtures::new_thread(place.project_id), 1)
            .unwrap();
        crate::store::fixtures::make_project(&store, &lead.thread_id);
        Led {
            store,
            home: tempfile::tempdir().unwrap(),
            lead,
        }
    }

    impl Led {
        fn aims_for(&self, goal: &str) {
            let change = s1_protocol::workstream::WorkstreamChange::Goal(goal.into());
            self.store
                .change_workstream(&self.lead.thread_id, &change, Writer::USER)
                .unwrap();
        }

        fn news(&self, since: u64) -> String {
            changes(&self.store, self.home.path(), &self.lead.thread_id, since)
                .unwrap()
                .unwrap()
                .1
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_goal_saved_while_a_session_is_prepared_is_told_in_its_first_turn() {
        let led = led();
        led.aims_for("Start in one second");
        let folder = Folder::of(led.home.path(), &led.lead.thread_id);
        folder.prepare().unwrap();
        let brief = folder.root().join("AGENTS.md");
        let _ = std::fs::remove_file(&brief);
        let made = std::process::Command::new("mkfifo").arg(&brief).status();
        assert!(made.unwrap().success());
        let given = std::thread::scope(|scope| {
            let reads = scope.spawn(|| {
                let read = context(&led.store, led.home.path(), &led.lead);
                read.unwrap().unwrap()
            });
            let brief = std::fs::File::options().write(true).open(&brief).unwrap();
            led.aims_for("Start at once");
            drop(brief);
            reads.join().unwrap()
        });
        let goal = given
            .instructions
            .iter()
            .find(|part| part.key == "s1code_project_goal")
            .unwrap();
        assert!(goal.text.contains("Start in one second"), "{}", goal.text);
        assert!(led.news(given.revision).contains("is now: Start at once"));
    }

    #[test]
    fn a_goal_is_told_after_any_number_of_other_changes() {
        let led = led();
        led.aims_for("Start in one second");
        for at in 0..250 {
            let change = crate::store::NewChange {
                kind: ChangeKind::File,
                path: &format!("{at}.md"),
                text: "",
                before: None,
                after: None,
            };
            led.store
                .record_change(&led.lead.thread_id, &change, Writer::USER, at)
                .unwrap();
        }
        let told = led.news(0);
        assert!(told.contains("is now: Start in one second"), "{told}");
    }
}
