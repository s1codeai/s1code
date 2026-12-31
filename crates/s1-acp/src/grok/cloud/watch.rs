use std::time::Duration;

use s1_provider::BoxFuture;
use s1_provider::json::str_of;
use serde_json::{Value, json};

use super::{Cli, Failure, Pace};

const MAX_FAILED_READS: u32 = 10;

type Reading = Result<Option<Value>, Failure>;

pub(crate) enum Verdict {
    Working,
    Over(Value),
    Lost,
}

pub(crate) struct Watch {
    cli: Cli,
    agent: String,
    pace: Pace,
    settles: bool,
    ended: bool,
    failed: u32,
    delay: Duration,
    pending: Option<BoxFuture<Reading>>,
}

impl Watch {
    pub(super) fn new(cli: Cli, agent: &str, pace: Pace) -> Self {
        Self {
            cli,
            agent: agent.to_owned(),
            pace,
            settles: false,
            ended: false,
            failed: 0,
            delay: pace.check,
            pending: None,
        }
    }

    pub(crate) fn begin(&mut self) {
        self.restart(false, self.pace.check);
    }

    pub(crate) fn settle(&mut self, delay: Duration) {
        self.restart(true, delay);
    }

    pub(crate) fn settle_soon(&mut self) {
        self.settle(self.pace.retry);
    }

    fn restart(&mut self, settles: bool, delay: Duration) {
        self.settles = settles;
        self.ended = false;
        self.failed = 0;
        self.delay = delay;
        self.pending = None;
    }

    pub(crate) async fn next(&mut self) -> Verdict {
        let reading = self
            .pending
            .get_or_insert_with(|| Box::pin(read(self.cli.clone(), self.agent.clone(), self.delay)))
            .await;
        self.pending = None;
        self.delay = self.pace.retry;
        match reading {
            Err(failure) => {
                self.failed += 1;
                tracing::warn!(agent = %self.agent, ?failure, "cloud agent status read failed");
                if self.failed < MAX_FAILED_READS {
                    return Verdict::Working;
                }
                Verdict::Lost
            }
            Ok(None) => {
                self.settles = false;
                self.ended = false;
                self.failed = 0;
                self.delay = self.pace.check;
                Verdict::Working
            }
            Ok(Some(result)) if self.settles => Verdict::Over(result),
            Ok(Some(_)) if self.ended => Verdict::Lost,
            Ok(Some(_)) => {
                self.ended = true;
                Verdict::Working
            }
        }
    }
}

async fn read(cli: Cli, agent: String, delay: Duration) -> Reading {
    tokio::time::sleep(delay).await;
    cli.state(&agent).await.map(|state| result(&state))
}

fn result(state: &Value) -> Option<Value> {
    if state["isKilled"] == true {
        return Some(json!({"stopReason": "cancelled"}));
    }
    let detail = match str_of(state, "status") {
        Some("CREATING" | "RUNNING") => return None,
        Some("FINISHED") => return Some(json!({"stopReason": "end_turn"})),
        Some(status) => format!("The cloud agent ended with status {status}"),
        None => "The cloud agent reported no status".to_owned(),
    };
    Some(json!({"error": {"message": detail}}))
}
