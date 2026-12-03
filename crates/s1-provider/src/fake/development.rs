use super::*;
use s1_protocol::ids::TaskId;
use s1_protocol::item::{ContextResetReason, DelegationStatus, SystemCode};

#[derive(Clone, Copy)]
pub(super) enum Session {
    Feature,
    Recovery,
    Docs,
    Report,
}

struct Brief {
    title: &'static str,
    concern: &'static str,
    review: &'static str,
    finding: &'static str,
    path: &'static str,
    before: &'static str,
    after: &'static str,
    test: &'static str,
    wrap_up: &'static str,
}

impl Session {
    fn brief(self) -> Brief {
        match self {
            Self::Feature => Brief {
                title: "Preserve source locations during normalization",
                concern: "The CLI displays trimmed fields, but diagnostic columns must still refer to the original line.",
                review: "Trace parser callers and check whether normalization shifts diagnostic offsets.",
                finding: "Keep a separate original slice. Compute the column before trimming.",
                path: "src/parser.rs",
                before: "let value = raw.trim();\nlet column = 1;\n",
                after: "let value = raw.trim();\nlet column = raw.len() - raw.trim_start().len() + 1;\n",
                test: "cargo test --test parser",
                wrap_up: "The parser keeps the original source slice beside the normalized fields. Callers can display the shorter value and still highlight the correct input column.",
            },
            Self::Recovery => Brief {
                title: "Reproduce the empty-value regression",
                concern: "The first test session lost its context. A fresh run should show whether a present but empty value still reaches the caller.",
                review: "Compare absent and empty values across the parser and CLI boundary.",
                finding: "Presence is determined by the separator. An empty string remains a valid value.",
                path: "src/parser.rs",
                before: "let (key, value) = line.split_once('=')?;\nif value.is_empty() { return None; }\n",
                after: "let (key, value) = line.split_once('=')?;\n",
                test: "cargo test --test parser",
                wrap_up: "The resumed run reproduced the failure against the original fixture. Removing the empty-value check restored the distinction between an empty field and a missing separator.",
            },
            Self::Docs => Brief {
                title: "Audit the parser reference against the tests",
                concern: "The quickstart implies that whitespace and empty values are discarded. The reference needs examples derived from the actual parser cases.",
                review: "Audit the quickstart and reference for examples that disagree with the parser.",
                finding: "Describe missing separators and empty values independently, then show a padded key.",
                path: "docs/parser.md",
                before: "Empty values are ignored.\n",
                after: "A missing separator rejects the record.\nAn empty value after the separator is valid.\n",
                test: "cargo test --doc",
                wrap_up: "The reference now leads with the common key-value example and follows it with the empty-value and missing-separator cases. The two latter examples explain the boundary without introducing extra syntax.",
            },
            Self::Report => Brief {
                title: "Keep diagnostics readable at narrow widths",
                concern: "Long input excerpts push the report status outside its card. The full input should remain available in the diagnostic detail.",
                review: "Check the report with padded, empty and long input at desktop and narrow widths.",
                finding: "Let the excerpt wrap. Keep the title and source location on separate lines.",
                path: "docs/report.html",
                before: "<pre class=\"excerpt\">name = oak</pre>\n",
                after: "<pre class=\"excerpt\" style=\"white-space: pre-wrap; overflow-wrap: anywhere\">name = oak</pre>\n",
                test: "cargo test --test report",
                wrap_up: "Long excerpts can wrap inside the report card. The heading and source location remain visible at narrow widths, and the full source line stays available for copying.",
            },
        }
    }
}

impl Turn<'_> {
    pub(super) async fn development(&mut self, session: Session) -> Result<(), Stop> {
        let brief = session.brief();
        let plan = [
            "Inspect the fixture and its callers",
            brief.title,
            "Run focused checks and review the result",
        ];
        let thought = self.key("thought");
        self.development_text(&thought, DeltaChannel::Thought, brief.concern)
            .await?;
        self.progress(&plan, 0);
        if matches!(session, Session::Recovery) {
            let key = self.key("resume");
            self.tool(
                &key,
                ItemStatus::Completed,
                ItemBody::ContextReset {
                    reason: ContextResetReason::ResumeFailed,
                },
                true,
            );
            let key = self.key("runner");
            let mut body = ItemBody::system(SystemCode::AgentError);
            if let ItemBody::System { params, .. } = &mut body {
                params.insert(
                    "detail".into(),
                    "The previous test runner disconnected.".into(),
                );
            }
            self.tool(&key, ItemStatus::Failed, body, true);
        }
        for (action, path, preview) in [
            (
                ActionCode::List,
                ".",
                "Cargo.toml\nREADME.md\ndocs/\nfixture/\nsrc/\ntests/",
            ),
            (
                ActionCode::List,
                "fixture",
                "basic.env\nempty.env\npadded.env\nlong.env",
            ),
            (
                ActionCode::Read,
                "Cargo.toml",
                "[package]\nname = \"parser-sandbox\"\nedition = \"2021\"",
            ),
            (
                ActionCode::Read,
                "README.md",
                "# Parser sandbox\nParse one key=value pair per line.",
            ),
            (
                ActionCode::Search,
                "src",
                "src/parser.rs:8: line.split_once('=')\nsrc/main.rs:17: parse_line(line)",
            ),
            (ActionCode::Read, "src/parser.rs", PARSER_AFTER),
            (
                ActionCode::Read,
                "tests/parser.rs",
                "assert_eq!(parse_line(\"  name = oak  \"), Some((\"name\", \"oak\")));",
            ),
            (ActionCode::Read, "fixture/basic.env", "name=oak"),
            (ActionCode::Read, "fixture/padded.env", "  name = oak  "),
            (ActionCode::Read, "fixture/empty.env", "name="),
            (
                ActionCode::Read,
                "fixture/long.env",
                "description=A field containing several words and enough text to wrap on a narrow display",
            ),
            (ActionCode::Read, brief.path, brief.before),
        ] {
            self.development_tool(
                "inspect",
                ItemBody::ReadSearch {
                    action,
                    target: self.path(path),
                    locations: vec![Location {
                        path: self.path(path),
                        line: None,
                    }],
                    lines: (action == ActionCode::Read).then(|| preview.lines().count() as u32),
                    matches: (action == ActionCode::Search).then_some(2),
                    files: (action == ActionCode::Search).then_some(2),
                    preview: Some(preview.into()),
                },
                150,
            )
            .await?;
        }
        let task = self.key("review");
        let delegation = |task_status, conclusion| ItemBody::Delegation {
            task_id: TaskId::from_raw(task.clone()),
            child_thread_id: None,
            agent_id: "fake".into(),
            task: brief.review.into(),
            task_status,
            conclusion,
        };
        self.tool(
            &task,
            ItemStatus::Running,
            delegation(DelegationStatus::Running, None),
            true,
        );
        for (action, tool, target, result) in [
            (
                ActionCode::Search,
                "web_search",
                "Rust str split_once trim examples",
                "Checked how split_once represents a present separator with an empty suffix.",
            ),
            (
                ActionCode::Fetch,
                "web_fetch",
                "https://doc.rust-lang.org/std/primitive.str.html#method.split_once",
                "Returns the prefix and suffix as slices of the original string.",
            ),
        ] {
            self.development_tool(
                "reference",
                ItemBody::Generic {
                    action,
                    tool: tool.into(),
                    target: Some(target.into()),
                    result: Some(serde_json::json!({ "summary": result })),
                },
                320,
            )
            .await?;
        }
        self.development_message(brief.concern).await?;
        self.tool(
            &task,
            ItemStatus::Completed,
            delegation(DelegationStatus::Completed, Some(brief.finding.into())),
            true,
        );

        self.progress(&plan, 1);
        let proposal = self.key("proposal");
        self.tool(&proposal, ItemStatus::Completed, ItemBody::ProposedPlan {
            text: format!("## {}\n\n1. Capture the behavior in the fixture.\n2. Update `{}`.\n3. Run `{}` and review the adjacent cases.", brief.title, brief.path, brief.test),
        }, true);
        if *self.interaction == InteractionMode::Plan {
            return Ok(());
        }
        if matches!(session, Session::Docs) {
            self.ask("Should the guide include the empty-value example in the quickstart too?")
                .await?;
        }
        let test_key = self.key("baseline");
        if matches!(session, Session::Recovery) {
            let pending = ItemBody::ExecCommand {
                command: brief.test.into(),
                cwd: Some(self.cwd.display().to_string()),
                exit_code: None,
                duration_ms: None,
                output: CommandOutput::default(),
            };
            self.tool(&test_key, ItemStatus::Pending, pending.clone(), true);
            if self
                .approval(&test_key, ActionCode::Execute, brief.test, None, true)
                .await?
                == Decision::Deny
            {
                self.tool(&test_key, ItemStatus::Cancelled, pending, true);
                return self
                    .development_message(
                        "The baseline command was denied. I stopped before making changes.",
                    )
                    .await;
            }
        }
        let baseline = if matches!(session, Session::Recovery | Session::Feature) {
            101
        } else {
            0
        };
        self.development_command(&test_key, brief.test, brief.concern, baseline, 940)
            .await?;
        if baseline != 0 {
            self.development_message(&format!(
                "The baseline reproduced the failure. {}",
                brief.finding
            ))
            .await?;
        }
        self.development_tool(
            "edit",
            self.edit(
                ActionCode::Edit,
                brief.path,
                None,
                brief.before,
                brief.after,
            ),
            340,
        )
        .await?;

        self.progress(&plan, 2);
        let cases = [
            "basic",
            "padded_key",
            "padded_value",
            "empty_value",
            "missing_separator",
            "duplicate_key",
            "utf8_key",
            "utf8_value",
            "whitespace_only",
            "long_value",
            "trailing_newline",
            "crlf",
        ];
        let mut output = String::new();
        output.push_str("running fixture matrix\n");
        for group in [
            "parser",
            "cli",
            "diagnostics",
            "examples",
            "report",
            "integration",
        ] {
            for case in cases {
                output.push_str(&format!("test {group}::{case} ... ok\n"));
            }
        }
        output.push_str("\ntest result: ok. 72 passed; 0 failed\n");
        let key = self.key("test");
        self.development_command(&key, "cargo test --workspace", &output, 0, 2_450)
            .await?;
        let key = self.key("diff");
        self.development_command(&key, "git diff --check", "", 0, 410)
            .await?;
        self.progress(&plan, 3);
        self.development_message(&format!(r#"## {}

Updated [`{}`]({}). {}

### What the fixtures establish

| Fixture | Expected behavior |
| --- | --- |
| `name=oak` | The parser returns one record and the CLI prints its value. |
| `  name = oak  ` | Normalization trims the fields while the diagnostic excerpt preserves the original input. |
| `name=` | The separator is present, so the value can be empty. |
| `name` | The record is rejected and the diagnostic points to the input line. |

The initial focused run isolated the behavior before the workspace run exercised it through the parser, CLI, diagnostic and report boundaries. The assertions compare the parsed fields separately from the excerpt shown to the reader. That distinction matters for padded input because a test that compares only the final value can pass even when the report points to the wrong source column.

The [Rust string reference](https://doc.rust-lang.org/std/primitive.str.html#method.split_once) documents the underlying split. The local fixture matrix also checks CRLF input and Unicode fields, which are easy to miss when the only example is a short ASCII pair.

### Report excerpt

```html
<section aria-labelledby="diagnostic-heading">
  <h2 id="diagnostic-heading">Parser diagnostic</h2>
  <p>fixture/padded.env · line 1</p>
  <pre class="excerpt">  name = oak  </pre>
</section>
```

The excerpt keeps the source spelling intact. It can wrap inside a narrow card while the heading and source location stay visible. The plain-text CLI still has a copyable representation of the same record, so a reader can paste the input back into a fixture without reconstructing the whitespace from the normalized fields.

### Verification

- `{}` established the baseline.
- `cargo test --workspace` passed all 72 cases.
- `git diff --check` passed.
"#, brief.title, brief.path, brief.path, brief.wrap_up, brief.test)).await
    }

    async fn development_text(
        &mut self,
        key: &str,
        channel: DeltaChannel,
        text: &str,
    ) -> Result<(), Stop> {
        const CHARS_PER_DELTA: usize = 24;
        const DELTA_INTERVAL: Duration = Duration::from_millis(100);
        let mut start = 0;
        for (end, _) in text
            .char_indices()
            .skip(CHARS_PER_DELTA)
            .step_by(CHARS_PER_DELTA)
        {
            self.emit(DriverEvent::Text {
                key: key.into(),
                channel,
                delta: text[start..end].into(),
            });
            self.pause_for(DELTA_INTERVAL).await?;
            start = end;
        }
        self.emit(DriverEvent::Text {
            key: key.into(),
            channel,
            delta: text[start..].into(),
        });
        self.emit(DriverEvent::TextDone {
            key: key.into(),
            channel,
            text: Some(text.into()),
        });
        Ok(())
    }

    async fn development_message(&mut self, text: &str) -> Result<(), Stop> {
        let key = self.key("message");
        self.development_text(&key, DeltaChannel::Message, text)
            .await
    }

    async fn development_tool(
        &mut self,
        prefix: &str,
        body: ItemBody,
        ms: u64,
    ) -> Result<(), Stop> {
        let key = self.key(prefix);
        self.tool(&key, ItemStatus::Running, body.clone(), true);
        self.pause_for(Duration::from_millis(ms)).await?;
        self.tool(&key, ItemStatus::Completed, body, true);
        Ok(())
    }

    async fn development_command(
        &mut self,
        key: &str,
        command: &str,
        output: &str,
        code: i32,
        ms: u64,
    ) -> Result<(), Stop> {
        let cwd = self.cwd.display().to_string();
        let body = |result, output| ItemBody::ExecCommand {
            command: command.into(),
            cwd: Some(cwd.clone()),
            exit_code: result,
            duration_ms: result.map(|_| ms),
            output,
        };
        self.tool(
            key,
            ItemStatus::Running,
            body(None, Default::default()),
            true,
        );
        self.pause_for(Duration::from_millis(ms / 2)).await?;
        let middle = output.find('\n').unwrap_or(output.len());
        self.tool(
            key,
            ItemStatus::Running,
            body(None, from_text(&output[..middle])),
            false,
        );
        self.pause_for(Duration::from_millis(ms - ms / 2)).await?;
        let status = if code == 0 {
            ItemStatus::Completed
        } else {
            ItemStatus::Failed
        };
        self.tool(key, status, body(Some(code), from_text(output)), true);
        Ok(())
    }
}
