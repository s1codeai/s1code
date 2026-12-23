use super::*;

pub(super) enum Stop {
    End(StopReason),
    Failure(SystemCode, &'static str),
    Exit,
    Interrupted,
    Shutdown,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Consent {
    ByPolicy,
    Always,
}

pub(super) struct Turn<'a> {
    pub(super) profile: Profile,
    pub(super) capabilities: &'a Capabilities,
    pub(super) prompt: &'a str,
    pub(super) variant: Option<Variant>,
    pub(super) next_model: &'a mut Option<String>,
    pub(super) attachments: &'a [SavedAttachment],
    pub(super) n: u32,
    pub(super) interaction: &'a mut InteractionMode,
    pub(super) serial: u32,
    pub(super) background_command: Option<String>,
    pub(super) active_tool: Option<(String, ItemBody)>,
    pub(super) subagent: Option<String>,
    pub(super) detached: &'a mut Vec<String>,
    pub(super) context: u64,
    pub(super) cwd: &'a Path,
    pub(super) mcp: Option<&'a McpServerConfig>,
    pub(super) github_fixture: Option<std::net::SocketAddr>,
    pub(super) pace: Duration,
    pub(super) events: &'a EventSink,
    pub(super) commands: &'a mut mpsc::UnboundedReceiver<DriverCommand>,
}

pub(super) fn exec_body(
    cwd: &str,
    command: &str,
    done: Option<(i32, u64)>,
    output: CommandOutput,
) -> ItemBody {
    ItemBody::ExecCommand {
        command: command.into(),
        cwd: Some(cwd.into()),
        exit_code: done.map(|(code, _)| code),
        duration_ms: done.map(|(_, ms)| ms),
        output,
    }
}

impl Turn<'_> {
    pub(super) async fn command_input(&mut self) -> Option<DriverCommand> {
        loop {
            match self.commands.recv().await {
                Some(DriverCommand::SetInteractionMode(mode)) => *self.interaction = mode,
                Some(DriverCommand::Configure(options)) => *self.next_model = options.model,
                Some(DriverCommand::StopSubagent { key }) => {
                    super::session::stop_detached(self.detached, self.events, &key);
                }
                other => return other,
            }
        }
    }

    pub(super) fn screen(
        &mut self,
        command: Option<DriverCommand>,
    ) -> Result<Option<DriverCommand>, Stop> {
        match command {
            None | Some(DriverCommand::Shutdown) => Err(Stop::Shutdown),
            Some(DriverCommand::Interrupt) => Err(Stop::Interrupted),
            Some(DriverCommand::Prompt(prompt)) => {
                self.emit(DriverEvent::SteerRejected(prompt));
                Ok(None)
            }
            other => Ok(other),
        }
    }

    async fn next_command(&mut self) -> Result<Option<DriverCommand>, Stop> {
        let command = self.command_input().await;
        self.screen(command)
    }

    pub(super) fn key(&mut self, prefix: &str) -> String {
        self.serial += 1;
        format!("{prefix}-{}-{}", self.n, self.serial)
    }

    pub(super) fn emit(&self, event: DriverEvent) {
        match &self.subagent {
            Some(key) => self.events.subagent(key, event),
            None => self.events.emit(event),
        }
    }

    pub(super) async fn pause(&mut self) -> Result<(), Stop> {
        self.pause_for(self.pace).await
    }

    pub(super) async fn pause_for(&mut self, duration: Duration) -> Result<(), Stop> {
        let pace = if self.pace.is_zero() {
            Duration::ZERO
        } else {
            duration
        };
        let delay = async move {
            if pace.is_zero() {
                tokio::task::yield_now().await;
            } else {
                tokio::time::sleep(pace).await;
            }
        };
        tokio::pin!(delay);
        loop {
            tokio::select! {
                biased;
                _ = &mut delay => return Ok(()),
                command = self.command_input() => {
                    self.screen(command)?;
                }
            }
        }
    }

    pub(super) async fn text(
        &mut self,
        key: &str,
        channel: DeltaChannel,
        parts: &[&str],
    ) -> Result<(), Stop> {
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

    pub(super) async fn message(&mut self, text: &str) -> Result<(), Stop> {
        let key = self.key("message");
        self.text(&key, DeltaChannel::Message, &[text]).await?;
        self.generated(180, 1_500);
        Ok(())
    }

    pub(super) fn progress(&self, tasks: &[&str], done: usize) {
        let entries = tasks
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

    pub(super) async fn compact(&mut self) -> Result<(), Stop> {
        let key = self.key("compact");
        self.tool(&key, ItemStatus::Running, ItemBody::compaction());
        self.pause().await?;
        self.context = (self.context / 4).max(context_tokens(0) / 2);
        self.tool(&key, ItemStatus::Completed, ItemBody::compaction());
        Ok(())
    }

    fn generated(&self, tokens: u64, ms: u64) {
        if self.capabilities.reports_usage {
            self.events.generated(Generated::new(None, tokens, ms));
        }
    }

    pub(super) fn tool(&mut self, key: &str, status: ItemStatus, body: ItemBody) {
        self.active_tool = (!status.is_terminal()).then(|| (key.to_owned(), body.clone()));
        self.emit(DriverEvent::tool(key, status, body));
    }

    pub(super) fn tool_progress(&mut self, key: &str, body: ItemBody) {
        self.active_tool = Some((key.to_owned(), body.clone()));
        self.emit(DriverEvent::tool_progress(key, body));
    }

    pub(super) async fn run_tool(
        &mut self,
        key: &str,
        body: ItemBody,
        pause: Duration,
    ) -> Result<(), Stop> {
        self.generated(90, 600);
        self.tool(key, ItemStatus::Running, body.clone());
        self.pause_for(pause).await?;
        self.tool(key, ItemStatus::Completed, body);
        Ok(())
    }

    pub(super) fn path(&self, relative: &str) -> String {
        self.cwd.join(relative).display().to_string()
    }

    pub(super) fn exec(
        &self,
        command: &str,
        done: Option<(i32, u64)>,
        output: CommandOutput,
    ) -> ItemBody {
        exec_body(&self.cwd.display().to_string(), command, done, output)
    }

    pub(super) async fn gate(
        &mut self,
        key: &str,
        action: ActionCode,
        title: &str,
        pending: ItemBody,
        ask: Consent,
    ) -> Result<bool, Stop> {
        self.tool(key, ItemStatus::Pending, pending.clone());
        let request_key = self.key("approval");
        let path = match &pending {
            ItemBody::EditDiff { path, .. } => Some(path.clone()),
            ItemBody::ReadSearch { target, .. } => Some(target.clone()),
            _ => None,
        };
        self.emit(DriverEvent::Approval(ApprovalRequest {
            tool_key: Some(key.into()),
            title: Some(title.into()),
            command: (action == ActionCode::Execute).then(|| title.into()),
            path,
            cwd: Some(self.cwd.display().to_string()),
            offers_session: SessionScope::for_request(action, Some(title)).is_some(),
            always_ask: ask == Consent::Always,
            ..ApprovalRequest::new(request_key.clone(), action)
        }));
        let decision = loop {
            if let Some(DriverCommand::Answer {
                request_key: answered,
                decision,
            }) = self.next_command().await?
                && answered == request_key
            {
                break decision;
            }
        };
        if decision == Decision::Deny {
            self.tool(key, ItemStatus::Cancelled, pending);
            return Ok(false);
        }
        Ok(true)
    }

    pub(super) async fn ask(&mut self, question: &str) -> Result<(), Stop> {
        self.questions(vec![Question {
            id: question.into(),
            header: "Question".into(),
            question: question.into(),
            options: Vec::new(),
            multi_select: false,
        }])
        .await
    }

    pub(super) async fn questions(&mut self, questions: Vec<Question>) -> Result<(), Stop> {
        if !self.capabilities.questions {
            return Ok(());
        }
        let request_key = self.key("question");
        self.emit(DriverEvent::Question {
            request_key: request_key.clone(),
            tool_key: None,
            questions,
        });
        let answer = loop {
            if let Some(DriverCommand::AnswerQuestion {
                request_key: answered,
                answers,
            }) = self.next_command().await?
                && answered == request_key
            {
                break answers
                    .into_values()
                    .flatten()
                    .collect::<Vec<_>>()
                    .join(", ");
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
}
