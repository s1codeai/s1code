use s1_protocol::ids::ThreadId;
use s1_protocol::model::{AgentInfo, ModelInfo};
use s1_protocol::permission::PermissionMode;
use s1_protocol::task::{InteractionMode, ProviderOption};
use serde::{Deserialize, Serialize};

use super::{Context, DriverKind, agent_ready, driver_kind, effective_model, unavailable_reason};
use crate::mcp::args::Text;
use crate::mcp::error::{ToolResult, ensure_local};

const LISTED_MODEL_LIMIT: usize = 8;
const MAX_BATCH_THREADS: usize = 20;

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Args {
    environment_id: Option<String>,
    search: Option<Text<200>>,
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
    runtime_modes: &'static [PermissionMode],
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

const RUNTIME_MODES: &[PermissionMode] = &[
    PermissionMode::ApprovalRequired,
    PermissionMode::AutoAcceptEdits,
    PermissionMode::Auto,
    PermissionMode::FullAccess,
];

pub fn run(cx: &Context<'_>, args: Args) -> ToolResult<Capabilities> {
    ensure_local(args.environment_id.as_deref())?;
    let thread = cx.caller()?;
    let agents = cx.engine.agents();
    let inherited_kind = agents
        .iter()
        .find(|agent| agent.agent_id == thread.agent_id)
        .map_or(DriverKind::Fake, driver_kind);
    let terms: Vec<String> = args
        .search
        .as_deref()
        .map(|search| {
            search
                .to_lowercase()
                .split_whitespace()
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();
    let providers = agents
        .iter()
        .filter(|agent| {
            agent.agent_id == thread.agent_id
                || (agent.enabled && driver_kind(agent) != DriverKind::Fake)
        })
        .map(|agent| provider(agent, &terms))
        .collect();
    Ok(Capabilities {
        parent_thread_id: Some(thread.thread_id.clone()),
        inherited_provider_instance_id: Some(thread.agent_id.clone()),
        inherited_model: effective_model(cx.engine, &thread).filter(|model| !model.is_empty()),
        inherited_options: thread
            .effort
            .iter()
            .map(|effort| ProviderOption {
                id: inherited_kind.effort_option().to_owned(),
                value: effort.as_str().into(),
            })
            .collect(),
        runtime_mode: thread.permission_mode,
        interaction_mode: InteractionMode::Default,
        providers,
        features: Features {
            app_owned_subagents: true,
            async_polling: true,
            cancellation: true,
            batch_thread_creation: true,
            thread_management: true,
            incremental_thread_read: true,
            scheduled_tasks: false,
            max_batch_threads: MAX_BATCH_THREADS,
        },
    })
}

fn provider(agent: &AgentInfo, terms: &[String]) -> Provider {
    let kind = driver_kind(agent);
    let provider_text =
        format!("{} {} {}", agent.agent_id, kind.as_str(), agent.name).to_lowercase();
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
                let text = format!("{} {}", model.model_id, model.name).to_lowercase();
                model_terms.iter().all(|term| text.contains(term))
            })
            .collect();
        let omitted = matches.len().saturating_sub(LISTED_MODEL_LIMIT);
        (
            matches.into_iter().take(LISTED_MODEL_LIMIT).collect(),
            omitted,
        )
    };
    let ready = agent_ready(agent);
    Provider {
        provider_instance_id: agent.agent_id.clone(),
        driver_kind: kind,
        display_name: Some(agent.name.clone()),
        models: listed
            .into_iter()
            .map(|model| model_entry(model, kind))
            .collect(),
        omitted_models: (omitted > 0).then_some(omitted),
        runtime_modes: RUNTIME_MODES,
        can_run_child_task: ready,
        can_run_cross_provider_child_task: ready,
        constraints: if ready {
            Vec::new()
        } else {
            vec![format!("{}.", unavailable_reason(agent))]
        },
    }
}

fn model_entry(model: &ModelInfo, kind: DriverKind) -> Model {
    let mut options = Vec::new();
    if !model.efforts.is_empty() {
        options.push(ModelOption {
            id: kind.effort_option(),
            values: model.efforts.clone(),
            default: model.default_effort.clone(),
        });
    }
    if !model.service_tiers.is_empty() {
        options.push(ModelOption {
            id: "serviceTier",
            values: model
                .service_tiers
                .iter()
                .map(|tier| tier.id.clone())
                .collect(),
            default: None,
        });
    }
    Model {
        id: model.model_id.clone(),
        label: (!model.name.is_empty() && model.name != model.model_id).then(|| model.name.clone()),
        options,
    }
}
