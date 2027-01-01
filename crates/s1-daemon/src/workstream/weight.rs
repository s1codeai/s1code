use s1_protocol::model::{AgentInfo, AgentKind, ModelInfo, ThreadSummary, Timestamp};
use s1_protocol::model_selection::{ModelOptions, ModelSelection};
use s1_protocol::workstream::weight::{Weight, WorkPick, WorkReason, WorkRow};

use crate::engine::Engine;
use crate::mcp::tools::{agent_ready, effective_model};
use crate::store::{DelegatedTask, StoreResult};

const NEARLY_USED_PERCENT: u8 = 90;
const LEVELS: &[&str] = &["minimal", "low", "medium", "high", "xhigh", "max", "ultra"];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Vendor {
    Anthropic,
    OpenAi,
    Google,
    Xai,
    DeepSeek,
}

impl Vendor {
    fn of_model(model: &str) -> Option<Self> {
        words(model).into_iter().find_map(|word| {
            Some(match word.as_str() {
                "claude" | "opus" | "sonnet" | "haiku" | "fable" => Self::Anthropic,
                "gpt" | "codex" | "openai" => Self::OpenAi,
                "gemini" => Self::Google,
                "grok" => Self::Xai,
                "deepseek" => Self::DeepSeek,
                _ => return None,
            })
        })
    }

    fn of(kind: AgentKind, model: &str) -> Option<Self> {
        Self::of_model(model).or(match kind {
            AgentKind::Claude => Some(Self::Anthropic),
            AgentKind::Codex => Some(Self::OpenAi),
            AgentKind::Agy => Some(Self::Google),
            AgentKind::Grok => Some(Self::Xai),
            AgentKind::Dsh => Some(Self::DeepSeek),
            AgentKind::Pi | AgentKind::Opencode | AgentKind::Acp | AgentKind::Fake => None,
        })
    }
}

fn words(text: &str) -> Vec<String> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_lowercase)
        .collect()
}

fn level(effort: &str) -> Option<usize> {
    LEVELS.iter().position(|known| *known == effort)
}

pub(crate) fn effort_for(row: WorkRow, efforts: &[String]) -> Option<String> {
    let (wanted, upwards) = match row {
        WorkRow::Light => (2, false),
        WorkRow::Standard | WorkRow::Review => (3, false),
        WorkRow::Heavy | WorkRow::Stronger => (4, true),
    };
    efforts
        .iter()
        .filter_map(|effort| Some((level(effort)?, effort)))
        .min_by_key(|(at, _)| (at.abs_diff(wanted), (*at > wanted) != upwards))
        .map(|(_, effort)| effort.clone())
}

fn higher(first: Option<String>, second: Option<String>) -> Option<String> {
    let rank = |effort: &Option<String>| effort.as_deref().and_then(level);
    if rank(&second) > rank(&first) {
        second
    } else {
        first
    }
}

fn covers(scope: &str, model: &str, name: Option<&str>) -> bool {
    let model: Vec<String> = [Some(model), name]
        .into_iter()
        .flatten()
        .flat_map(words)
        .collect();
    words(scope).iter().any(|word| model.contains(word))
}

fn nearly_used(agent: &AgentInfo, model: &str, now: Timestamp) -> bool {
    let name = agent
        .models
        .iter()
        .find(|known| known.model_id == model)
        .map(|known| known.name.as_str());
    agent
        .limits
        .iter()
        .flat_map(|limits| &limits.windows)
        .any(|window| {
            window.used_percent >= NEARLY_USED_PERCENT
                && window.resets_at.is_some_and(|at| at > now)
                && window
                    .scope
                    .as_deref()
                    .is_none_or(|scope| covers(scope, model, name))
        })
}

fn same_model(a: &ModelSelection, b: &ModelSelection) -> bool {
    a.agent_id == b.agent_id && a.model_id == b.model_id
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Choice {
    pub selection: ModelSelection,
    pub work: WorkPick,
}

pub(crate) enum Raise {
    To(Choice),
    AlreadyThere,
    AtTheTop,
}

pub(crate) struct Table<'a> {
    pub engine: &'a Engine,
    pub agents: &'a [AgentInfo],
    pub project: &'a ThreadSummary,
}

impl Table<'_> {
    fn agent(&self, id: &str) -> Option<&AgentInfo> {
        self.agents.iter().find(|agent| agent.agent_id == id)
    }

    fn model(&self, selection: &ModelSelection) -> Option<&ModelInfo> {
        let agent = self.agent(&selection.agent_id)?;
        let settings = self.engine.settings().agent_or_default(&agent.agent_id);
        agent.chosen_model(Some(&selection.model_id), settings.default_model.as_deref())
    }

    fn set(&self, row: WorkRow) -> Option<(ModelSelection, WorkReason)> {
        set(self.engine, self.project, row)
    }

    fn main_model(&self) -> ModelSelection {
        ModelSelection {
            agent_id: self.project.agent_id.clone(),
            model_id: effective_model(self.engine, self.project).unwrap_or_default(),
            options: ModelOptions {
                effort: None,
                service_tier: self.project.service_tier.clone(),
            },
        }
    }

    fn usable(&self, selection: &ModelSelection) -> bool {
        let now = self.engine.clock().now_ms();
        self.agent(&selection.agent_id).is_some_and(|agent| {
            agent.enabled && agent_ready(agent) && !nearly_used(agent, &selection.model_id, now)
        })
    }

    fn other_vendor(&self, main: &ModelSelection, cloud: bool) -> Option<ModelSelection> {
        let kind = self.agent(&main.agent_id)?.kind;
        let own = Vendor::of(kind, &main.model_id)?;
        self.agents
            .iter()
            .filter(|agent| !cloud || agent.capabilities.cloud)
            .map(|agent| {
                let selection = ModelSelection {
                    agent_id: agent.agent_id.clone(),
                    ..ModelSelection::default()
                };
                let model_id = self
                    .model(&selection)
                    .map(|model| model.model_id.clone())
                    .unwrap_or_default();
                (
                    agent.kind,
                    ModelSelection {
                        model_id,
                        ..selection
                    },
                )
            })
            .filter(|(kind, selection)| {
                Vendor::of(*kind, &selection.model_id).is_some_and(|vendor| vendor != own)
            })
            .map(|(_, selection)| selection)
            .find(|selection| self.usable(selection))
    }

    fn primary(&self, row: WorkRow, cloud: bool) -> (ModelSelection, WorkReason) {
        if let Some(set) = self.set(row) {
            return set;
        }
        let main = self.main_model();
        match row {
            WorkRow::Review => match self.other_vendor(&main, cloud) {
                Some(other) => (other, WorkReason::OtherVendor),
                None => (main, WorkReason::MainModel),
            },
            WorkRow::Light | WorkRow::Standard | WorkRow::Heavy | WorkRow::Stronger => {
                (main, WorkReason::MainModel)
            }
        }
    }

    fn fallback(&self, row: WorkRow, primary: &ModelSelection) -> Option<ModelSelection> {
        let stream = self.project.workstream.as_ref()?;
        let main = (row == WorkRow::Review).then(|| self.main_model());
        stream
            .fallback_model
            .clone()
            .into_iter()
            .chain(main)
            .find(|other| !same_model(other, primary) && self.usable(other))
    }

    fn with_effort(&self, mut selection: ModelSelection, row: WorkRow) -> ModelSelection {
        if selection.options.effort.is_none() {
            selection.options.effort = self.effort(&selection, row);
        }
        selection
    }

    pub(crate) fn effort(&self, selection: &ModelSelection, row: WorkRow) -> Option<String> {
        effort_for(row, &self.model(selection)?.efforts)
    }

    pub(crate) fn listed(&self, row: WorkRow) -> Option<Choice> {
        let (selection, reason) = match row {
            WorkRow::Stronger => self.set(row)?,
            WorkRow::Light | WorkRow::Standard | WorkRow::Heavy | WorkRow::Review => {
                self.primary(row, false)
            }
        };
        Some(Choice {
            selection: self.with_effort(selection, row),
            work: WorkPick { row, reason },
        })
    }

    pub(crate) fn choose(&self, row: WorkRow, cloud: bool) -> Choice {
        let (primary, reason) = self.primary(row, cloud);
        let now = self.engine.clock().now_ms();
        let low = self
            .agent(&primary.agent_id)
            .is_some_and(|agent| nearly_used(agent, &primary.model_id, now));
        let (selection, reason) = match low.then(|| self.fallback(row, &primary)).flatten() {
            Some(other) => (other, WorkReason::Quota),
            None => (primary, reason),
        };
        Choice {
            selection: self.with_effort(selection, row),
            work: WorkPick { row, reason },
        }
    }

    pub(crate) fn step_up(
        &self,
        chat: &ThreadSummary,
        weight: impl FnOnce(Weight) -> Weight,
    ) -> StoreResult<Raise> {
        let store = self.engine.store();
        let current = store
            .queued(&chat.thread_id)?
            .into_iter()
            .rev()
            .find_map(|entry| Some(entry.transition?.handoff.to))
            .unwrap_or_else(|| chat.into());
        let given = match store.task_for_child(&chat.thread_id)? {
            Some(last) => given(self.engine, &last, &current)?,
            None => None,
        };
        let keeps_model = store.fallback(&chat.thread_id)?.is_some();
        let from = given.and_then(|work| work.row.weight());
        let weight = weight(from.unwrap_or(Weight::Standard));
        Ok(self.raise(&current, given, keeps_model, weight))
    }

    fn raise(
        &self,
        current: &ModelSelection,
        given: Option<WorkPick>,
        keeps_model: bool,
        weight: Weight,
    ) -> Raise {
        let given = given.unwrap_or(WorkPick {
            row: WorkRow::Standard,
            reason: WorkReason::MainModel,
        });
        let review = given.row == WorkRow::Review;
        let named = given.reason == WorkReason::Named;
        let fixed = keeps_model || review || named;
        let to = WorkRow::from(weight);
        let from = given.row.weight().unwrap_or(Weight::Standard);
        if weight > from {
            let mut next = if fixed {
                current.clone()
            } else {
                self.with_effort(self.primary(to, false).0, to)
            };
            if same_model(&next, current) {
                let least = higher(next.options.effort, self.effort(current, to));
                next.options.effort = higher(least, current.options.effort.clone());
                next.options
                    .service_tier
                    .clone_from(&current.options.service_tier);
            }
            if next != *current {
                return Raise::To(Choice {
                    selection: next,
                    work: WorkPick {
                        row: if review { given.row } else { to },
                        reason: if named {
                            WorkReason::Named
                        } else {
                            WorkReason::Raised
                        },
                    },
                });
            }
        } else if weight != Weight::Heavy {
            return Raise::AlreadyThere;
        }
        if fixed || given.row == WorkRow::Stronger {
            return Raise::AtTheTop;
        }
        match self.listed(WorkRow::Stronger) {
            Some(stronger) if !same_model(&stronger.selection, current) => Raise::To(Choice {
                selection: stronger.selection,
                work: WorkPick {
                    row: WorkRow::Stronger,
                    reason: WorkReason::Raised,
                },
            }),
            Some(_) | None => Raise::AtTheTop,
        }
    }
}

pub(crate) fn given(
    engine: &Engine,
    last: &DelegatedTask,
    current: &ModelSelection,
) -> StoreResult<Option<WorkPick>> {
    let Some(work) = last.work else {
        return Ok(None);
    };
    let moved = last.provider_instance_id != current.agent_id
        || last.model.as_deref().unwrap_or_default() != current.model_id;
    let chat = last.child_thread_id.as_ref();
    let by_hand = match chat.filter(|_| moved) {
        Some(chat) => engine.store().fallback(chat)?.is_none(),
        None => false,
    };
    Ok(Some(WorkPick {
        reason: if by_hand {
            WorkReason::Named
        } else {
            work.reason
        },
        ..work
    }))
}

pub(crate) fn set(
    engine: &Engine,
    project: &ThreadSummary,
    row: WorkRow,
) -> Option<(ModelSelection, WorkReason)> {
    let stream = project.workstream.as_ref()?;
    let every = match row {
        WorkRow::Light | WorkRow::Standard | WorkRow::Heavy | WorkRow::Review => {
            stream.child_model.as_ref()
        }
        WorkRow::Stronger => None,
    };
    if let Some(model) = stream.work_models.get(row) {
        return Some((model.clone(), WorkReason::ProjectRow));
    }
    if let Some(model) = every {
        return Some((model.clone(), WorkReason::ProjectModel));
    }
    let settings = engine.settings();
    let model = settings.work_models.get(row)?;
    Some((model.clone(), WorkReason::MachineRow))
}

#[cfg(test)]
mod tests;
