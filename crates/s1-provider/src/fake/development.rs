use super::*;
use serde_json::json;

#[derive(Clone, Copy)]
pub(super) struct Session(pub &'static str);

impl Turn<'_> {
    pub(super) async fn development(&mut self, session: Session) -> Result<(), Stop> {
        if sandbox::sandbox_repo(self.cwd).await.is_none() {
            return self
                .message(
                    "Open a repository created by scripts/sandbox-repo.sh to run this scenario.",
                )
                .await;
        }
        let mut blocks = session.0.trim().split("\n@@ ");
        let plan: Vec<_> = blocks.next().unwrap_or_default().lines().collect();
        self.progress(&plan, 0);
        if *self.interaction == InteractionMode::Plan {
            let key = self.key("proposal");
            self.tool(
                &key,
                ItemStatus::Completed,
                ItemBody::ProposedPlan {
                    text: plan.iter().map(|step| format!("- {step}\n")).collect(),
                },
                true,
            );
            return Ok(());
        }
        for block in blocks {
            let (header, body) = block.split_once('\n').unwrap_or((block, ""));
            let (op, arg) = header.split_once(' ').unwrap_or((header, ""));
            match op {
                "message" => self.development_message(body.trim()).await?,
                "thought" => {
                    let key = self.key("thought");
                    self.development_text(&key, DeltaChannel::Thought, body.trim())
                        .await?;
                }
                "plan" => self.progress(&plan, arg.parse().expect("valid plan index")),
                "scan" => {
                    for path in body.split_whitespace() {
                        self.development_scan(path, arg).await?;
                    }
                }
                "list" => {
                    let result = sandbox::development_list(self.cwd, arg).await;
                    self.development_result(&format!("ls -la {arg}"), result, 260)
                        .await?;
                }
                "command" => {
                    let (code, ms, command) = command_spec(arg);
                    let key = self.key("command");
                    self.development_command(&key, command, body.trim(), code, ms)
                        .await?;
                }
                "matrix" => {
                    let (_, ms, command) = command_spec(arg);
                    let cases: Vec<_> = body.lines().filter(|line| !line.is_empty()).collect();
                    let mut log = format!(
                        "   Compiling grove v0.1.0\n    Finished test profile [unoptimized + debuginfo]\n     Running fixture matrix\n\nrunning {} tests\n",
                        cases.len()
                    );
                    for case in &cases {
                        log.push_str(&format!("test {case} ... ok\n"));
                    }
                    log.push_str(&format!(
                        "\ntest result: ok. {} passed; 0 failed\n",
                        cases.len()
                    ));
                    let key = self.key("matrix");
                    self.development_command(&key, command, &log, 0, ms).await?;
                }
                "edit" => {
                    let (before, after) = body
                        .trim_end_matches('\n')
                        .split_once("\n---\n")
                        .expect("valid edit");
                    match sandbox::development_edit(self.cwd, arg, before, after, self.n).await {
                        Ok((original, updated)) => {
                            self.development_tool(
                                "edit",
                                self.edit(ActionCode::Edit, arg, None, &original, &updated),
                                530,
                            )
                            .await?;
                        }
                        Err(error) => self.development_result(arg, Err(error), 290).await?,
                    }
                }
                "create" => {
                    let updated = if body.is_empty() {
                        String::new()
                    } else {
                        format!("{}\n", body.trim_end_matches('\n'))
                    };
                    match sandbox::development_write(self.cwd, arg, updated.as_bytes(), self.n)
                        .await
                    {
                        Ok(()) => {
                            self.development_tool(
                                "create",
                                self.edit(ActionCode::Create, arg, None, "", &updated),
                                760,
                            )
                            .await?
                        }
                        Err(error) => self.development_result(arg, Err(error), 290).await?,
                    }
                }
                "diff" => {
                    let result = sandbox::development_diff(self.cwd, arg).await;
                    self.development_result(&format!("git diff -- {arg}"), result, 420)
                        .await?;
                }
                "web" => {
                    let (action, tool) = if arg.starts_with("https://") {
                        (ActionCode::Fetch, "web_fetch")
                    } else {
                        (ActionCode::Search, "web_search")
                    };
                    self.development_tool(
                        "reference",
                        ItemBody::Generic {
                            viewed_image_path: None,
                            action,
                            tool: tool.into(),
                            target: Some(arg.into()),
                            result: Some(
                                json!({"text": body.trim(), "source": "recorded fixture"}),
                            ),
                        },
                        1_350,
                    )
                    .await?;
                }
                "delegate" => {
                    let (model, title) = arg.split_once(' ').expect("valid delegation");
                    self.development_review(model, title, body.trim()).await?;
                }
                "question" => self.ask(arg).await?,
                "approval" => {
                    let key = self.key("approval");
                    let pending = ItemBody::ExecCommand {
                        command: arg.into(),
                        cwd: Some(self.cwd.display().to_string()),
                        exit_code: None,
                        duration_ms: None,
                        output: Default::default(),
                    };
                    self.tool(&key, ItemStatus::Pending, pending.clone(), true);
                    if self
                        .approval(&key, ActionCode::Execute, arg, None, true)
                        .await?
                        == Decision::Deny
                    {
                        self.tool(&key, ItemStatus::Cancelled, pending, true);
                        return self.development_message("The requested check was declined. I stopped at the approval boundary.").await;
                    }
                    self.development_command(&key, arg, body.trim(), 0, 1_200)
                        .await?;
                }
                "compact" => {
                    self.context = 72_000;
                    self.development_context();
                    self.pause_for(Duration::from_millis(850)).await?;
                    self.context = 18_000;
                    self.development_context();
                    self.development_message(body.trim()).await?;
                }
                _ => unreachable!("unknown development step {op}"),
            }
        }
        self.emit(DriverEvent::GitStatus(sandbox::git_status(self.cwd).await));
        Ok(())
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

fn command_spec(spec: &str) -> (i32, u64, &str) {
    let mut parts = spec.splitn(3, ' ');
    let code = parts
        .next()
        .and_then(|s| s.parse().ok())
        .expect("valid exit code");
    let ms = parts
        .next()
        .and_then(|s| s.parse().ok())
        .expect("valid command duration");
    (code, ms, parts.next().expect("command text"))
}
