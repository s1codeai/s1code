use super::display::Sample;
use super::github::Action as GitHubAction;
use super::orchestration::Flow;
use super::sandbox::Op;
use super::*;
use crate::driver::BackgroundTask;
use crate::output::HeadTail;
use s1_protocol::ids::TaskId;
use s1_protocol::item::{DelegationStatus, QuestionOption};
use s1_protocol::task::BackgroundKind;
use serde_json::json;

use Step::*;

pub(super) const SERVER_COMMAND: &str = "npm run dev";
const LOGIN_COMMAND: &str = "gh auth login --web";
const LOGIN_PROMPT: &str = "! First copy your one-time code: 4F2A-9C1D\nOpen this URL to continue in your web browser: https://github.com/login/device\n";
const PARSER_BEFORE: &str = "pub fn parse_line(line: &str) -> Option<(&str, &str)> {\n    let (k, v) = line.split_once('=')?;\n    Some((k, v))\n}\n";
const PARSER_AFTER: &str = "pub fn parse_line(line: &str) -> Option<(&str, &str)> {\n    let (k, v) = line.split_once('=')?;\n    Some((k.trim(), v.trim()))\n}\n";
const TEST_OUTPUT: &str = "running 3 tests\ntest parses_plain_pair ... ok\ntest trims_key_and_value ... ok\ntest rejects_missing_equals ... ok\n\ntest result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out\n";

const NOTES: [(&str, &str, &str); 3] = [
    (
        "ls src/startup",
        "cold.rs\nwarm.rs",
        "Both paths load the same files.",
    ),
    (
        "cargo bench startup",
        "cold  1120 ms\nwarm   410 ms",
        "The cold one reads the index twice.",
    ),
    (
        "git log --oneline -3 src/startup",
        "a1b2c3d Load the index early",
        "That came in with the last change.",
    ),
];

const PARSER_PLAN: [&str; 3] = ["Read the parser", "Fix parse_line", "Run the tests"];
const REVIEWED: &str = "Reviewed all three cases.";

#[derive(Clone, Copy)]
enum Step {
    Development(development::Session),
    Display(Sample),
    SidebarDevelopment,
    SidebarReview,
    ShowProfile,
    Catalog,
    Sandbox(Op),
    GitHub(GitHubAction),
    Orchestration(Flow),
    NativeSubagent,
    Parser,
    Markdown,
    Tools,
    Approvals,
    Ask,
    AskByMessage,
    Choose,
    Plan,
    Workflow,
    Stream,
    Background,
    BackgroundServer,
    BackgroundSubagent,
    BackgroundLogin,
    Stress,
    Notes,
    Steer,
    Withdraw,
    Reset,
    Exit,
    Finish(StopReason),
    Fail(SystemCode, &'static str),
    RefuseCloud(&'static str),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Variant {
    Compact,
    Reset,
    Demo,
    Rejected,
    Alpha,
    Beta,
    Question,
    Approval,
    Nested,
    Relay,
    Cloud,
    CloudFiles,
    Report,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Gating {
    Direct,
    Approved,
}

pub(super) struct Scenario {
    pub(super) name: &'static str,
    summary: &'static str,
    steps: &'static [Step],
}

impl Scenario {
    fn group(&self) -> usize {
        match self.steps {
            [Sandbox(_) | GitHub(_)] => 1,
            [Orchestration(_)] => 2,
            [Exit | Reset | Withdraw | Finish(_) | Fail(_, _) | RefuseCloud(_)] => 3,
            _ => 0,
        }
    }

    pub(super) fn refuses_cloud(&self) -> bool {
        matches!(self.steps, [RefuseCloud(_)])
    }

    pub(super) fn proposes_plan(&self) -> bool {
        matches!(self.steps, [Plan])
    }
}

const fn scenario(name: &'static str, summary: &'static str, steps: &'static [Step]) -> Scenario {
    Scenario {
        name,
        summary,
        steps,
    }
}

macro_rules! trace {
    ($name:literal, $summary:literal, $file:literal) => {
        scenario(
            $name,
            $summary,
            &[Development(development::Session(include_str!(concat!(
                "development/",
                $file,
                ".trace"
            ))))],
        )
    };
}

pub(super) const SCENARIOS: &[Scenario] = &[
    trace!(
        "import-stream",
        "Build a streaming inventory importer", "import-stream"
    ),
    trace!(
        "parser-guardrails",
        "Reproduce and fix invalid inventory keys", "parser-guardrails"
    ),
    trace!(
        "report-polish",
        "Polish and verify the HTML diagnostics report", "report-polish"
    ),
    trace!(
        "diagnostic-refactor",
        "Review and simplify diagnostic boundaries", "diagnostic-refactor"
    ),
    trace!(
        "compatibility-spike",
        "Compare fixture behavior across Rust and Node", "compatibility-spike"
    ),
    trace!(
        "grove-review-import",
        "Review import fixtures and ownership", "review-import"
    ),
    trace!(
        "grove-review-report",
        "Review report markup and escaping", "review-report"
    ),
    trace!(
        "grove-review-profiles",
        "Review profile compatibility", "review-profiles"
    ),
    scenario(
        "sidebar-development",
        "Reproduce and repair overlapping sidebar menus",
        &[SidebarDevelopment],
    ),
    scenario(
        "sidebar-review",
        "Check the sidebar layout after a menu interaction",
        &[SidebarReview],
    ),
    scenario(
        "tools-rich",
        "Inspect rich tool results and failed commands",
        &[Display(Sample::ToolsRich)],
    ),
    scenario(
        "tool-calls",
        "Search tools and call MCP servers with every kind of result",
        &[Display(Sample::ToolCalls)],
    ),
    scenario(
        "subtask-results",
        "Receive one finished and one failed subtask",
        &[Display(Sample::SubtaskResults)],
    ),
    scenario(
        "browser",
        "Open a loopback site from a message or the local browser",
        &[Display(Sample::Browser)],
    ),
    scenario(
        "render",
        "Inspect fenced HTML and Mermaid as untrusted content",
        &[Display(Sample::Render)],
    ),
    scenario(
        "context",
        "Grow the context token count",
        &[Display(Sample::Context)],
    ),
    scenario(
        "attach",
        "Echo received attachments and file mentions",
        &[Display(Sample::Attach)],
    ),
    scenario(
        "cloud-files",
        "Return a report, a page and a screenshot from a cloud machine",
        &[Display(Sample::CloudFiles)],
    ),
    scenario(
        "cloud-refused",
        "Fail before a cloud agent starts",
        &[RefuseCloud(
            "branch \"feature/panel\" is not on origin; push it first or pass --push",
        )],
    ),
    scenario("profile", "Show active capabilities", &[ShowProfile]),
    scenario("help", "List fake agent scenarios", &[Catalog]),
    scenario(
        "edit",
        "Edit files in the marked Git sandbox",
        &[Sandbox(Op::Edit)],
    ),
    scenario(
        "checkpoint",
        "Change sandbox files differently on each turn",
        &[Sandbox(Op::Checkpoint)],
    ),
    scenario("commit", "Commit the sandbox edits", &[Sandbox(Op::Commit)]),
    scenario("push", "Push to the sandbox origin", &[Sandbox(Op::Push)]),
    scenario(
        "git-switch",
        "Switch the sandbox between main and alternate",
        &[Sandbox(Op::Switch)],
    ),
    scenario(
        "git-remote-advance",
        "Push a commit to the sandbox origin from another clone",
        &[Sandbox(Op::RemoteAdvance)],
    ),
    scenario(
        "git-init-plain",
        "Create a folder without Git beside the sandbox",
        &[Sandbox(Op::InitPlain)],
    ),
    scenario(
        "pr-open",
        "Open a pull request in the GitHub fixture",
        &[GitHub(GitHubAction::Open)],
    ),
    scenario(
        "pr-failed",
        "Fail the GitHub fixture build check",
        &[GitHub(GitHubAction::CiFail)],
    ),
    scenario(
        "pr-merged",
        "Merge the GitHub fixture pull request",
        &[GitHub(GitHubAction::Merge)],
    ),
    scenario(
        "git-fetch-auth-failure",
        "Toggle an authentication failure for background fetches in the marked sandbox",
        &[Sandbox(Op::FetchAuthFailure)],
    ),
    scenario(
        "delegate",
        "Run two real delegated tasks",
        &[Orchestration(Flow::Delegate)],
    ),
    scenario(
        "worktree",
        "Edit two managed sandbox worktrees",
        &[Orchestration(Flow::Worktree)],
    ),
    scenario(
        "inbox",
        "Open three pending requests across threads",
        &[Orchestration(Flow::Inbox)],
    ),
    scenario(
        "move-thread",
        "Ask to continue on another machine",
        &[Orchestration(Flow::MoveThread)],
    ),
    scenario(
        "link-machine",
        "Ask the user to link another machine",
        &[Orchestration(Flow::MachineLink)],
    ),
    scenario(
        "secret",
        "Show a message mid-turn and ask for a staging login",
        &[Orchestration(Flow::Secret)],
    ),
    scenario(
        "project",
        "Keep a memory, save a report and send out chats that build on each other",
        &[Orchestration(Flow::Project)],
    ),
    scenario(
        "tasks",
        "Put seven tasks on a project's list, do them and check them",
        &[Orchestration(Flow::Tasks)],
    ),
    scenario(
        "opening",
        "Open a new project with a question and take the answer as its goal",
        &[Orchestration(Flow::Opening)],
    ),
    scenario(
        "posts",
        "Post every entry of a JSON list, each with the arguments of a post",
        &[Orchestration(Flow::Posts)],
    ),
    scenario(
        "cards",
        "Save a page, replace it and add two pictures and a note",
        &[Orchestration(Flow::Cards)],
    ),
    scenario(
        "subagent",
        "Run a native subagent with its own chat",
        &[NativeSubagent],
    ),
    scenario("parser", "Repair and test the parser", &[Parser]),
    scenario(
        "markdown",
        "Stream rich Markdown, diagrams and HTML",
        &[Markdown],
    ),
    scenario(
        "tools",
        "Inspect file operations, fetch, MCP and delegation",
        &[Tools],
    ),
    scenario(
        "steer",
        "Wait for a follow-up prompt or an interrupt",
        &[Steer],
    ),
    scenario(
        "remote",
        "Recover an approval and a delegated task across a link cut",
        &[Orchestration(Flow::Remote), Approvals],
    ),
    scenario(
        "relay",
        "Exercise approvals and a delegated task on a Connect session",
        &[Orchestration(Flow::Remote), Approvals],
    ),
    scenario("approvals", "Respond to each tool action", &[Approvals]),
    scenario(
        "question",
        "Answer a question or send a steer while waiting",
        &[Ask],
    ),
    scenario(
        "question-message",
        "Answer a question that waits past the end of its turn",
        &[AskByMessage],
    ),
    scenario(
        "choice",
        "Stop at one question with ready answers, then go on",
        &[Choose],
    ),
    scenario(
        "plan",
        "Revise a plan and propose its implementation",
        &[Plan],
    ),
    scenario(
        "workflow",
        "Follow an issue through worktree, PR review, CI and conflict resolution",
        &[Workflow],
    ),
    scenario(
        "stream",
        "Watch a long command stream and truncate its output",
        &[Stream],
    ),
    scenario(
        "background",
        "Leave a CI monitor and a dev server running after the turn",
        &[Background],
    ),
    scenario(
        "background-server",
        "Leave only a dev server running after the turn",
        &[BackgroundServer],
    ),
    scenario(
        "background-subagent",
        "Leave a native subagent reviewing in the background",
        &[BackgroundSubagent],
    ),
    scenario(
        "background-login",
        "Wait on a GitHub sign-in only the user can finish",
        &[BackgroundLogin],
    ),
    scenario(
        "stress",
        "Scroll through 120 steps near the context limit",
        &[Stress],
    ),
    scenario(
        "notes",
        "Say short notes between commands, wait for an approval and end with the answer",
        &[Notes],
    ),
    scenario(
        "withdraw",
        "Watch pending approval and question withdrawals",
        &[Withdraw],
    ),
    scenario("reset", "Display a failed resume context reset", &[Reset]),
    scenario("exit", "Simulate a driver exiting mid-turn", &[Exit]),
    scenario(
        "error",
        "Fail after partial output",
        &[Fail(
            SystemCode::AgentError,
            "Connection closed mid-response",
        )],
    ),
    scenario(
        "auth",
        "Require authentication",
        &[Fail(SystemCode::AgentAuthRequired, "Sign in to continue")],
    ),
    scenario(
        "rate-limit",
        "Report a provider rate limit",
        &[Fail(
            SystemCode::AgentError,
            "Rate limited (429). Retry in 60 seconds.",
        )],
    ),
    scenario(
        "max-tokens",
        "Reach the token limit",
        &[Finish(StopReason::MaxTokens)],
    ),
    scenario(
        "max-requests",
        "Reach the request limit",
        &[Finish(StopReason::MaxTurnRequests)],
    ),
    scenario(
        "refusal",
        "End with a refusal",
        &[Finish(StopReason::Refusal)],
    ),
    scenario(
        "tour",
        "Walk through formatting, tools, planning, questions and a pull request",
        &[Markdown, Tools, Plan, Ask, Workflow],
    ),
];

pub(super) const VARIANTS: &[(&str, &str, Variant)] = &[
    ("context-compact", "context", Variant::Compact),
    ("context-reset", "context", Variant::Reset),
    ("steer-compact", "steer", Variant::Compact),
    ("attach-demo", "attach", Variant::Demo),
    ("push-rejected", "push", Variant::Rejected),
    ("edit-alpha", "edit", Variant::Alpha),
    ("edit-beta", "edit", Variant::Beta),
    ("inbox-question", "inbox", Variant::Question),
    ("inbox-approval", "inbox", Variant::Approval),
    ("delegate-nested", "delegate", Variant::Nested),
    ("delegate-relay", "delegate", Variant::Relay),
    ("delegate-cloud", "delegate", Variant::Cloud),
    ("delegate-cloud-files", "delegate", Variant::CloudFiles),
    ("project-report", "project", Variant::Report),
];

pub(super) fn select(model: &str) -> Option<(&'static Scenario, Option<Variant>)> {
    let (name, variant) = VARIANTS
        .iter()
        .find(|(id, _, _)| *id == model)
        .map_or((model, None), |(_, base, variant)| (*base, Some(*variant)));
    SCENARIOS
        .iter()
        .find(|scene| scene.name == name)
        .map(|scene| (scene, variant))
}

fn catalog() -> String {
    let mut catalog = String::new();
    for (group, heading) in [
        "Presentation",
        "Marked Git sandbox required",
        "Daemon MCP required",
        "Turn lifecycle",
    ]
    .iter()
    .enumerate()
    {
        catalog.push_str(&format!("\n## {heading}\n"));
        for scene in SCENARIOS.iter().filter(|s| s.group() == group) {
            catalog.push_str(&format!("- `{}` — {}", scene.name, scene.summary));
            for (id, _, _) in VARIANTS.iter().filter(|(_, base, _)| *base == scene.name) {
                catalog.push_str(&format!(" · `{id}`"));
            }
            catalog.push('\n');
        }
    }
    catalog
}

fn parser_questions() -> Vec<Question> {
    vec![
        Question {
            id: "cases".into(),
            header: "Cases".into(),
            question: "Which parser cases should we investigate?".into(),
            options: [
                ("Unicode", "Non-ASCII fields"),
                ("Whitespace", "Padded fields"),
            ]
            .map(|(label, description)| QuestionOption {
                label: label.into(),
                description: description.into(),
            })
            .to_vec(),
            multi_select: true,
        },
        Question {
            id: "notes".into(),
            header: "Notes".into(),
            question: "What else should the tests cover?".into(),
            options: vec![],
            multi_select: false,
        },
    ]
}

const MARKDOWN: &str = r#"# Parser review

The parser accepts a **key** and a *value* separated by `=`.

## Verification

- Preserve Unicode.
- Trim whitespace on both sides.
- Reject lines without a separator.

| Input | Key | Value |
| --- | --- | --- |
| x = y | x | y |

```rust
let pair = parse_line(" x = y ")?;
```

```python
key, value = (part.strip() for part in line.split("=", 1))
```

```mermaid
flowchart LR
    Input --> Split --> Trim
```

```html
<article><h1>Parser report</h1><p>Three checks passed.</p></article>
```

### Syntax

1. Ordered item with `inline code` and a [link](https://example.org/parser).
2. Nested items:
   - Child bullet
     - Grandchild bullet
3. Third item.

- [x] Parse pairs
- [ ] Report duplicate keys

> Diagnostics keep the original line number.

> [!NOTE]
> Blank lines are skipped.

> [!WARNING]
> Duplicate keys overwrite earlier values.

The scan is $O(n \log n)$ in the worst case:

$$
\sum_{i=1}^{n} \frac{1}{i^2} \le \frac{\pi^2}{6}
$$

Press <kbd>Ctrl</kbd> <kbd>K</kbd> to search. Water is H<sub>2</sub>O, ~~removed~~ and <mark>highlighted</mark>.

| Stage | Input | Output | Cost |
| :--- | :--- | :--- | ---: |
| Split | `x = y` | `["x", "y"]` | 12 ns |
| Trim | `[" x ", " y "]` | `["x", "y"]` | 8 ns |

```rust
pub fn parse_line(line: &str) -> Result<(String, String), ParseError> {
    let (key, value) = line.split_once('=').ok_or(ParseError::MissingSeparator { line: line.to_owned() })?;
    Ok((key.trim().to_owned(), value.trim().to_owned()))
}
```

<details>
<summary>Raw trace</summary>

Line 3 has no separator.

</details>

---

The parser reads each byte once[^1].

[^1]: Measured on the bundled fixtures.

"#;

impl Turn<'_> {
    pub(super) async fn play(&mut self, scenario: &Scenario) -> Result<(), Stop> {
        for step in scenario.steps {
            self.step(*step).await?;
        }
        Ok(())
    }

    async fn step(&mut self, step: Step) -> Result<(), Stop> {
        match step {
            Development(session) => self.development(session).await,
            Display(sample) => self.display(sample).await,
            SidebarReview => self.sidebar_review().await,
            SidebarDevelopment => self.sidebar_development().await,
            ShowProfile => {
                let data =
                    json!({ "profile": self.profile.id(), "capabilities": self.capabilities });
                self.message(&data.to_string()).await
            }
            Steer if !self.capabilities.steer => self.message("Steering is unavailable.").await,
            Plan if !self.capabilities.plan => self.message("Plan mode is unavailable.").await,
            Ask | AskByMessage if !self.capabilities.questions => {
                self.message("Questions are unavailable.").await
            }
            Catalog => self.message(&catalog()).await,
            Sandbox(op) => self.sandbox(op).await,
            GitHub(action) => self.github(action, true).await,
            Orchestration(flow) => self.orchestration(flow).await,
            NativeSubagent => self.native_subagent().await,
            Parser => self.repair_parser().await,
            Markdown => {
                let key = self.key("markdown");
                let filler = "Each record retains its original source location so diagnostics can point to the input line. ".repeat(80);
                self.text(&key, DeltaChannel::Message, &[MARKDOWN, &filler])
                    .await
            }
            Ask => self.questions(parser_questions()).await,
            AskByMessage => self.ask_by_message().await,
            Choose => self.choose().await,
            Steer => self.await_steer().await,
            Tools => self.tools(Gating::Direct, REVIEWED).await,
            Approvals => self.tools(Gating::Approved, REVIEWED).await,
            Plan => self.revised_plan().await,
            Workflow => self.workflow().await,
            Stream => self.stream().await,
            Background => self.background().await,
            BackgroundServer => self.background_server().await,
            BackgroundSubagent => self.background_subagent().await,
            BackgroundLogin => self.background_login().await,
            Stress => self.stress().await,
            Notes => self.notes().await,
            Withdraw => self.withdraw().await,
            Reset => {
                self.emit(DriverEvent::ResumeFailed {
                    detail: "Simulated stale session".into(),
                });
                Ok(())
            }
            Exit => {
                self.message("Starting the driver process check.").await?;
                Err(Stop::Exit)
            }
            Finish(reason) => {
                self.message(reason.as_str()).await?;
                Err(Stop::End(reason))
            }
            Fail(code, detail) => {
                self.message("Starting the next request.").await?;
                Err(Stop::Failure(code, detail))
            }
            RefuseCloud(detail) => Err(Stop::Failure(SystemCode::CloudAgentNotStarted, detail)),
        }
    }

    pub(super) async fn repair_parser(&mut self) -> Result<(), Stop> {
        let n = self.n;
        self.inspect_parser(n).await?;
        self.fix_parser(n).await?;
        self.test_parser(n).await
    }

    async fn inspect_parser(&mut self, n: u32) -> Result<(), Stop> {
        self.text(
            &format!("think-{n}"),
            DeltaChannel::Thought,
            &["Let me look at ", "the parser and its tests first."],
        )
        .await?;
        self.progress(&PARSER_PLAN, 0);
        let read = ItemBody::ReadSearch {
            viewed_image_path: None,
            action: ActionCode::Read,
            target: self.path("src/parser.rs"),
            locations: vec![Location {
                path: self.path("src/parser.rs"),
                line: None,
            }],
            lines: Some(4),
            matches: None,
            files: None,
            preview: Some(PARSER_BEFORE.into()),
        };
        self.run_tool(&format!("read-{n}"), read, self.pace).await?;
        let search = ItemBody::ReadSearch {
            viewed_image_path: None,
            action: ActionCode::Search,
            target: "parse_line".into(),
            locations: vec![
                Location {
                    path: self.path("src/parser.rs"),
                    line: Some(1),
                },
                Location {
                    path: self.path("tests/parser.rs"),
                    line: Some(4),
                },
            ],
            lines: None,
            matches: Some(2),
            files: Some(2),
            preview: Some("src/parser.rs:1\ntests/parser.rs:4".into()),
        };
        self.run_tool(&format!("search-{n}"), search, self.pace)
            .await
    }

    async fn fix_parser(&mut self, n: u32) -> Result<(), Stop> {
        self.progress(&PARSER_PLAN, 1);
        self.text(
            &format!("explain-{n}"),
            DeltaChannel::Message,
            &[
                "The test expects ",
                "keys and values to be trimmed, ",
                "but `parse_line` returns them raw. ",
            ],
        )
        .await?;
        let edit = self.edit(
            ActionCode::Edit,
            "src/parser.rs",
            None,
            PARSER_BEFORE,
            PARSER_AFTER,
        );
        self.run_tool(&format!("edit-{n}"), edit, self.pace).await
    }

    async fn test_parser(&mut self, n: u32) -> Result<(), Stop> {
        self.progress(&PARSER_PLAN, 2);
        let exec_key = format!("exec-{n}");
        let pending = self.exec("cargo test", None, CommandOutput::default());
        let approved = self
            .gate(
                &exec_key,
                ActionCode::Execute,
                "cargo test",
                pending,
                Consent::ByPolicy,
            )
            .await?;
        if !approved {
            return self
                .text(
                    &format!("final-{n}"),
                    DeltaChannel::Message,
                    &["I left the tests unrun because the command was denied."],
                )
                .await;
        }
        self.tool_progress(
            &exec_key,
            self.exec("cargo test", None, from_text("running 3 tests\n")),
        );
        self.pause().await?;
        self.tool(
            &exec_key,
            ItemStatus::Completed,
            self.exec("cargo test", Some((0, 840)), from_text(TEST_OUTPUT)),
        );
        self.progress(&PARSER_PLAN, 3);
        self.text(
            &format!("final-{n}"),
            DeltaChannel::Message,
            &[
                "Fixed. `parse_line` now trims ",
                "both sides of the `=`, and all ",
                "3 parser tests pass.\n\n",
                "- `src/parser.rs`: trim key and value\n",
            ],
        )
        .await
    }

    pub(super) async fn revised_plan(&mut self) -> Result<(), Stop> {
        self.progress(&PARSER_PLAN, 0);
        self.pause().await?;
        let tasks = [
            "Read the parser",
            "Add a whitespace regression test",
            "Trim both fields",
        ];
        for completed in 1..=tasks.len() {
            self.progress(&tasks, completed);
            self.pause().await?;
        }
        let key = self.key("proposal");
        self.tool(&key, ItemStatus::Completed, ItemBody::ProposedPlan { text: "## Parser update\n1. Add a whitespace regression test.\n2. Trim both fields.\n3. Run the parser suite.".into() });
        Ok(())
    }

    async fn ask_by_message(&mut self) -> Result<(), Stop> {
        const QUESTION: &str = "Which color should the chart use?";
        if let Some(answer) = self.prompt.strip_prefix(QUESTION) {
            return self.message(&format!("Answer: {}", answer.trim())).await;
        }
        let key = self.key("question");
        self.emit(DriverEvent::MessageQuestion {
            key,
            questions: vec![Question {
                id: "0".into(),
                header: "Question 1".into(),
                question: QUESTION.into(),
                options: ["Red", "Blue"]
                    .map(|label| QuestionOption {
                        label: label.into(),
                        description: label.into(),
                    })
                    .to_vec(),
                multi_select: false,
            }],
        });
        self.message("I will wait for your answer.").await
    }

    async fn await_steer(&mut self) -> Result<(), Stop> {
        let compacts = self.variant == Some(Variant::Compact);
        let cwd = self.cwd.display().to_string();
        if compacts {
            self.command(&cwd, "cargo test", TEST_OUTPUT, 0).await?;
            self.compact().await?;
            self.command(&cwd, "cargo clippy", "", 0).await?;
        }
        let key = self.key("steer");
        self.emit(DriverEvent::TextDone {
            key,
            channel: DeltaChannel::Message,
            text: Some("Send a follow-up prompt to steer this turn.".into()),
        });
        loop {
            match self.command_input().await {
                Some(DriverCommand::Prompt(prompt)) => {
                    if compacts {
                        self.command(&cwd, "cargo fmt --check", "", 0).await?;
                    }
                    return self
                        .message(&format!("Following the updated request: {}", prompt.text))
                        .await;
                }
                Some(DriverCommand::Interrupt) => return Err(Stop::Interrupted),
                None | Some(DriverCommand::Shutdown) => return Err(Stop::Shutdown),
                _ => {}
            }
        }
    }

    async fn notes(&mut self) -> Result<(), Stop> {
        let cwd = self.cwd.display().to_string();
        self.message("I will compare the two ways the app starts.")
            .await?;
        for (command, output, note) in NOTES {
            self.command(&cwd, command, output, 0).await?;
            self.message(note).await?;
        }
        let check = "cargo bench startup --save-baseline main";
        let key = self.key("command");
        let body = |done| self.exec(check, done, CommandOutput::default());
        let (pending, finished) = (body(None), body(Some((0, 640))));
        if self
            .gate(&key, ActionCode::Execute, check, pending, Consent::Always)
            .await?
        {
            self.tool(&key, ItemStatus::Completed, finished);
        }
        self.message("The cold start takes 1,120 ms because it reads the index twice.")
            .await
    }

    async fn choose(&mut self) -> Result<(), Stop> {
        let cwd = self.cwd.display().to_string();
        self.message("Both fixes for the slow start work, at a different cost.")
            .await?;
        self.questions(vec![Question {
            id: "fix".into(),
            header: "Fix".into(),
            question: "Which fix should go in?".into(),
            options: [
                (
                    "Read the index once",
                    "Starts 480 ms sooner, 6 MB more memory",
                ),
                ("Read it later", "The first search takes 300 ms longer"),
            ]
            .map(|(label, description)| QuestionOption {
                label: label.into(),
                description: description.into(),
            })
            .to_vec(),
            multi_select: false,
        }])
        .await?;
        for (command, output, _) in NOTES {
            self.command(&cwd, command, output, 0).await?;
        }
        self.message("The fix is in: the app opens in 640 ms instead of 1,120 ms.")
            .await
    }

    async fn stress(&mut self) -> Result<(), Stop> {
        for index in 1..=120 {
            self.command(
                &self.cwd.display().to_string(),
                &format!("cargo test case_{index}"),
                &format!("test case_{index} ... ok"),
                0,
            )
            .await?;
        }
        self.context = FAKE_CONTEXT_WINDOW - 512;
        Ok(())
    }

    async fn sidebar_review(&mut self) -> Result<(), Stop> {
        let cwd = self.cwd.display().to_string();
        self.command(
            &cwd,
            "./scripts/shots.sh walk",
            "Verified hover, right-click, archive and drawer at desktop and narrow widths.",
            0,
        )
        .await?;
        self.message("Layout checks passed in English and Chinese, including dark mode.")
            .await
    }

    pub(super) fn edit(
        &self,
        action: ActionCode,
        path: &str,
        new_path: Option<&str>,
        before: &str,
        after: &str,
    ) -> ItemBody {
        let diff = line_diff(before, after);
        ItemBody::EditDiff {
            action,
            path: self.path(path),
            new_path: new_path.map(|p| self.path(p)),
            added: diff.added,
            removed: diff.removed,
            hunks: diff.hunks,
        }
    }

    fn sample_body(&mut self, action: ActionCode) -> ItemBody {
        use ActionCode::*;
        let path = "src/sample.rs";
        match action {
            Read | Search | List => ItemBody::ReadSearch {
                viewed_image_path: None,
                action,
                target: match action {
                    Search => "parse_line".into(),
                    List => self.path("src"),
                    _ => self.path("src/parser.rs"),
                },
                locations: vec![Location {
                    path: self.path("src/parser.rs"),
                    line: Some(1),
                }],
                lines: (action == Read).then_some(4),
                matches: (action == Search).then_some(1),
                files: Some(1),
                preview: Some(
                    if action == List {
                        "parser.rs"
                    } else {
                        PARSER_BEFORE
                    }
                    .into(),
                ),
            },
            Create => self.edit(action, path, None, "", PARSER_BEFORE),
            Edit => self.edit(action, path, None, PARSER_BEFORE, PARSER_AFTER),
            Move => self.edit(
                action,
                path,
                Some("src/example.rs"),
                PARSER_AFTER,
                PARSER_AFTER,
            ),
            Delete => self.edit(action, "src/example.rs", None, PARSER_AFTER, ""),
            Execute => self.exec("cargo test", None, CommandOutput::default()),
            Fetch => ItemBody::generic(
                action,
                "web_fetch",
                Some("https://example.org/parser".into()),
                None,
            ),
            Call => ItemBody::generic(action, "mcp__docs__lookup", Some("parser".into()), None),
            Delegate => ItemBody::Delegation {
                task_id: TaskId::from_raw(self.key("task")),
                child_thread_id: None,
                child_environment_id: None,
                agent_id: "fake".into(),
                task: "Review parser cases".into(),
                task_status: DelegationStatus::Running,
                conclusion: None,
            },
        }
    }

    fn settled(&self, body: ItemBody, review: &str) -> ItemBody {
        match body {
            ItemBody::Delegation {
                task_id,
                child_thread_id,
                child_environment_id,
                agent_id,
                task,
                ..
            } => ItemBody::Delegation {
                task_id,
                child_thread_id,
                child_environment_id,
                agent_id,
                task,
                task_status: DelegationStatus::Completed,
                conclusion: Some(review.into()),
            },
            ItemBody::Generic {
                viewed_image_path,
                action,
                tool,
                server,
                target,
                input,
                ..
            } => ItemBody::Generic {
                viewed_image_path,
                action,
                tool,
                server,
                target,
                input,
                result: Some(json!({"title":"Parser reference", "examples":3})),
            },
            ItemBody::ExecCommand { .. } => {
                self.exec("cargo test", Some((0, 840)), from_text(TEST_OUTPUT))
            }
            other => other,
        }
    }

    pub(super) async fn tools(&mut self, gating: Gating, review: &str) -> Result<(), Stop> {
        use ActionCode::*;
        for action in [
            Read, Search, List, Create, Edit, Move, Delete, Execute, Fetch, Call, Delegate,
        ] {
            let body = self.sample_body(action);
            let key = self.key(action.as_str());
            if gating == Gating::Approved {
                let title = if action == Execute {
                    "cargo test"
                } else {
                    action.as_str()
                };
                let approved = self
                    .gate(&key, action, title, body.clone(), Consent::Always)
                    .await?;
                if !approved {
                    continue;
                }
            }
            self.tool(&key, ItemStatus::Running, body.clone());
            self.pause().await?;
            let done = self.settled(body, review);
            self.tool(&key, ItemStatus::Completed, done);
        }
        Ok(())
    }

    pub(super) async fn command(
        &mut self,
        cwd: &str,
        command: &str,
        output: &str,
        code: i32,
    ) -> Result<(), Stop> {
        let key = self.key("command");
        self.tool(
            &key,
            ItemStatus::Running,
            exec_body(cwd, command, None, CommandOutput::default()),
        );
        self.pause().await?;
        let status = if code == 0 {
            ItemStatus::Completed
        } else {
            ItemStatus::Failed
        };
        self.tool(
            &key,
            status,
            exec_body(cwd, command, Some((code, 640)), from_text(output)),
        );
        Ok(())
    }

    async fn native_subagent(&mut self) -> Result<(), Stop> {
        const SUMMARY: &str = "The parser change is correct and all 12 parser tests pass.";
        let key = self.key("subagent");
        let row = |result: Option<&str>| {
            ItemBody::generic(
                ActionCode::Delegate,
                "subAgent",
                Some("Parser reviewer".into()),
                result.map(|text| serde_json::json!(text)),
            )
        };
        self.tool(&key, ItemStatus::Running, row(None));
        for update in [
            crate::SubagentUpdate::Started {
                title: Some("Parser reviewer".into()),
                model: None,
            },
            crate::SubagentUpdate::Prompt("Review the parser change and run its tests.".into()),
        ] {
            self.emit(DriverEvent::Subagent {
                key: key.clone(),
                update,
            });
        }
        self.subagent = Some(key.clone());
        let child = self.native_child(SUMMARY).await;
        self.subagent = None;
        let stop = match &child {
            Ok(()) => StopReason::EndTurn,
            Err(_) => StopReason::Cancelled,
        };
        self.emit(DriverEvent::subagent(
            &key,
            DriverEvent::TurnEnded {
                stop,
                failure: None,
                usage: Usage::default(),
            },
        ));
        child?;
        self.tool(&key, ItemStatus::Completed, row(Some(SUMMARY)));
        self.message("The parser reviewer approved the change.")
            .await
    }

    async fn native_child(&mut self, summary: &str) -> Result<(), Stop> {
        const COMMAND: &str = "cargo test parser";
        let key = self.key("message");
        self.text(
            &key,
            DeltaChannel::Message,
            &["Reading ", "the parser ", "change."],
        )
        .await?;
        let command = self.key("command");
        let pending = self.exec(COMMAND, None, CommandOutput::default());
        let approved = self
            .gate(
                &command,
                ActionCode::Execute,
                COMMAND,
                pending.clone(),
                Consent::ByPolicy,
            )
            .await?;
        if approved {
            self.tool(&command, ItemStatus::Running, pending);
            self.pause().await?;
            let output = from_text("test result: ok. 12 passed; 0 failed");
            self.tool(
                &command,
                ItemStatus::Completed,
                self.exec(COMMAND, Some((0, 640)), output),
            );
        }
        self.message(summary).await
    }

    fn dev_server(&mut self) -> BackgroundTask {
        let key = self.key("server");
        self.emit(DriverEvent::tool(
            &key,
            ItemStatus::Running,
            self.exec(SERVER_COMMAND, None, CommandOutput::default()),
        ));
        self.background_command = Some(key.clone());
        BackgroundTask {
            tool_key: Some(key.clone()),
            task_id: key,
            kind: BackgroundKind::Command,
            description: None,
            command: Some(SERVER_COMMAND.into()),
            auto_awaited: false,
            scheduled_at: None,
        }
    }

    async fn background(&mut self) -> Result<(), Stop> {
        let monitor = self.key("monitor");
        let server = self.dev_server();
        self.emit(DriverEvent::BackgroundTasks(vec![
            BackgroundTask {
                task_id: monitor,
                tool_key: None,
                kind: BackgroundKind::Monitor,
                description: Some("Watch CI for pull request #105".into()),
                command: Some("gh pr checks 105 --watch".into()),
                auto_awaited: true,
                scheduled_at: None,
            },
            server,
        ]));
        self.message("CI is running, so I'm watching the checks and will report back when they finish. The dev server stays up at http://localhost:5173.").await
    }

    async fn background_server(&mut self) -> Result<(), Stop> {
        let server = self.dev_server();
        self.emit(DriverEvent::BackgroundTasks(vec![server]));
        self.message("The dev server is up at http://localhost:5173.")
            .await
    }

    async fn background_subagent(&mut self) -> Result<(), Stop> {
        let key = self.key("subagent");
        let row = |result: Option<&str>| {
            ItemBody::generic(
                ActionCode::Delegate,
                "subAgent",
                Some("Parser reviewer".into()),
                result.map(|text| serde_json::json!(text)),
            )
        };
        self.tool(&key, ItemStatus::Running, row(None));
        for update in [
            crate::SubagentUpdate::Started {
                title: Some("Parser reviewer".into()),
                model: None,
            },
            crate::SubagentUpdate::Prompt("Review the parser change in the background.".into()),
        ] {
            self.emit(DriverEvent::Subagent {
                key: key.clone(),
                update,
            });
        }
        self.subagent = Some(key.clone());
        let reading = self.key("message");
        let read = self
            .text(
                &reading,
                DeltaChannel::Message,
                &["Reading ", "the parser ", "change."],
            )
            .await;
        self.subagent = None;
        read?;
        self.tool(
            &key,
            ItemStatus::Completed,
            row(Some("Async agent launched")),
        );
        self.detached.push(key);
        self.message(
            "The parser reviewer is running in the background. I'll report back when it finishes.",
        )
        .await
    }

    async fn background_login(&mut self) -> Result<(), Stop> {
        let login = self.key("login");
        self.emit(DriverEvent::tool(
            &login,
            ItemStatus::Running,
            self.exec(LOGIN_COMMAND, None, crate::output::from_text(LOGIN_PROMPT)),
        ));
        self.emit(DriverEvent::BackgroundTasks(vec![BackgroundTask {
            task_id: login.clone(),
            tool_key: Some(login.clone()),
            kind: BackgroundKind::Command,
            description: Some("GitHub sign-in".into()),
            command: Some(LOGIN_COMMAND.into()),
            auto_awaited: false,
            scheduled_at: None,
        }]));
        let read_key = self.key("read");
        let read = ItemBody::ReadSearch {
            viewed_image_path: None,
            action: ActionCode::Read,
            target: "GitHub sign-in output".into(),
            locations: Vec::new(),
            lines: Some(2),
            matches: None,
            files: None,
            preview: Some(LOGIN_PROMPT.into()),
        };
        if !self
            .gate(
                &read_key,
                ActionCode::Read,
                "GitHub sign-in output",
                read.clone(),
                Consent::ByPolicy,
            )
            .await?
        {
            return self.message("I could not read the sign-in code.").await;
        }
        self.tool(&read_key, ItemStatus::Completed, read);
        self.mcp_call(
            "s1_background_wait",
            json!({ "taskIds": [login], "needsUserAction": true }),
        )
        .await?;
        self.message("Open https://github.com/login/device and enter the code 4F2A-9C1D. I'll continue as soon as the sign-in finishes.").await
    }

    async fn stream(&mut self) -> Result<(), Stop> {
        let key = self.key("stream");
        self.emit(DriverEvent::BackgroundTasks(vec![BackgroundTask {
            task_id: key.clone(),
            tool_key: Some(key.clone()),
            kind: BackgroundKind::Command,
            description: Some("Run parser suite".into()),
            command: Some("cargo test".into()),
            auto_awaited: true,
            scheduled_at: None,
        }]));
        let mut output = HeadTail::default();
        for batch in 0..48 {
            for test in 0..48 {
                output.push_str(&format!(
                    "test cases::batch_{batch}::parser_{test} ... ok\n"
                ));
            }
            self.tool_progress(&key, self.exec("cargo test", None, output.to_output()));
            let paused = self.pause().await;
            if paused.is_err() {
                self.emit(DriverEvent::BackgroundTasks(vec![]));
                return paused;
            }
        }
        self.tool(
            &key,
            ItemStatus::Completed,
            self.exec("cargo test", Some((0, 6830)), output.to_output()),
        );
        self.emit(DriverEvent::BackgroundTasks(vec![]));
        Ok(())
    }
    async fn sidebar_development(&mut self) -> Result<(), Stop> {
        let cwd = self.cwd.display().to_string();
        let steps = [
            "Reproduce the overlapping menus",
            "Fix the row interaction",
            "Verify both locales and the narrow layout",
        ];
        self.progress(&steps, 0);
        self.message("Hover a workspace thread, then right-click it. The hover card stays above the context menu and intercepts Archive.").await?;
        self.command(
            &cwd,
            "cargo xtask test-app app/Chrome.test.tsx",
            "FAIL: hover card remained visible after opening the thread menu",
            1,
        )
        .await?;
        self.progress(&steps, 1);
        self.sidebar_fix(
            "app/src/features/sidebar/ThreadRow.tsx",
            "open={hovered()}",
            "open={hovered() && !menuOpen()}",
        )
        .await?;
        self.progress(&steps, 2);
        if self.mcp.is_some() {
            self.orchestration(Flow::SidebarReview).await?;
        }
        self.command(
            &cwd,
            "cargo xtask test-app app/Chrome.test.tsx",
            "PASS: hover, right-click, dismiss, reopen and archive",
            0,
        )
        .await?;
        self.command(
            &cwd,
            "./scripts/shots.sh walk",
            "Checked English and Chinese at desktop and drawer widths.",
            0,
        )
        .await?;
        self.progress(&steps, 3);
        self.message("The context menu owns the row while open. After dismissal the hover card works again. The archive action and keyboard navigation passed the layout checks.").await
    }

    async fn workflow(&mut self) -> Result<(), Stop> {
        let root = self.cwd.display().to_string();
        let work = self.path(".worktrees/parser");
        self.command(
            &root,
            "gh issue create --title 'Trim parser fields' --body 'Whitespace is preserved'",
            "https://github.com/example/parser/issues/7",
            0,
        )
        .await?;
        self.command(
            &root,
            "git worktree add -b fix/parser .worktrees/parser",
            "Preparing worktree (new branch 'fix/parser')\nHEAD is now at 4cd21be",
            0,
        )
        .await?;
        self.command(
            &work,
            "gh issue view 7",
            "Trim parser fields #7\nOPEN · Whitespace is preserved.",
            0,
        )
        .await?;
        self.workflow_edit(
            ".worktrees/parser/src/parser.rs",
            PARSER_BEFORE,
            PARSER_AFTER,
        )
        .await?;
        for (command, output, code) in [
            ("cargo test", TEST_OUTPUT, 0),
            (
                "git commit -am 'Fix whitespace parsing'",
                "[fix/parser 2e50a31] Fix whitespace parsing\n 1 file changed, 1 insertion(+), 1 deletion(-)",
                0,
            ),
            (
                "git push -u origin fix/parser",
                "* [new branch] fix/parser -> fix/parser",
                0,
            ),
            (
                "gh pr create --title 'Trim parser fields' --body 'Closes #7'",
                "https://github.com/example/parser/pull/12",
                0,
            ),
            (
                "gh api repos/example/parser/pulls/12/comments",
                r#"[{"path":"src/parser.rs","line":2,"body":"Please use descriptive binding names."}]"#,
                0,
            ),
            (
                "gh pr checks 12",
                "fmt    fail    8s\ntests  pass    12s",
                1,
            ),
        ] {
            self.command(&work, command, output, code).await?;
        }
        let reviewed = PARSER_AFTER
            .replace("(k, v)", "(key, value)")
            .replace("k.trim(), v.trim()", "key.trim(), value.trim()");
        self.workflow_edit(".worktrees/parser/src/parser.rs", PARSER_AFTER, &reviewed)
            .await?;
        for (command, output, code) in [
            ("cargo fmt --all", "", 0),
            ("cargo clippy --all-targets", "Finished dev profile", 0),
            (
                "git commit -am 'Address parser review and formatting'",
                "[fix/parser b740850] Address parser review and formatting",
                0,
            ),
            (
                "git merge origin/main",
                "CONFLICT (content): Merge conflict in src/parser.rs\nAutomatic merge failed",
                1,
            ),
        ] {
            self.command(&work, command, output, code).await?;
        }
        let conflict =
            format!("<<<<<<< HEAD\n{reviewed}=======\n{PARSER_BEFORE}>>>>>>> origin/main\n");
        self.workflow_edit(".worktrees/parser/src/parser.rs", &conflict, &reviewed)
            .await?;
        for (command, output) in [
            (
                "git add src/parser.rs && git commit --no-edit",
                "[fix/parser e81a213] Merge remote-tracking branch 'origin/main'",
            ),
            ("cargo test", TEST_OUTPUT),
            ("git push", "2e50a31..e81a213  fix/parser -> fix/parser"),
            ("gh pr checks 12", "fmt    pass    7s\ntests  pass    11s"),
        ] {
            self.command(&work, command, output, 0).await?;
        }
        Ok(())
    }

    async fn sidebar_fix(&mut self, path: &str, before: &str, after: &str) -> Result<(), Stop> {
        if sandbox::sandbox_repo(self.cwd).await.is_none() {
            return self.workflow_edit(path, before, after).await;
        }
        match sandbox::development_edit(self.cwd, path, before, after, self.n).await {
            Ok((original, updated)) => self.workflow_edit(path, &original, &updated).await,
            Err(error) => self.development_result(path, Err(error), 290).await,
        }
    }

    async fn workflow_edit(&mut self, path: &str, before: &str, after: &str) -> Result<(), Stop> {
        let body = self.edit(ActionCode::Edit, path, None, before, after);
        let key = self.key("edit");
        self.run_tool(&key, body, self.pace).await
    }

    async fn withdraw(&mut self) -> Result<(), Stop> {
        let key = self.key("command");
        let request_key = self.key("permission");
        let body = self.exec("cargo test", None, CommandOutput::default());
        self.tool(&key, ItemStatus::Pending, body.clone());
        self.emit(DriverEvent::Approval(ApprovalRequest {
            tool_key: Some(key.clone()),
            title: Some("cargo test".into()),
            command: Some("cargo test".into()),
            cwd: Some(self.cwd.display().to_string()),
            offers_session: true,
            ..ApprovalRequest::new(request_key.clone(), ActionCode::Execute)
        }));
        self.pause().await?;
        self.emit(DriverEvent::ApprovalWithdrawn { request_key });
        self.tool(&key, ItemStatus::Cancelled, body);
        if !self.capabilities.questions {
            return Ok(());
        }
        let request_key = self.key("question");
        self.emit(DriverEvent::Question {
            request_key: request_key.clone(),
            tool_key: None,
            questions: vec![Question {
                id: "scope".into(),
                header: "Scope".into(),
                question: "Which tests should run?".into(),
                options: vec![],
                multi_select: false,
            }],
        });
        self.pause().await?;
        self.emit(DriverEvent::QuestionWithdrawn { request_key });
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_development_trace_parses() {
        let mut traces = 0;
        for scenario in SCENARIOS {
            if let [Development(session)] = scenario.steps {
                let raw = session.normalized();
                let trace = development::Session::parse(&raw).unwrap();
                assert!(!trace.plan.is_empty(), "{}", scenario.name);
                assert!(!trace.steps.is_empty(), "{}", scenario.name);
                traces += 1;
            }
        }
        assert_eq!(traces, 8);
    }
}
