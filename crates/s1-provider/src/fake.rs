use std::path::{Path, PathBuf};
use std::time::Duration;

use s1_protocol::event::{DeltaChannel, StopReason, Usage};
use s1_protocol::item::{
    ActionCode, CommandOutput, ItemBody, ItemStatus, Location, PlanEntry, PlanEntryStatus, Question,
};
use s1_protocol::permission::Decision;
use tokio::sync::mpsc;

use crate::diff::line_diff;
use crate::driver::{
    ApprovalRequest, BoxFuture, DriverCommand, DriverEvent, DriverHandle, LaunchCommand, Provider,
    ProviderStatus, SessionConfig, StartError,
};
use crate::output::from_text;

const PARSER_BEFORE: &str = "pub fn parse_line(line: &str) -> Option<(&str, &str)> {\n    let (k, v) = line.split_once('=')?;\n    Some((k, v))\n}\n";
const PARSER_AFTER: &str = "pub fn parse_line(line: &str) -> Option<(&str, &str)> {\n    let (k, v) = line.split_once('=')?;\n    Some((k.trim(), v.trim()))\n}\n";
const TEST_OUTPUT: &str = "running 3 tests\ntest parses_plain_pair ... ok\ntest trims_key_and_value ... ok\ntest rejects_missing_equals ... ok\n\ntest result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out\n";

const FAKE_CONTEXT_WINDOW: u64 = 200_000;

fn context_tokens(turn: u32) -> u64 {
    (18_400 + u64::from(turn) * 23_600).min(FAKE_CONTEXT_WINDOW - 4_000)
}

#[derive(Clone, Copy, Debug, Default)]
pub struct FakeProvider {
    pace: Duration,
}

impl FakeProvider {
    pub fn new(pace: Duration) -> Self {
        Self { pace }
    }
}

impl Provider for FakeProvider {
    fn start(&self, config: SessionConfig) -> BoxFuture<Result<DriverHandle, StartError>> {
        let pace = self.pace;
        Box::pin(async move { Ok(spawn_session(config, pace)) })
    }

    fn text_model(&self) -> Option<&'static str> {
        Some("fake-text")
    }

    fn generate(
        &self,
        request: crate::TextRequest,
    ) -> BoxFuture<Result<serde_json::Value, crate::TextError>> {
        let title = if request.prompt.contains("The previous title was") {
            "Regenerated Title"
        } else {
            "Generated Title"
        };
        Box::pin(async move { Ok(serde_json::json!({ "title": title, "needsRefinement": false })) })
    }

    fn probe(&self, _command: LaunchCommand) -> BoxFuture<ProviderStatus> {
        Box::pin(async {
            ProviderStatus {
                installed: true,
                version: None,
                authenticated: Some(true),
                models: Vec::new(),
            }
        })
    }
}

enum Stop {
    Interrupted,
    Shutdown,
}

struct Turn<'a> {
    n: u32,
    cwd: &'a Path,
    pace: Duration,
    tx: &'a mpsc::UnboundedSender<DriverEvent>,
    rx: &'a mut mpsc::UnboundedReceiver<DriverCommand>,
}

impl Turn<'_> {
    fn emit(&self, event: DriverEvent) {
        let _ = self.tx.send(event);
    }

    async fn pause(&mut self) -> Result<(), Stop> {
        let deadline = tokio::time::Instant::now() + self.pace;
        loop {
            tokio::select! {
                _ = tokio::time::sleep_until(deadline) => return Ok(()),
                command = self.rx.recv() => match command {
                    None | Some(DriverCommand::Shutdown) => return Err(Stop::Shutdown),
                    Some(DriverCommand::Interrupt) => return Err(Stop::Interrupted),
                    Some(DriverCommand::Prompt { text, attachments }) => {
                        self.emit(DriverEvent::SteerRejected { text, attachments });
                    }
                    Some(_) => {}
                },
            }
        }
    }

    async fn text(&mut self, key: &str, channel: DeltaChannel, parts: &[&str]) -> Result<(), Stop> {
        for part in parts {
            self.emit(DriverEvent::Text {
                key: key.to_owned(),
                channel,
                delta: (*part).to_owned(),
            });
            self.pause().await?;
        }
        self.emit(DriverEvent::TextDone {
            key: key.to_owned(),
            channel,
            text: Some(parts.concat()),
        });
        Ok(())
    }

    fn plan(&self, done: usize) {
        let entries = ["Read the parser", "Fix parse_line", "Run the tests"]
            .iter()
            .enumerate()
            .map(|(i, content)| PlanEntry {
                content: (*content).to_owned(),
                status: if i < done {
                    PlanEntryStatus::Completed
                } else if i == done {
                    PlanEntryStatus::InProgress
                } else {
                    PlanEntryStatus::Pending
                },
            })
            .collect();
        self.emit(DriverEvent::Plan { entries });
    }

    fn tool(&self, key: &str, status: ItemStatus, body: ItemBody, urgent: bool) {
        self.emit(DriverEvent::Tool {
            key: key.to_owned(),
            status,
            body,
            urgent,
        });
    }

    fn path(&self, relative: &str) -> String {
        self.cwd.join(relative).display().to_string()
    }

    fn exec(
        &self,
        output: CommandOutput,
        exit_code: Option<i32>,
        duration_ms: Option<u64>,
    ) -> ItemBody {
        ItemBody::ExecCommand {
            command: "cargo test".into(),
            cwd: Some(self.cwd.display().to_string()),
            exit_code,
            duration_ms,
            output,
        }
    }

    async fn approval(&mut self) -> Result<Decision, Stop> {
        let request_key = format!("approval-{}", self.n);
        self.emit(DriverEvent::Approval(ApprovalRequest {
            request_key: request_key.clone(),
            tool_key: Some(format!("exec-{}", self.n)),
            action: ActionCode::Execute,
            title: Some("cargo test".into()),
            command: Some("cargo test".into()),
            path: None,
            cwd: Some(self.cwd.display().to_string()),
            offers_session: true,
            session_covers_kind: false,
            always_ask: false,
        }));
        loop {
            match self.rx.recv().await {
                None | Some(DriverCommand::Shutdown) => return Err(Stop::Shutdown),
                Some(DriverCommand::Interrupt) => return Err(Stop::Interrupted),
                Some(DriverCommand::Answer {
                    request_key: key,
                    decision,
                }) if key == request_key => return Ok(decision),
                Some(DriverCommand::Prompt { text, attachments }) => {
                    self.emit(DriverEvent::SteerRejected { text, attachments });
                }
                Some(_) => {}
            }
        }
    }

    async fn ask(&mut self, question: &str) -> Result<(), Stop> {
        let request_key = format!("question-{}", self.n);
        self.emit(DriverEvent::Question {
            request_key: request_key.clone(),
            tool_key: None,
            questions: vec![Question {
                id: question.to_owned(),
                header: "Question".into(),
                question: question.to_owned(),
                options: Vec::new(),
                multi_select: false,
            }],
        });
        let answer = loop {
            match self.rx.recv().await {
                None | Some(DriverCommand::Shutdown) => return Err(Stop::Shutdown),
                Some(DriverCommand::Interrupt) => return Err(Stop::Interrupted),
                Some(DriverCommand::AnswerQuestion {
                    request_key: key,
                    answers,
                }) if key == request_key => {
                    break answers
                        .into_values()
                        .flatten()
                        .collect::<Vec<_>>()
                        .join(", ");
                }
                Some(_) => {}
            }
        };
        let reply = format!("Answer: {answer}");
        self.text(
            &format!("answer-{}", self.n),
            DeltaChannel::Message,
            &[&reply],
        )
        .await
    }

    async fn run(&mut self) -> Result<(), Stop> {
        let n = self.n;
        self.text(
            &format!("think-{n}"),
            DeltaChannel::Thought,
            &["Let me look at ", "the parser and its tests first."],
        )
        .await?;
        self.plan(0);
        let read_key = format!("read-{n}");
        let read = ItemBody::ReadSearch {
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
        self.tool(&read_key, ItemStatus::Running, read.clone(), true);
        self.pause().await?;
        self.tool(&read_key, ItemStatus::Completed, read, true);
        let search_key = format!("search-{n}");
        let search = ItemBody::ReadSearch {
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
        self.tool(&search_key, ItemStatus::Running, search.clone(), true);
        self.pause().await?;
        self.tool(&search_key, ItemStatus::Completed, search, true);
        self.plan(1);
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
        let diff = line_diff(PARSER_BEFORE, PARSER_AFTER);
        let edit_key = format!("edit-{n}");
        let edit = ItemBody::EditDiff {
            action: ActionCode::Edit,
            path: self.path("src/parser.rs"),
            new_path: None,
            added: diff.added,
            removed: diff.removed,
            hunks: diff.hunks,
        };
        self.tool(&edit_key, ItemStatus::Running, edit.clone(), true);
        self.pause().await?;
        self.tool(&edit_key, ItemStatus::Completed, edit, true);
        self.plan(2);
        let exec_key = format!("exec-{n}");
        self.tool(
            &exec_key,
            ItemStatus::Pending,
            self.exec(CommandOutput::default(), None, None),
            true,
        );
        match self.approval().await? {
            Decision::Deny => {
                self.tool(
                    &exec_key,
                    ItemStatus::Cancelled,
                    self.exec(CommandOutput::default(), None, None),
                    true,
                );
                self.text(
                    &format!("final-{n}"),
                    DeltaChannel::Message,
                    &["I left the tests unrun because the command was denied."],
                )
                .await?;
            }
            _ => {
                self.tool(
                    &exec_key,
                    ItemStatus::Running,
                    self.exec(from_text("running 3 tests\n"), None, None),
                    false,
                );
                self.pause().await?;
                self.tool(
                    &exec_key,
                    ItemStatus::Completed,
                    self.exec(from_text(TEST_OUTPUT), Some(0), Some(840)),
                    true,
                );
                self.plan(3);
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
                .await?;
            }
        }
        Ok(())
    }
}

fn spawn_session(config: SessionConfig, pace: Duration) -> DriverHandle {
    let (commands, mut rx) = mpsc::unbounded_channel();
    let (tx, events) = mpsc::unbounded_channel();
    let cwd: PathBuf = config.cwd.clone();
    let native_id = config
        .resume
        .clone()
        .unwrap_or_else(|| format!("fake-{}", config.thread_key));
    tokio::spawn(async move {
        let _ = tx.send(DriverEvent::Ready { native_id });
        let mut n = 0u32;
        while let Some(command) = rx.recv().await {
            match command {
                DriverCommand::Prompt { text, .. } => {
                    n += 1;
                    let mut turn = Turn {
                        n,
                        cwd: &cwd,
                        pace,
                        tx: &tx,
                        rx: &mut rx,
                    };
                    let asked = text
                        .split_once("ask:")
                        .map(|(_, rest)| rest.lines().next().unwrap_or_default().trim().to_owned());
                    let outcome = match asked {
                        Some(question) => turn.ask(&question).await,
                        None => turn.run().await,
                    };
                    let stop = match outcome {
                        Ok(()) => StopReason::EndTurn,
                        Err(Stop::Interrupted) => StopReason::Cancelled,
                        Err(Stop::Shutdown) => break,
                    };
                    let _ = tx.send(DriverEvent::TurnEnded {
                        stop,
                        failure: None,
                        usage: Usage {
                            input_tokens: Some(1200),
                            output_tokens: Some(180),
                            context_tokens: Some(context_tokens(n)),
                            context_window: Some(FAKE_CONTEXT_WINDOW),
                        },
                    });
                }
                DriverCommand::Shutdown => break,
                _ => {}
            }
        }
    });
    DriverHandle { commands, events }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shell_env::Env;

    fn config() -> SessionConfig {
        SessionConfig {
            thread_key: "thr_1".into(),
            cwd: PathBuf::from("/work/sandbox"),
            env: Env::new(),
            program: String::new(),
            args: Vec::new(),
            effort: None,
            service_tier: None,
            mode: s1_protocol::permission::PermissionMode::ApprovalRequired,
            resume: None,
            model: None,
            title: None,
            client_name: "test".into(),
            client_version: "0".into(),
            mcp: None,
            instructions: Vec::new(),
            interaction_mode: Default::default(),
        }
    }

    #[tokio::test]
    async fn scripted_turn_asks_once_and_finishes() {
        let mut handle = FakeProvider::default().start(config()).await.unwrap();
        assert_eq!(
            handle.events.recv().await,
            Some(DriverEvent::Ready {
                native_id: "fake-thr_1".into()
            })
        );
        handle.send(DriverCommand::prompt("go"));
        let mut kinds = Vec::new();
        loop {
            let event = handle.events.recv().await.unwrap();
            if let DriverEvent::Approval(request) = &event {
                assert_eq!(request.command.as_deref(), Some("cargo test"));
                handle.send(DriverCommand::Answer {
                    request_key: request.request_key.clone(),
                    decision: Decision::AllowOnce,
                });
            }
            if let DriverEvent::TurnEnded { usage, .. } = &event {
                assert_eq!(usage.context_window, Some(FAKE_CONTEXT_WINDOW));
                assert_eq!(usage.context_tokens, Some(context_tokens(1)));
            }
            let done = matches!(event, DriverEvent::TurnEnded { .. });
            if let DriverEvent::Tool { body, status, .. } = &event {
                kinds.push((body.kind(), *status));
            }
            if done {
                break;
            }
        }
        assert!(kinds.contains(&("exec_command".to_owned(), ItemStatus::Completed)));
        assert!(kinds.contains(&("edit_diff".to_owned(), ItemStatus::Completed)));
    }

    #[tokio::test]
    async fn interrupt_ends_the_turn_as_cancelled() {
        let mut handle = FakeProvider::new(Duration::from_millis(50))
            .start(config())
            .await
            .unwrap();
        handle.events.recv().await;
        handle.send(DriverCommand::prompt("go"));
        handle.events.recv().await;
        handle.send(DriverCommand::Interrupt);
        loop {
            if let Some(DriverEvent::TurnEnded { stop, .. }) = handle.events.recv().await {
                assert_eq!(stop, StopReason::Cancelled);
                break;
            }
        }
    }
}
