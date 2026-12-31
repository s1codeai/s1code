use std::ops::ControlFlow;

use super::*;
use serde_json::json;

const DECLINED: &str = "The requested check was declined. I stopped at the approval boundary.";

#[derive(Clone, Copy)]
pub(super) struct Session(pub &'static str);

pub(super) struct Trace<'a> {
    pub(super) plan: Vec<&'a str>,
    pub(super) steps: Vec<TraceStep<'a>>,
}

pub(super) enum TraceStep<'a> {
    Message(&'a str),
    Thought(&'a str),
    Plan(usize),
    Scan {
        terms: &'a str,
        paths: Vec<&'a str>,
    },
    List(&'a str),
    Command {
        code: i32,
        ms: u64,
        command: &'a str,
        output: &'a str,
    },
    Matrix {
        ms: u64,
        command: &'a str,
        cases: Vec<&'a str>,
    },
    Edit {
        path: &'a str,
        before: &'a str,
        after: &'a str,
    },
    Create {
        path: &'a str,
        contents: String,
    },
    Diff(&'a str),
    Web {
        target: &'a str,
        text: &'a str,
    },
    Delegate {
        model: &'a str,
        title: &'a str,
        task: &'a str,
    },
    Question(&'a str),
    Approval {
        command: &'a str,
        output: &'a str,
    },
    Compact(&'a str),
}

impl Session {
    pub(super) fn normalized(self) -> String {
        self.0.replace("\r\n", "\n")
    }

    pub(super) fn parse(raw: &str) -> Option<Trace<'_>> {
        let mut blocks = raw.trim().split("\n@@ ");
        let plan = blocks.next().unwrap_or_default().lines().collect();
        let steps = blocks.map(parse_step).collect::<Option<_>>()?;
        Some(Trace { plan, steps })
    }
}

fn parse_step(block: &str) -> Option<TraceStep<'_>> {
    let (header, body) = block.split_once('\n').unwrap_or((block, ""));
    let (op, arg) = header.split_once(' ').unwrap_or((header, ""));
    Some(match op {
        "message" => TraceStep::Message(body.trim()),
        "thought" => TraceStep::Thought(body.trim()),
        "plan" => TraceStep::Plan(arg.parse().ok()?),
        "scan" => TraceStep::Scan {
            terms: arg,
            paths: body.split_whitespace().collect(),
        },
        "list" => TraceStep::List(arg),
        "command" => {
            let (code, ms, command) = command_spec(arg)?;
            TraceStep::Command {
                code,
                ms,
                command,
                output: body.trim(),
            }
        }
        "matrix" => {
            let (_, ms, command) = command_spec(arg)?;
            TraceStep::Matrix {
                ms,
                command,
                cases: body.lines().filter(|line| !line.is_empty()).collect(),
            }
        }
        "edit" => {
            let (before, after) = body.trim_end_matches('\n').split_once("\n---\n")?;
            TraceStep::Edit {
                path: arg,
                before,
                after,
            }
        }
        "create" => TraceStep::Create {
            path: arg,
            contents: if body.is_empty() {
                String::new()
            } else {
                format!("{}\n", body.trim_end_matches('\n'))
            },
        },
        "diff" => TraceStep::Diff(arg),
        "web" => TraceStep::Web {
            target: arg,
            text: body.trim(),
        },
        "delegate" => {
            let (model, title) = arg.split_once(' ')?;
            TraceStep::Delegate {
                model,
                title,
                task: body.trim(),
            }
        }
        "question" => TraceStep::Question(arg),
        "approval" => TraceStep::Approval {
            command: arg,
            output: body.trim(),
        },
        "compact" => TraceStep::Compact(body.trim()),
        _ => return None,
    })
}

fn command_spec(spec: &str) -> Option<(i32, u64, &str)> {
    let mut parts = spec.splitn(3, ' ');
    let code = parts.next()?.parse().ok()?;
    let ms = parts.next()?.parse().ok()?;
    Some((code, ms, parts.next()?))
}

fn matrix_log(cases: &[&str]) -> String {
    let mut log = format!(
        "   Compiling grove v0.1.0\n    Finished test profile [unoptimized + debuginfo]\n     Running fixture matrix\n\nrunning {} tests\n",
        cases.len()
    );
    for case in cases {
        log.push_str(&format!("test {case} ... ok\n"));
    }
    log.push_str(&format!(
        "\ntest result: ok. {} passed; 0 failed\n",
        cases.len()
    ));
    log
}

impl Turn<'_> {
    pub(super) async fn development(&mut self, session: Session) -> Result<(), Stop> {
        if sandbox::sandbox_repo(self.cwd).await.is_none() {
            return self.message(sandbox::REQUIRED).await;
        }
        let raw = session.normalized();
        let Some(trace) = Session::parse(&raw) else {
            return Err(Stop::Failure(
                SystemCode::AgentError,
                "Invalid development trace",
            ));
        };
        self.progress(&trace.plan, 0);
        if *self.interaction == InteractionMode::Plan {
            let key = self.key("proposal");
            self.tool(
                &key,
                ItemStatus::Completed,
                ItemBody::ProposedPlan {
                    text: trace
                        .plan
                        .iter()
                        .map(|step| format!("- {step}\n"))
                        .collect(),
                },
            );
            return Ok(());
        }
        for step in trace.steps {
            if self.development_step(&trace.plan, step).await?.is_break() {
                return self.development_message(DECLINED).await;
            }
        }
        self.emit(DriverEvent::GitStatus(sandbox::git_status(self.cwd).await));
        Ok(())
    }

    async fn development_step(
        &mut self,
        plan: &[&str],
        step: TraceStep<'_>,
    ) -> Result<ControlFlow<()>, Stop> {
        match step {
            TraceStep::Message(text) => self.development_message(text).await?,
            TraceStep::Thought(text) => {
                let key = self.key("thought");
                self.development_text(&key, DeltaChannel::Thought, text)
                    .await?;
            }
            TraceStep::Plan(done) => self.progress(plan, done),
            TraceStep::Scan { terms, paths } => {
                for path in paths {
                    self.development_scan(path, terms).await?;
                }
            }
            TraceStep::List(path) => {
                let result = sandbox::development_list(self.cwd, path).await;
                self.development_result(&format!("ls -la {path}"), result, 260)
                    .await?;
            }
            TraceStep::Command {
                code,
                ms,
                command,
                output,
            } => {
                let key = self.key("command");
                self.development_command(&key, command, output, code, ms)
                    .await?;
            }
            TraceStep::Matrix { ms, command, cases } => {
                let key = self.key("matrix");
                self.development_command(&key, command, &matrix_log(&cases), 0, ms)
                    .await?;
            }
            TraceStep::Edit {
                path,
                before,
                after,
            } => match sandbox::development_edit(self.cwd, path, before, after, self.n).await {
                Ok((original, updated)) => {
                    let body = self.edit(ActionCode::Edit, path, None, &original, &updated);
                    self.development_tool("edit", body, 530).await?;
                }
                Err(error) => self.development_result(path, Err(error), 290).await?,
            },
            TraceStep::Create { path, contents } => {
                match sandbox::development_write(self.cwd, path, contents.as_bytes(), self.n).await
                {
                    Ok(()) => {
                        let body = self.edit(ActionCode::Create, path, None, "", &contents);
                        self.development_tool("create", body, 760).await?;
                    }
                    Err(error) => self.development_result(path, Err(error), 290).await?,
                }
            }
            TraceStep::Diff(path) => {
                let result = sandbox::development_diff(self.cwd, path).await;
                self.development_result(&format!("git diff -- {path}"), result, 420)
                    .await?;
            }
            TraceStep::Web { target, text } => {
                let (action, tool) = if target.starts_with("https://") {
                    (ActionCode::Fetch, "web_fetch")
                } else {
                    (ActionCode::Search, "web_search")
                };
                let result = json!({"text": text, "source": "recorded fixture"});
                let body = ItemBody::generic(action, tool, Some(target.into()), Some(result));
                self.development_tool("reference", body, 1_350).await?;
            }
            TraceStep::Delegate { model, title, task } => {
                self.development_review(model, title, task).await?
            }
            TraceStep::Question(question) => self.ask(question).await?,
            TraceStep::Approval { command, output } => {
                let key = self.key("approval");
                let pending = self.exec(command, None, CommandOutput::default());
                let approved = self
                    .gate(&key, ActionCode::Execute, command, pending, Consent::Always)
                    .await?;
                if !approved {
                    return Ok(ControlFlow::Break(()));
                }
                self.development_command(&key, command, output, 0, 1_200)
                    .await?;
            }
            TraceStep::Compact(text) => {
                self.context = 72_000;
                self.development_context();
                self.pause_for(Duration::from_millis(850)).await?;
                self.context = 18_000;
                self.development_context();
                self.development_message(text).await?;
            }
        }
        Ok(ControlFlow::Continue(()))
    }

    fn development_context(&self) {
        self.emit(DriverEvent::Context(context_report(self.context)));
    }

    async fn development_scan(&mut self, path: &str, terms: &str) -> Result<(), Stop> {
        let source = match sandbox::development_read(self.cwd, path).await {
            Ok(source) => source,
            Err(error) => {
                return self
                    .development_result(&format!("cat {path}"), Err(error), 240)
                    .await;
            }
        };
        let matches: Vec<_> = source
            .lines()
            .enumerate()
            .filter(|(_, line)| terms.split('|').any(|term| line.contains(term)))
            .collect();
        let key = self.key("thought");
        let lens = if let Some((line, excerpt)) = matches.first() {
            format!(
                "Check {path} at line {} against this pass's search for {terms}. The first relevant line is `{}`.",
                line + 1,
                excerpt.trim()
            )
        } else {
            format!(
                "{path} has no direct reference to {terms}. Read the surrounding contract before deciding whether this is an indirect caller or merely fixture data."
            )
        };
        self.development_text(&key, DeltaChannel::Thought, &lens)
            .await?;
        let key = self.key("search");
        let count = source.lines().count();
        let (command, output) = if matches.is_empty() {
            (format!("wc -l {path}"), format!("{count:>8} {path}"))
        } else {
            let output = matches
                .iter()
                .map(|(line, text)| format!("{}:{text}", line + 1))
                .collect::<Vec<_>>()
                .join("\n");
            (format!("rg -n '{terms}' {path}"), output)
        };
        self.development_command(&key, &command, &output, 0, 240)
            .await?;
        let key = self.key("read");
        let (command, output) = if count <= 12 {
            (format!("cat {path}"), source.clone())
        } else if path.ends_with(".rs") {
            let numbered = source
                .lines()
                .enumerate()
                .map(|(line, text)| format!("{:>4}  {text}", line + 1))
                .collect::<Vec<_>>()
                .join("\n");
            (format!("nl -ba {path}"), numbered)
        } else {
            (
                format!("sed -n '1,160p' {path}"),
                source.lines().take(160).collect::<Vec<_>>().join("\n"),
            )
        };
        self.development_command(&key, &command, &output, 0, 410)
            .await?;
        let location = self.path(path);
        self.development_tool(
            "inspect",
            ItemBody::ReadSearch {
                viewed_image_path: None,
                action: ActionCode::Read,
                target: location.clone(),
                locations: vec![Location {
                    path: location,
                    line: matches.first().map(|(line, _)| (*line + 1) as u32),
                }],
                lines: Some(source.lines().count() as u32),
                matches: None,
                files: Some(1),
                preview: Some(source.chars().take(4000).collect()),
            },
            200,
        )
        .await
    }

    pub(super) async fn development_result(
        &mut self,
        command: &str,
        result: std::io::Result<String>,
        ms: u64,
    ) -> Result<(), Stop> {
        let (output, code) = match result {
            Ok(output) => (output, 0),
            Err(error) => (error.to_string(), 1),
        };
        let key = self.key("command");
        self.development_command(&key, command, &output, code, ms)
            .await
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
        self.run_tool(&key, body, Duration::from_millis(ms)).await
    }

    async fn development_command(
        &mut self,
        key: &str,
        command: &str,
        output: &str,
        code: i32,
        ms: u64,
    ) -> Result<(), Stop> {
        self.tool(
            key,
            ItemStatus::Running,
            self.exec(command, None, CommandOutput::default()),
        );
        self.pause_for(Duration::from_millis(ms / 2)).await?;
        let middle = output.find('\n').unwrap_or(output.len());
        self.tool_progress(key, self.exec(command, None, from_text(&output[..middle])));
        self.pause_for(Duration::from_millis(ms - ms / 2)).await?;
        let status = if code == 0 {
            ItemStatus::Completed
        } else {
            ItemStatus::Failed
        };
        self.tool(
            key,
            status,
            self.exec(command, Some((code, ms)), from_text(output)),
        );
        Ok(())
    }
}
