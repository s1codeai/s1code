use std::collections::{BTreeMap, HashSet};
use std::path::Path;

use http::{Method, StatusCode};
use s1_protocol::task::BackgroundKind;
use s1_provider::json::{owned_text_of, str_of};
use s1_provider::{BackgroundTask, DriverEvent, EventSink};
use serde_json::Value;

use crate::http::{Client, location_query, read_location};

mod output;
pub(super) use output::ShellRead;

#[derive(Clone, PartialEq, Eq)]
enum Target {
    Shell,
    Child(String),
    Job(String),
    Unidentified,
}

#[derive(Clone)]
struct Running {
    task: BackgroundTask,
    owner: String,
    target: Target,
    inventory_only: bool,
    output: output::ShellOutput,
}

#[derive(Default)]
pub(crate) struct Background {
    tasks: BTreeMap<String, Running>,
    published: Vec<BackgroundTask>,
    early_ends: HashSet<String>,
}

impl Background {
    fn track(
        &mut self,
        id: &str,
        owner: &str,
        kind: BackgroundKind,
        label: Option<String>,
        command: Option<String>,
        target: Target,
    ) {
        if self.early_ends.contains(id)
            || matches!(&target, Target::Child(id) if self.early_ends.contains(id))
        {
            return;
        }
        let previous = self.tasks.remove(id);
        let task = BackgroundTask {
            task_id: id.to_owned(),
            tool_key: previous
                .as_ref()
                .and_then(|job| job.task.tool_key.clone())
                .or_else(|| (target == Target::Shell).then(|| id.to_owned())),
            kind,
            description: label,
            command: command.or_else(|| previous.as_ref()?.task.command.clone()),
            auto_awaited: false,
            scheduled_at: None,
        };
        self.tasks.insert(
            id.to_owned(),
            Running {
                task,
                owner: owner.to_owned(),
                target,
                inventory_only: false,
                output: previous.map(|job| job.output).unwrap_or_default(),
            },
        );
    }

    pub fn tool(&mut self, event: &str, data: &Value, name: &str, input: &Value, owner: &str) {
        let Some(id) = str_of(data, "id") else { return };
        let meta = &data["metadata"];
        if event == "session.tool.failed" {
            self.tasks.remove(id);
            return;
        }
        if matches!(name, "subagent" | "task") || (name != "shell" && self.tasks.contains_key(id)) {
            if event == "session.tool.success" && meta["status"] != "running" {
                self.tasks.remove(id);
                return;
            }
            let child = owned_text_of(meta, "sessionID");
            let target = child
                .map(Target::Child)
                .or_else(|| owned_text_of(meta, "jobID").map(Target::Job))
                .or_else(|| self.tasks.get(id).map(|running| running.target.clone()))
                .unwrap_or(Target::Unidentified);
            if input["background"] == true
                || meta["status"] == "running"
                || self.tasks.contains_key(id)
            {
                let label = owned_text_of(input, "description")
                    .or_else(|| self.tasks.get(id)?.task.description.clone());
                let kind = if matches!(target, Target::Child(_)) {
                    BackgroundKind::Subagent
                } else {
                    BackgroundKind::BackgroundTask
                };
                if matches!(target, Target::Child(_)) {
                    self.tasks
                        .retain(|_, job| !(job.inventory_only && job.target == target));
                }
                self.track(id, owner, kind, label, None, target);
            }
            return;
        }
        if event != "session.tool.success" {
            return;
        }
        if name == "shell"
            && let Some(shell) = str_of(meta, "shellID")
            && meta["exit"].is_null()
            && meta["signal"].is_null()
            && meta["timeout"] != true
        {
            let command = owned_text_of(input, "command");
            let label = owned_text_of(input, "description").or_else(|| command.clone());
            self.track(
                shell,
                owner,
                BackgroundKind::Command,
                label,
                command,
                Target::Shell,
            );
            if let Some(job) = self.tasks.get_mut(shell) {
                job.task.tool_key = Some(id.to_owned());
            }
        }
        if name == "experimental_image_generate"
            && let Some(job) = str_of(meta, "jobID")
        {
            self.track(
                job,
                owner,
                BackgroundKind::BackgroundTask,
                owned_text_of(input, "prompt").or_else(|| owned_text_of(meta, "model")),
                None,
                Target::Job(job.into()),
            );
        }
    }

    pub fn ended(&mut self, id: &str, busy: bool) {
        if self.tasks.remove(id).is_none() && busy {
            self.early_ends.insert(id.to_owned());
        }
    }

    pub fn report(&mut self, item: &Value, owner: &str, busy: bool) {
        if item["type"] != "synthetic" {
            return;
        }
        let meta = &item["payload"]["metadata"];
        match str_of(meta, "source") {
            Some("shell") => {
                if let Some(id) = str_of(meta, "shellID") {
                    self.ended(id, busy);
                }
            }
            Some("experimental_image_generate")
                if matches!(
                    str_of(meta, "state"),
                    Some("completed" | "error" | "cancelled")
                ) =>
            {
                if let Some(id) = str_of(meta, "jobID") {
                    self.ended(id, busy);
                }
            }
            Some("subagent") => {
                if let Some(child) = str_of(meta, "childID") {
                    let id = self
                        .tasks
                        .iter()
                        .find(|(_, job)| {
                            job.owner == owner
                                && matches!(&job.target, Target::Child(id) if id == child)
                        })
                        .map(|(id, _)| id.clone());
                    if let Some(id) = id {
                        self.ended(&id, busy);
                    } else if busy {
                        self.early_ends.insert(child.to_owned());
                    }
                }
            }
            _ => {}
        }
    }

    pub fn publish(&mut self, events: &EventSink, busy: bool) {
        let tasks: Vec<_> = if busy {
            self.published
                .iter()
                .filter_map(|task| self.tasks.get(&task.task_id).map(|job| job.task.clone()))
                .collect()
        } else {
            self.tasks.values().map(|job| job.task.clone()).collect()
        };
        if tasks != self.published {
            self.published.clone_from(&tasks);
            events.emit(DriverEvent::BackgroundTasks(tasks));
        }
    }

    pub fn settled(&mut self, events: &EventSink) {
        self.early_ends.clear();
        self.publish(events, false);
    }

    pub fn clear(&mut self, events: &EventSink) {
        self.tasks.clear();
        self.publish(events, false);
    }

    pub async fn recover(
        &mut self,
        client: &Client,
        session: &str,
        cwd: &Path,
        children: &HashSet<String>,
    ) {
        let query = url::form_urlencoded::Serializer::new(String::new())
            .append_pair("sessionID", session)
            .append_pair("descendants", "true")
            .finish();
        let reply = client
            .get_json(&format!("/api/experimental/job?{query}"))
            .await;
        let jobs = reply
            .as_ref()
            .ok()
            .filter(|(status, _)| status.is_success())
            .and_then(|(_, reply)| reply["data"].as_array());
        let Some(jobs) = jobs else {
            let shells = read_location(client, "/api/shell", cwd).await;
            if let Some(shells) = shells["data"].as_array() {
                self.recover_shells(shells, session, children);
            }
            return;
        };
        self.early_ends.clear();
        let active: HashSet<_> = jobs
            .iter()
            .filter(|job| job["status"] == "running")
            .filter_map(|job| self.job_update(job, false))
            .collect();
        self.tasks.retain(|id, _| active.contains(id));
    }

    fn recover_shells(&mut self, shells: &[Value], root: &str, children: &HashSet<String>) {
        let mut live = HashSet::new();
        for shell in shells {
            let (Some(id), Some(owner)) =
                (str_of(shell, "id"), str_of(&shell["metadata"], "sessionID"))
            else {
                continue;
            };
            if shell["status"] == "running" && (owner == root || children.contains(owner)) {
                let command = owned_text_of(shell, "command");
                self.track(
                    id,
                    owner,
                    BackgroundKind::Command,
                    command.clone(),
                    command,
                    Target::Shell,
                );
                live.insert(id);
            }
        }
        self.tasks
            .retain(|id, job| job.target != Target::Shell || live.contains(id.as_str()));
    }

    pub fn job_update(&mut self, job: &Value, busy: bool) -> Option<String> {
        let job_id = str_of(job, "id").or_else(|| str_of(job, "shellID"))?;
        let owner = str_of(job, "sessionID")?;
        let (mut id, kind, target) = match str_of(job, "kind") {
            Some("shell") => (
                str_of(job, "shellID")?,
                BackgroundKind::Command,
                Target::Shell,
            ),
            Some("subagent") => {
                let child = owned_text_of(job, "childSessionID");
                let kind = if child.is_some() {
                    BackgroundKind::Subagent
                } else {
                    BackgroundKind::BackgroundTask
                };
                (
                    job_id,
                    kind,
                    child
                        .map(Target::Child)
                        .unwrap_or_else(|| Target::Job(job_id.into())),
                )
            }
            Some("image") => (
                job_id,
                BackgroundKind::BackgroundTask,
                Target::Job(job_id.into()),
            ),
            _ => return None,
        };
        if kind == BackgroundKind::Subagent
            && let Some(call) = self
                .tasks
                .values()
                .find(|run| run.owner == owner && run.target == target)
        {
            id = &call.task.task_id;
        }
        let id = id.to_owned();
        if job["status"] != "running" {
            self.ended(&id, busy);
            if busy && let Target::Child(child) = target {
                self.early_ends.insert(child);
            }
            return None;
        }
        let command = owned_text_of(job, "command");
        let existing = self.tasks.get(&id);
        let inventory_only = existing.is_none_or(|job| job.inventory_only);
        let label = existing
            .and_then(|run| run.task.description.clone())
            .or_else(|| owned_text_of(job, "description"))
            .or_else(|| owned_text_of(job, "title"))
            .or_else(|| command.clone())
            .or_else(|| owned_text_of(job, "model"));
        self.track(&id, owner, kind, label, command, target);
        self.tasks.get_mut(&id)?.inventory_only = inventory_only;
        Some(id)
    }

    pub async fn stop(
        &mut self,
        client: &Client,
        cwd: &Path,
        root: &str,
        children: &HashSet<String>,
        root_stopped: bool,
        events: &EventSink,
    ) {
        if self
            .tasks
            .values()
            .any(|run| run.target == Target::Unidentified)
        {
            self.recover(client, root, cwd, children).await;
        }
        let mut stopped_children = HashSet::new();
        for (id, mut running) in self.tasks.clone() {
            if running.target == Target::Shell {
                running.refresh(client, cwd).await;
            }
            let (method, path) = match &running.target {
                Target::Shell => (
                    Method::DELETE,
                    location_query(&format!("/api/shell/{id}"), cwd),
                ),
                Target::Child(child) => (Method::POST, format!("/api/session/{child}/interrupt")),
                Target::Job(job) => (Method::POST, format!("/api/experimental/job/{job}/cancel")),
                Target::Unidentified => continue,
            };
            if let Ok((status, _)) = client.request(method, &path, None).await
                && (status.is_success()
                    || status == StatusCode::NOT_FOUND && !matches!(running.target, Target::Job(_)))
            {
                self.tasks.remove(&id);
                if running.target == Target::Shell {
                    running.emit(events, s1_protocol::item::ItemStatus::Cancelled, None);
                }
                if let Target::Child(child) = running.target {
                    stopped_children.insert(child);
                }
            }
        }
        if root_stopped
            && self
                .tasks
                .values()
                .any(|run| run.target == Target::Unidentified)
        {
            for child in children.difference(&stopped_children) {
                if !interrupt(client, child).await {
                    return;
                }
            }
            self.tasks
                .retain(|_, run| run.target != Target::Unidentified);
        }
    }

    pub fn descendants(&self, root: &str) -> HashSet<String> {
        self.tasks
            .values()
            .flat_map(|job| {
                let child = match &job.target {
                    Target::Child(id) => Some(id.as_str()),
                    Target::Job(_) | Target::Shell | Target::Unidentified => None,
                };
                std::iter::once(job.owner.as_str()).chain(child)
            })
            .filter(|id| *id != root)
            .map(str::to_owned)
            .collect()
    }

    pub fn is_empty(&self) -> bool {
        self.tasks.is_empty()
    }
}

pub(crate) async fn interrupt(client: &Client, session: &str) -> bool {
    let path = format!("/api/session/{session}/interrupt");
    client
        .post_json(&path, serde_json::json!({}))
        .await
        .is_ok_and(|(status, _)| status.is_success() || status == StatusCode::NOT_FOUND)
}
