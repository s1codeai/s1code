use s1_protocol::ids::ThreadId;
use s1_protocol::model::{AgentInfo, ModelInfo};
use s1_protocol::permission::PermissionMode;
use s1_protocol::task::{InteractionMode, Isolation, ProviderOption};
use serde::{Deserialize, Serialize};

use super::launch::MAX_BATCH_THREADS;
use super::target::{cloud_refusal, model_options, thread_options};
use super::{Context, DriverKind, agent_ready, driver_kind, effective_model, unavailable_reason};
use crate::mcp::args::Text;
use crate::mcp::error::{ToolResult, ensure_local};

const LISTED_MODEL_LIMIT: usize = 8;
const CLOUD_CONSTRAINT: &str = "`isolation:\"cloud\"` runs the task on the provider's cloud machine, in the user's default environment there. Its operating system cannot be chosen: say so when the task needs another one. The current branch must be on the remote, and uncommitted changes are pushed there on a temporary branch. `target.options` do not apply. Start cloud work only this way, never from a shell or a browser.";

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Args {
    environment_id: Option<String>,
    search: Option<Text<200>>,
    #[serde(default)]
    refresh: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Capabilities {
    parent_thread_id: Option<ThreadId>,
    inherited_provider_instance_id: Option<String>,
    inherited_model: Option<String>,
    inherited_options: Vec<ProviderOption>,
    runtime_mode: PermissionMode,
    interaction_mode: InteractionMode,
    providers: Vec<Provider>,
    features: Features,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct Provider {
    provider_instance_id: String,
    driver_kind: DriverKind,
    display_name: Option<String>,
    models: Vec<Model>,
    #[serde(skip_serializing_if = "Option::is_none")]
    omitted_models: Option<usize>,
    runtime_modes: Vec<PermissionMode>,
    isolations: Vec<Isolation>,
    can_run_child_task: bool,
    can_run_cross_provider_child_task: bool,
    constraints: Vec<String>,
}

#[derive(Debug, Serialize)]
struct Model {
    id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    label: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    options: Vec<ModelOption>,
}

#[derive(Debug, Serialize)]
struct ModelOption {
    id: &'static str,
    values: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    default: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct Features {
    app_owned_subagents: bool,
    async_polling: bool,
    cancellation: bool,
    batch_thread_creation: bool,
    thread_management: bool,
    incremental_thread_read: bool,
    scheduled_tasks: bool,
    max_batch_threads: usize,
}

pub async fn run(cx: &Context<'_>, args: Args) -> ToolResult<Capabilities> {
    ensure_local(args.environment_id.as_deref())?;
    let thread = cx.caller()?;
    let here = cx.linked.is_none();
    let writable = cx.linked.is_none_or(|(_, access)| access.limit().is_some());
    if args.refresh {
        cx.engine.reprobe_agent_catalogs().await;
    }
    let agents = cx.engine.agents();
    let inherited_kind = agents
        .iter()
        .find(|agent| agent.agent_id == thread.agent_id)
        .map_or(DriverKind::Fake, driver_kind);
    let terms: Vec<String> = args
        .search
        .as_deref()
        .map(|search| fold(search).split_whitespace().map(str::to_owned).collect())
        .unwrap_or_default();
    let providers = agents
        .iter()
        .filter(|agent| {
            agent.agent_id == thread.agent_id
                || (agent.enabled && driver_kind(agent) != DriverKind::Fake)
        })
        .map(|agent| provider(agent, &terms, cx))
        .collect();
    Ok(Capabilities {
        parent_thread_id: here.then(|| thread.thread_id.clone()),
        inherited_provider_instance_id: here.then(|| thread.agent_id.clone()),
        inherited_model: here
            .then(|| effective_model(cx.engine, &thread))
            .flatten()
            .filter(|model| !model.is_empty()),
        inherited_options: if here {
            thread_options(&thread, inherited_kind.effort_option())
        } else {
            Vec::new()
        },
        runtime_mode: thread.permission_mode,
        interaction_mode: thread.interaction_mode,
        providers,
        features: Features {
            app_owned_subagents: writable,
            async_polling: true,
            cancellation: writable,
            batch_thread_creation: here,
            thread_management: writable,
            incremental_thread_read: true,
            scheduled_tasks: false,
            max_batch_threads: if here { MAX_BATCH_THREADS } else { 0 },
        },
    })
}

fn provider(agent: &AgentInfo, terms: &[String], cx: &Context<'_>) -> Provider {
    let kind = driver_kind(agent);
    let provider_text = fold(&format!(
        "{} {} {}",
        agent.agent_id,
        kind.as_str(),
        agent.name
    ));
    let provider_words: Vec<&str> = provider_text.split_whitespace().collect();
    let model_terms: Vec<&str> = terms
        .iter()
        .map(String::as_str)
        .filter(|term| !provider_words.contains(term))
        .collect();
    let visible = agent.models.iter().filter(|model| !model.hidden);
    let (listed, omitted): (Vec<&ModelInfo>, usize) = if model_terms.is_empty() {
        (visible.collect(), 0)
    } else {
        let matches: Vec<&ModelInfo> = visible
            .filter(|model| {
                let text = fold(&format!("{} {}", model.model_id, model.name));
                model_terms.iter().all(|term| text.contains(term))
            })
            .collect();
        let omitted = matches.len().saturating_sub(LISTED_MODEL_LIMIT);
        (
            matches.into_iter().take(LISTED_MODEL_LIMIT).collect(),
            omitted,
        )
    };
    let cloud_refusal = cloud_refusal(agent);
    let cloud = cx.linked.is_none() && cloud_refusal.is_none();
    let mut runtime_modes = agent.capabilities.permission_modes.clone();
    if let Some((caller, access)) = cx.linked {
        runtime_modes.retain(|mode| access.limit().is_some() && *mode <= caller.permission_mode);
    }
    let read_only = cx
        .linked
        .is_some_and(|(_, access)| access.limit().is_none());
    let ready = !read_only && agent.enabled && agent_ready(agent);
    Provider {
        provider_instance_id: agent.agent_id.clone(),
        driver_kind: kind,
        display_name: Some(agent.name.clone()),
        models: listed
            .into_iter()
            .map(|model| model_entry(model, kind))
            .collect(),
        omitted_models: (omitted > 0).then_some(omitted),
        runtime_modes,
        isolations: Isolation::ALL
            .iter()
            .copied()
            .filter(|isolation| !read_only && (*isolation != Isolation::Cloud || cloud))
            .collect(),
        can_run_child_task: ready,
        can_run_cross_provider_child_task: ready,
        constraints: if read_only {
            vec!["This machine link is read-only. It cannot run tasks.".into()]
        } else if !ready {
            vec![format!("{}.", unavailable_reason(agent))]
        } else if cloud {
            vec![CLOUD_CONSTRAINT.to_owned()]
        } else if cx.linked.is_none() && agent.capabilities.cloud {
            cloud_refusal.into_iter().collect()
        } else {
            Vec::new()
        },
    }
}

fn model_entry(model: &ModelInfo, kind: DriverKind) -> Model {
    let effort_id = kind.effort_option();
    let options = model_options(model, kind)
        .into_iter()
        .map(|(id, values)| ModelOption {
            id,
            values,
            default: if id == effort_id {
                model.default_effort.clone()
            } else {
                model.default_tier().map(str::to_owned)
            },
        })
        .collect();
    Model {
        id: model.model_id.clone(),
        label: (!model.name.is_empty() && model.name != model.model_id).then(|| model.name.clone()),
        options,
    }
}

fn fold(text: &str) -> String {
    use unicode_normalization::UnicodeNormalization;
    text.nfd().collect::<String>().to_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_matches_accents_written_precomposed_or_with_combining_marks() {
        let name = fold("Cafe\u{301} Sonnet");
        for search in ["cafe", "caf\u{e9}", "CAFE\u{301}"] {
            assert!(name.contains(&fold(search)), "{search}");
        }
    }
}
