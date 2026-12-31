use std::path::Path;
use std::sync::Arc;

use s1_protocol::item::{ItemBody, ItemStatus};
use s1_provider::{EventSink, HeadTail};
use serde_json::Value;
use tokio::task::JoinSet;

use super::{Background, Running, Target};
use crate::http::{Client, location_query};

#[derive(Clone, Default)]
pub(super) struct ShellOutput {
    cursor: u64,
    text: HeadTail,
}

pub(crate) struct ShellRead {
    id: String,
    key: String,
    start: u64,
    output: ShellOutput,
}

impl Running {
    fn read(&self) -> Option<ShellRead> {
        (self.target == Target::Shell).then_some(())?;
        Some(ShellRead {
            id: self.task.task_id.clone(),
            key: self.task.tool_key.clone()?,
            start: self.output.cursor,
            output: self.output.clone(),
        })
    }

    pub(super) async fn refresh(&mut self, client: &Client, cwd: &Path) {
        if let Some(read) = self.read()
            && let Ok(final_read) = tokio::time::timeout(
                std::time::Duration::from_secs(2),
                read.fetch(client, cwd, true),
            )
            .await
        {
            self.output = final_read.output;
        }
    }

    pub(super) fn emit(&self, events: &EventSink, status: ItemStatus, exit_code: Option<i32>) {
        let (Some(key), Some(command)) = (&self.task.tool_key, &self.task.command) else {
            return;
        };
        events.tool(
            key,
            status,
            ItemBody::ExecCommand {
                command: command.clone(),
                cwd: None,
                exit_code,
                duration_ms: None,
                output: self.output.text.to_output(),
            },
        );
    }
}

impl ShellRead {
    async fn fetch(mut self, client: &Client, cwd: &Path, settled: bool) -> Self {
        let path = location_query(&format!("/api/shell/{}/output", self.id), cwd);
        for _ in 0..if settled { 5 } else { 4 } {
            let cursor = self.output.cursor;
            let Ok((status, value)) = client
                .get_json(&format!("{path}&cursor={cursor}&limit=65536"))
                .await
            else {
                break;
            };
            let data = &value["data"];
            let (Some(next), Some(size), Some(chunk)) = (
                data["cursor"].as_u64(),
                data["size"].as_u64(),
                data["output"].as_str(),
            ) else {
                break;
            };
            if !status.is_success() || next <= cursor {
                break;
            }
            self.output.cursor = next;
            self.output.text.push_str(chunk);
            if next >= size {
                break;
            }
            if settled && size - next > 262144 {
                self.output.cursor = size - 262144;
                self.output.text = HeadTail::default();
            }
        }
        self
    }
}

impl Background {
    pub(crate) fn has_shells(&self) -> bool {
        self.tasks.values().any(|job| job.target == Target::Shell)
    }

    pub(crate) fn emit_running_shell(&self, events: &EventSink, key: &str, data: &Value) -> bool {
        let Some(job) = data["metadata"]["shellID"]
            .as_str()
            .and_then(|id| self.tasks.get(id))
            .filter(|job| job.task.tool_key.as_deref() == Some(key) && job.task.command.is_some())
        else {
            return false;
        };
        job.emit(events, ItemStatus::Running, None);
        true
    }

    pub(crate) fn read_shells(&self, client: &Client, cwd: &Path, reads: &mut JoinSet<ShellRead>) {
        let permits = Arc::new(tokio::sync::Semaphore::new(4));
        for read in self.tasks.values().filter_map(Running::read) {
            let client = client.clone();
            let cwd = cwd.to_owned();
            let permits = permits.clone();
            reads.spawn(async move {
                let _permit = permits.acquire().await;
                read.fetch(&client, &cwd, false).await
            });
        }
    }

    pub(crate) fn apply_output(&mut self, read: ShellRead, events: &EventSink) {
        if let Some(job) = self.tasks.get_mut(&read.id)
            && job.task.tool_key.as_deref() == Some(&read.key)
            && job.output.cursor == read.start
            && read.output.cursor > read.start
        {
            job.output = read.output;
            job.emit(events, ItemStatus::Running, None);
        }
    }

    pub(crate) async fn finish_shell(
        &mut self,
        client: &Client,
        cwd: &Path,
        events: &EventSink,
        id: &str,
        data: &Value,
        deleted: bool,
    ) {
        let Some(job) = self.tasks.get_mut(id) else {
            return;
        };
        if job.target != Target::Shell {
            return;
        }
        if !deleted {
            job.refresh(client, cwd).await;
        }
        let exit_code = data["exit"]
            .as_i64()
            .and_then(|exit| i32::try_from(exit).ok());
        let status = if deleted || data["status"] == "killed" {
            ItemStatus::Cancelled
        } else if exit_code == Some(0) {
            ItemStatus::Completed
        } else {
            ItemStatus::Failed
        };
        job.emit(events, status, exit_code);
    }
}
