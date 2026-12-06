use super::*;
use crate::driver::BackgroundTask;
use crate::output::HeadTail;
use s1_protocol::ids::TaskId;
use s1_protocol::item::{DelegationStatus, SystemCode};
use s1_protocol::task::BackgroundKind;

use Step::*;

#[derive(Clone, Copy)]
enum Step {
    Development(development::Session),
    Display,
    SidebarDevelopment,
    SidebarReview,
    ShowProfile,
    Catalog,
    Sandbox,
    Orchestration,
    NativeSubagent,
    Parser,
    Markdown,
    Tools,
    Approvals,
    Ask,
    Plan,
    Workflow,
    Stream,
    Stress,
    Steer,
    Withdraw,
    Reset,
    Exit,
    Finish(StopReason),
    Fail(SystemCode, &'static str),
}

pub(super) struct Scenario {
    pub(super) name: &'static str,
    summary: &'static str,
    steps: &'static [Step],
}

impl Scenario {
    fn group(&self) -> usize {
        match self.steps {
            [Sandbox] => 1,
            [Orchestration] => 2,
            [Exit | Reset | Withdraw | Finish(_) | Fail(_, _)] => 3,
            _ => 0,
        }
    }
}

const fn scenario(name: &'static str, summary: &'static str, steps: &'static [Step]) -> Scenario {
    Scenario {
        name,
        summary,
        steps,
    }
}

pub(super) const SCENARIOS: &[Scenario] = &[
    scenario(
        "import-stream",
        "Build a streaming inventory importer",
        &[Development(development::Session(include_str!(
            "development/import-stream.trace"
        )))],
    ),
    scenario(
        "parser-guardrails",
        "Reproduce and fix invalid inventory keys",
        &[Development(development::Session(include_str!(
            "development/parser-guardrails.trace"
        )))],
    ),
    scenario(
        "report-polish",
        "Polish and verify the HTML diagnostics report",
        &[Development(development::Session(include_str!(
            "development/report-polish.trace"
        )))],
    ),
    scenario(
        "diagnostic-refactor",
        "Review and simplify diagnostic boundaries",
        &[Development(development::Session(include_str!(
            "development/diagnostic-refactor.trace"
        )))],
    ),
    scenario(
        "compatibility-spike",
        "Compare fixture behavior across Rust and Node",
        &[Development(development::Session(include_str!(
            "development/compatibility-spike.trace"
        )))],
    ),
    scenario(
        "grove-review-import",
        "Review import fixtures and ownership",
        &[Development(development::Session(include_str!(
            "development/review-import.trace"
        )))],
    ),
    scenario(
        "grove-review-report",
        "Review report markup and escaping",
        &[Development(development::Session(include_str!(
            "development/review-report.trace"
        )))],
    ),
    scenario(
        "grove-review-profiles",
        "Review profile compatibility",
        &[Development(development::Session(include_str!(
            "development/review-profiles.trace"
        )))],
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
        &[Display],
    ),
    scenario(
        "render",
        "Inspect fenced HTML and Mermaid as untrusted content",
        &[Display],
    ),
    scenario("context", "Grow the context token count", &[Display]),
    scenario(
        "attach",
        "Echo received attachments and file mentions",
        &[Display],
    ),
    scenario("profile", "Show active capabilities", &[ShowProfile]),
    scenario("help", "List fake agent scenarios", &[Catalog]),
    scenario("edit", "Edit files in the marked Git sandbox", &[Sandbox]),
    scenario(
        "checkpoint",
        "Change sandbox files differently on each turn",
        &[Sandbox],
    ),
    scenario("commit", "Commit the sandbox edits", &[Sandbox]),
    scenario("push", "Push to the sandbox origin", &[Sandbox]),
    scenario(
        "git-switch",
        "Switch the sandbox between main and alternate",
        &[Sandbox],
    ),
    scenario(
        "git-remote-advance",
        "Push a commit to the sandbox origin from another clone",
        &[Sandbox],
    ),
    scenario(
        "git-init-plain",
        "Create a folder without Git beside the sandbox",
        &[Sandbox],
    ),
    scenario("delegate", "Run two real delegated tasks", &[Orchestration]),
    scenario(
        "worktree",
        "Edit two managed sandbox worktrees",
        &[Orchestration],
    ),
    scenario(
        "inbox",
        "Open three pending requests across threads",
        &[Orchestration],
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
    scenario("approvals", "Respond to each tool action", &[Approvals]),
    scenario(
        "question",
        "Answer a question or send a steer while waiting",
        &[Ask],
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
        "stress",
        "Scroll through 120 steps near the context limit",
        &[Stress],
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

pub(super) const VARIANTS: &[(&str, &str, &str)] = &[
    ("context-compact", "context", "compact"),
    ("context-reset", "context", "reset"),
    ("attach-demo", "attach", "demo"),
    ("push-rejected", "push", "rejected"),
    ("edit-alpha", "edit", "alpha"),
    ("edit-beta", "edit", "beta"),
    ("inbox-question", "inbox", "question"),
    ("inbox-approval", "inbox", "approval"),
    ("delegate-nested", "delegate", "nested"),
    ("delegate-relay", "delegate", "relay"),
];

pub(super) fn select(model: &str) -> Option<(&'static Scenario, Option<&'static str>)> {
    let (name, variant) = VARIANTS
        .iter()
        .find(|(id, _, _)| *id == model)
        .map_or((model, None), |(_, base, arg)| (*base, Some(*arg)));
    SCENARIOS
        .iter()
        .find(|scene| scene.name == name)
        .map(|scene| (scene, variant))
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

"#;

impl Turn<'_> {
    pub(super) async fn play(&mut self, scenario: &Scenario) -> Result<(), Stop> {
        for step in scenario.steps {
            match *step {
                Development(session) => self.development(session).await?,
                Display => self.display(scenario.name).await?,
                SidebarReview => {
                    let cwd = self.cwd.display().to_string();
                    self.command(&cwd, "./scripts/shots.sh walk", "Verified hover, right-click, archive and drawer at desktop and narrow widths.", 0).await?;
                    self.message(
                        "Layout checks passed in English and Chinese, including dark mode.",
                    )
                    .await?;
                }
                SidebarDevelopment => self.sidebar_development().await?,
                ShowProfile => {
                    let data = serde_json::json!({ "profile": self.profile.id(), "capabilities": self.capabilities });
                    self.message(&data.to_string()).await?;
                }
                Steer if !self.capabilities.steer => {
                    self.message("Steering is unavailable.").await?
                }
                Plan if !self.capabilities.plan => {
                    self.message("Plan mode is unavailable.").await?
                }
                Ask if !self.capabilities.questions => {
                    self.message("Questions are unavailable.").await?
                }
                Catalog => {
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
                            for (id, _, _) in
                                VARIANTS.iter().filter(|(_, base, _)| *base == scene.name)
                            {
                                catalog.push_str(&format!(" · `{id}`"));
                            }
                            catalog.push('\n');
                        }
                    }
                    self.message(&catalog).await?;
                }
                Sandbox => self.sandbox(scenario.name).await?,
                Orchestration => self.orchestration(scenario.name).await?,
                NativeSubagent => self.native_subagent().await?,
                Parser => self.run().await?,
                Markdown => {
                    let key = self.key("markdown");
                    self.text(&key, DeltaChannel::Message, &[MARKDOWN, &"Each record retains its original source location so diagnostics can point to the input line. ".repeat(80)]).await?;
                }
                Ask => {
                    self.questions(vec![
                        Question {
                            id: "cases".into(),
                            header: "Cases".into(),
                            question: "Which parser cases should we investigate?".into(),
                            options: [
                                ("Unicode", "Non-ASCII fields"),
                                ("Whitespace", "Padded fields"),
                            ]
                            .map(|(label, description)| s1_protocol::item::QuestionOption {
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
                    ])
                    .await?
                }
                Steer => {
                    let key = self.key("steer");
                    self.emit(DriverEvent::TextDone {
                        key,
                        channel: DeltaChannel::Message,
                        text: Some("Send a follow-up prompt to steer this turn.".into()),
                    });
                    loop {
                        match self.command_input().await {
                            Some(DriverCommand::Prompt { text, .. }) => {
                                self.message(&format!("Following the updated request: {text}"))
                                    .await?;
                                break;
                            }
                            Some(DriverCommand::Interrupt) => return Err(Stop::Interrupted),
                            None | Some(DriverCommand::Shutdown) => return Err(Stop::Shutdown),
                            _ => {}
                        }
                    }
                }
                Tools | Approvals => {
                    self.tools(matches!(step, Approvals), "Reviewed all three cases.")
                        .await?;
                }
                Plan => self.revised_plan().await?,
                Workflow => self.workflow().await?,
                Stream => self.stream().await?,
                Stress => {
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
                }
                Withdraw => self.withdraw().await?,
                Reset => self.emit(DriverEvent::ResumeFailed {
                    detail: "Simulated stale session".into(),
                }),
                Exit => {
                    self.message("Starting the driver process check.").await?;
                    return Err(Stop::Exit);
                }
                Finish(reason) => {
                    self.message(reason.as_str()).await?;
                    return Err(Stop::End(reason));
                }
                Fail(code, detail) => {
                    self.message("Starting the next request.").await?;
                    return Err(Stop::Failure(code, detail));
                }
            }
        }
        Ok(())
    }

    pub(super) async fn message(&mut self, text: &str) -> Result<(), Stop> {
        let key = self.key("message");
        self.text(&key, DeltaChannel::Message, &[text]).await
    }

    pub(super) async fn revised_plan(&mut self) -> Result<(), Stop> {
        self.plan(0);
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
        self.tool(&key, ItemStatus::Completed, ItemBody::ProposedPlan { text: "## Parser update\n1. Add a whitespace regression test.\n2. Trim both fields.\n3. Run the parser suite.".into() }, true);
        Ok(())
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

    pub(super) async fn tools(&mut self, approval: bool, review: &str) -> Result<(), Stop> {
        use ActionCode::*;
        for action in [
            Read, Search, List, Create, Edit, Move, Delete, Execute, Fetch, Call, Delegate,
        ] {
            let path = "src/sample.rs";
            let body = match action {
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
                Execute => self.exec(Default::default(), None, None),
                Fetch | Call => ItemBody::Generic {
                    viewed_image_path: None,
                    action,
                    tool: if action == Fetch {
                        "web_fetch"
                    } else {
                        "mcp__docs__lookup"
                    }
                    .into(),
                    target: Some(
                        if action == Fetch {
                            "https://example.org/parser"
                        } else {
                            "parser"
                        }
                        .into(),
                    ),
                    result: None,
                },
                Delegate => ItemBody::Delegation {
                    task_id: TaskId::from_raw(self.key("task")),
                    child_thread_id: None,
                    agent_id: "fake".into(),
                    task: "Review parser cases".into(),
                    task_status: DelegationStatus::Running,
                    conclusion: None,
                },
            };
            let key = self.key(action.as_str());
            if approval {
                self.tool(&key, ItemStatus::Pending, body.clone(), true);
                let path = match &body {
                    ItemBody::EditDiff { path, .. } => Some(path.clone()),
                    ItemBody::ReadSearch { target, .. } => Some(target.clone()),
                    _ => None,
                };
                let title = if action == Execute {
                    "cargo test"
                } else {
                    action.as_str()
                };
                if self.approval(&key, action, title, path, true).await? == Decision::Deny {
                    self.tool(&key, ItemStatus::Cancelled, body, true);
                    continue;
                }
            }
            self.tool(&key, ItemStatus::Running, body.clone(), true);
            self.pause().await?;
            let mut done = body;
            match &mut done {
                ItemBody::Delegation {
                    task_status,
                    conclusion,
                    ..
                } => {
                    *task_status = DelegationStatus::Completed;
                    *conclusion = Some(review.into());
                }
                ItemBody::Generic { result, .. } => {
                    *result = Some(serde_json::json!({"title":"Parser reference", "examples":3}))
                }
                ItemBody::ExecCommand { .. } => {
                    done = self.exec(from_text(TEST_OUTPUT), Some(0), Some(840))
                }
                _ => {}
            }
            self.tool(&key, ItemStatus::Completed, done, true);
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
        let body = |exit_code, output| ItemBody::ExecCommand {
            command: command.into(),
            cwd: Some(cwd.into()),
            exit_code,
            duration_ms: exit_code.map(|_| 640),
            output,
        };
        self.tool(
            &key,
            ItemStatus::Running,
            body(None, Default::default()),
            true,
        );
        self.pause().await?;
        self.tool(
            &key,
            if code == 0 {
                ItemStatus::Completed
            } else {
                ItemStatus::Failed
            },
            body(Some(code), from_text(output)),
            true,
        );
        Ok(())
    }

    async fn native_subagent(&mut self) -> Result<(), Stop> {
        const SUMMARY: &str = "The parser change is correct and all 12 parser tests pass.";
        let key = self.key("subagent");
        let row = |result: Option<&str>| ItemBody::Generic {
            viewed_image_path: None,
            action: ActionCode::Delegate,
            tool: "subAgent".into(),
            target: Some("Parser reviewer".into()),
            result: result.map(|text| serde_json::json!(text)),
        };
        self.tool(&key, ItemStatus::Running, row(None), true);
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
        self.tool(&key, ItemStatus::Completed, row(Some(SUMMARY)), true);
        self.message("The parser reviewer approved the change.")
            .await
    }

    async fn native_child(&mut self, summary: &str) -> Result<(), Stop> {
        let key = self.key("message");
        self.text(
            &key,
            DeltaChannel::Message,
            &["Reading ", "the parser ", "change."],
        )
        .await?;
        let command = self.key("command");
        let cwd = self.cwd.display().to_string();
        let body = |exit_code, output| ItemBody::ExecCommand {
            command: "cargo test parser".into(),
            cwd: Some(cwd.clone()),
            exit_code,
            duration_ms: exit_code.map(|_| 640),
            output,
        };
        self.tool(
            &command,
            ItemStatus::Pending,
            body(None, Default::default()),
            true,
        );
        let decision = self
            .approval(
                &command,
                ActionCode::Execute,
                "cargo test parser",
                None,
                false,
            )
            .await?;
        if decision == Decision::Deny {
            self.tool(
                &command,
                ItemStatus::Cancelled,
                body(None, Default::default()),
                true,
            );
        } else {
            self.tool(
                &command,
                ItemStatus::Running,
                body(None, Default::default()),
                true,
            );
            self.pause().await?;
            self.tool(
                &command,
                ItemStatus::Completed,
                body(Some(0), from_text("test result: ok. 12 passed; 0 failed")),
                true,
            );
        }
        self.message(summary).await
    }

    async fn stream(&mut self) -> Result<(), Stop> {
        let key = self.key("stream");
        self.emit(DriverEvent::BackgroundTasks(vec![BackgroundTask {
            task_id: key.clone(),
            kind: BackgroundKind::Command,
            description: Some("Run parser suite".into()),
            command: Some("cargo test".into()),
            auto_awaited: true,
        }]));
        let mut output = HeadTail::default();
        for batch in 0..48 {
            for test in 0..48 {
                output.push_str(&format!(
                    "test cases::batch_{batch}::parser_{test} ... ok\n"
                ));
            }
            self.tool(
                &key,
                ItemStatus::Running,
                self.exec(output.to_output(), None, None),
                false,
            );
            let paused = self.pause().await;
            if paused.is_err() {
                self.emit(DriverEvent::BackgroundTasks(vec![]));
                return paused;
            }
        }
        self.tool(
            &key,
            ItemStatus::Completed,
            self.exec(output.to_output(), Some(0), Some(6830)),
            true,
        );
        self.emit(DriverEvent::BackgroundTasks(vec![]));
        Ok(())
    }
}

impl Turn<'_> {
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
            self.orchestration("sidebar-review").await?;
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
        self.tool(&key, ItemStatus::Running, body.clone(), true);
        self.pause().await?;
        self.tool(&key, ItemStatus::Completed, body, true);
        Ok(())
    }

    async fn withdraw(&mut self) -> Result<(), Stop> {
        let key = self.key("command");
        let request_key = self.key("permission");
        let body = self.exec(Default::default(), None, None);
        self.tool(&key, ItemStatus::Pending, body.clone(), true);
        self.emit(DriverEvent::Approval(ApprovalRequest {
            request_key: request_key.clone(),
            tool_key: Some(key.clone()),
            action: ActionCode::Execute,
            title: Some("cargo test".into()),
            command: Some("cargo test".into()),
            path: None,
            cwd: Some(self.cwd.display().to_string()),
            offers_session: true,
            session_covers_kind: false,
            always_ask: false,
        }));
        self.pause().await?;
        self.emit(DriverEvent::ApprovalWithdrawn { request_key });
        self.tool(&key, ItemStatus::Cancelled, body, true);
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
