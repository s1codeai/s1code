use s1_protocol::ids::ProjectId;
use s1_protocol::model::{Actor, AgentInfo, CreationSource, ModelInfo, ThreadSummary};
use s1_protocol::permission::PermissionMode;
use s1_protocol::task::{InteractionMode, ProviderOption};
use serde::{Deserialize, Serialize};

use super::{Context, DriverKind, agent_ready, driver_kind, effective_model, unavailable_reason};
use crate::engine::Engine;
use crate::mcp::args::{Name, Options};
use crate::mcp::error::{FailureCode, ToolError, ToolResult};
use crate::store::NewThread;

const ADVERTISED_MODEL_LIMIT: usize = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(untagged)]
pub enum Inheritable<T> {
    Inherit(InheritKeyword),
    Value(T),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InheritKeyword {
    Inherit,
}

impl<T: Copy> Inheritable<T> {
    fn resolve(option: Option<Self>, inherited: T) -> T {
        match option {
            None | Some(Self::Inherit(_)) => inherited,
            Some(Self::Value(value)) => value,
        }
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Target {
    pub(super) provider_instance_id: Option<Name>,
    pub(super) driver_kind: Option<Name>,
    pub(super) model: Option<Name>,
    pub(super) options: Option<Options>,
    pub(super) environment_id: Option<String>,
    pub(super) project_id: Option<ProjectId>,
}

impl Target {
    pub(super) fn model_name(&self) -> Option<&str> {
        self.model.as_deref()
    }
}

pub(super) fn resolve_agent<'a>(
    agents: &'a [AgentInfo],
    parent: &ThreadSummary,
    target: &Target,
) -> ToolResult<&'a AgentInfo> {
    let found = match (&target.provider_instance_id, &target.driver_kind) {
        (Some(id), _) => agents.iter().find(|agent| agent.agent_id == id.as_str()),
        (None, Some(kind)) => agents.iter().find(|agent| {
            driver_kind(agent).as_str() == kind.as_str() || agent.kind.as_str() == kind.as_str()
        }),
        (None, None) => agents
            .iter()
            .find(|agent| agent.agent_id == parent.agent_id),
    };
    let requested = target
        .provider_instance_id
        .as_deref()
        .or(target.driver_kind.as_deref())
        .unwrap_or(&parent.agent_id);
    let agent = found.ok_or_else(|| {
        ToolError::new(
            FailureCode::ProviderUnavailable,
            format!(
                "Provider {requested} is not configured here. Call orchestrator_capabilities to see the providers."
            ),
        )
    })?;
    if !agent.enabled || !agent_ready(agent) {
        return Err(ToolError::new(
            FailureCode::ProviderUnavailable,
            format!(
                "{}. Tell the user; do not run its CLI yourself.",
                unavailable_reason(agent)
            ),
        ));
    }
    Ok(agent)
}

pub(super) fn resolve_model(
    engine: &Engine,
    agent: &AgentInfo,
    parent: &ThreadSummary,
    requested: Option<&str>,
) -> ToolResult<Option<String>> {
    let Some(requested) = requested else {
        return Ok(if agent.agent_id == parent.agent_id {
            parent.model_id.clone()
        } else {
            engine
                .settings()
                .agent_or_default(&agent.agent_id)
                .default_model
                .or_else(|| {
                    agent
                        .models
                        .iter()
                        .find(|model| !model.hidden)
                        .or_else(|| agent.models.first())
                        .map(|model| model.model_id.clone())
                })
        });
    };
    let found = agent.models.iter().find(|model| {
        model.model_id.eq_ignore_ascii_case(requested) || model.name.eq_ignore_ascii_case(requested)
    });
    match found {
        Some(model) => Ok(Some(model.model_id.clone())),
        None if agent.models.is_empty() => Ok(Some(requested.to_owned())),
        None => Err(ToolError::new(
            FailureCode::ModelUnavailable,
            format!(
                "Model {requested} is not available for {}. Available: {}.",
                agent.name,
                agent
                    .models
                    .iter()
                    .filter(|model| !model.hidden)
                    .map(|model| model.model_id.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        )),
    }
}

fn narrowed<T>(
    parent: T,
    requested: Option<Inheritable<T>>,
    label: &str,
    code: FailureCode,
) -> ToolResult<T>
where
    T: Copy + Ord + std::fmt::Display,
{
    let mode = Inheritable::resolve(requested, parent);
    if mode > parent {
        return Err(ToolError::new(
            code,
            format!("Child {label} mode {mode} is broader than parent mode {parent}."),
        ));
    }
    Ok(mode)
}

pub fn resolve_runtime_mode(
    parent: PermissionMode,
    requested: Option<Inheritable<PermissionMode>>,
) -> ToolResult<PermissionMode> {
    narrowed(
        parent,
        requested,
        "runtime",
        FailureCode::RuntimeModeEscalationDenied,
    )
}

pub(super) fn supported_modes(
    caps: &s1_protocol::model::Capabilities,
    runtime: PermissionMode,
    requested: Option<Inheritable<PermissionMode>>,
    interaction: InteractionMode,
) -> ToolResult<PermissionMode> {
    let explicit = matches!(requested, Some(Inheritable::Value(_)));
    if explicit && !caps.permission_modes.contains(&runtime) {
        return Err(ToolError::invalid(
            "The selected provider does not support that permission mode.",
        ));
    }
    if interaction == InteractionMode::Plan && !caps.plan {
        return Err(ToolError::invalid(
            "The selected provider does not support plan mode.",
        ));
    }
    Ok(caps.narrow(runtime))
}

pub fn resolve_interaction_mode(
    parent: InteractionMode,
    requested: Option<Inheritable<InteractionMode>>,
) -> ToolResult<InteractionMode> {
    narrowed(
        parent,
        requested,
        "interaction",
        FailureCode::InteractionModeEscalationDenied,
    )
}

pub(super) struct Child<'a> {
    pub(super) agent: &'a AgentInfo,
    pub(super) model: Option<String>,
    pub(super) options: Vec<ProviderOption>,
    pub(super) runtime_mode: PermissionMode,
    pub(super) interaction_mode: InteractionMode,
}

impl Child<'_> {
    pub(super) fn move_to_cloud(&mut self) -> ToolResult<()> {
        if !self.agent.capabilities.cloud {
            return Err(ToolError::invalid(format!(
                "{} has no cloud agents. `orchestrator_capabilities` lists `cloud` under `isolations` for the providers that do.",
                self.agent.name
            )));
        }
        if self.runtime_mode != PermissionMode::FullAccess {
            return Err(ToolError::new(
                FailureCode::RuntimeModeEscalationDenied,
                "A cloud agent works without approvals, so it needs a full-access thread.",
            ));
        }
        if self.interaction_mode == InteractionMode::Plan {
            return Err(ToolError::invalid("A cloud agent cannot run in plan mode."));
        }
        self.options.clear();
        self.model = self.model.take().or_else(|| {
            let model = self.agent.chosen_model(None, None)?;
            Some(model.model_id.clone())
        });
        Ok(())
    }

    pub(super) fn new_thread(&self, parent: &ThreadSummary, title: String) -> NewThread {
        NewThread {
            title,
            agent_id: self.agent.agent_id.clone(),
            model_id: self.model.clone(),
            effort: effort_of(&self.options),
            service_tier: service_tier_of(&self.options),
            permission_mode: self.runtime_mode,
            interaction_mode: self.interaction_mode,
            ..NewThread::child_of(parent, Actor::Agent, CreationSource::Mcp)
        }
    }
}

pub(super) fn resolve_child<'a>(
    engine: &Engine,
    agents: &'a [AgentInfo],
    parent: &ThreadSummary,
    target: &Target,
    runtime: Option<Inheritable<PermissionMode>>,
    interaction: Option<Inheritable<InteractionMode>>,
) -> ToolResult<Child<'a>> {
    let agent = resolve_agent(agents, parent, target)?;
    let model = resolve_model(engine, agent, parent, target.model_name())?;
    let options = resolve_options(agent, parent, target, model.as_deref());
    let runtime_mode = resolve_runtime_mode(parent.permission_mode, runtime)?;
    let interaction_mode = resolve_interaction_mode(parent.interaction_mode, interaction)?;
    let runtime_mode =
        supported_modes(&agent.capabilities, runtime_mode, runtime, interaction_mode)?;
    Ok(Child {
        agent,
        model,
        options,
        runtime_mode,
        interaction_mode,
    })
}

pub(super) fn resolve_options(
    agent: &AgentInfo,
    parent: &ThreadSummary,
    target: &Target,
    model_id: Option<&str>,
) -> Vec<ProviderOption> {
    let mut options = match &target.options {
        Some(Options(options)) => options.clone(),
        None if agent.agent_id == parent.agent_id => {
            thread_options(parent, driver_kind(agent).effort_option())
        }
        None => Vec::new(),
    };
    let model = agent
        .models
        .iter()
        .find(|model| Some(model.model_id.as_str()) == model_id);
    options.retain(|option| {
        option.id != "serviceTier"
            || ((target.options.is_some() || model_id == parent.model_id.as_deref())
                && option
                    .value
                    .as_str()
                    .is_some_and(|tier| model.is_some_and(|model| model.supports_tier(tier))))
    });
    options
}

pub(super) fn thread_options(thread: &ThreadSummary, effort_id: &str) -> Vec<ProviderOption> {
    [
        (effort_id, &thread.effort),
        ("serviceTier", &thread.service_tier),
    ]
    .into_iter()
    .filter_map(|(id, value)| {
        Some(ProviderOption {
            id: id.to_owned(),
            value: value.as_deref()?.into(),
        })
    })
    .collect()
}

pub(super) fn service_tier_of(options: &[ProviderOption]) -> Option<String> {
    options
        .iter()
        .find(|option| option.id == "serviceTier")
        .and_then(|option| option.value.as_str())
        .map(str::to_owned)
}

pub(super) fn model_options(
    model: &ModelInfo,
    kind: DriverKind,
) -> Vec<(&'static str, Vec<String>)> {
    let mut options = Vec::new();
    if !model.efforts.is_empty() {
        options.push((kind.effort_option(), model.efforts.clone()));
    }
    if !model.service_tiers.is_empty() {
        options.push((
            "serviceTier",
            model.service_tier_ids().map(str::to_owned).collect(),
        ));
    }
    options
}

pub(super) fn effort_of(options: &[ProviderOption]) -> Option<String> {
    options
        .iter()
        .find(|option| matches!(option.id.as_str(), "effort" | "reasoningEffort"))
        .and_then(|option| option.value.as_str())
        .map(str::to_owned)
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelSelectionArg {
    instance_id: Option<Name>,
    provider: Option<Name>,
    model: Name,
    options: Option<Options>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelSelection {
    pub instance_id: String,
    pub model: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<ProviderOption>,
}

fn advertised_hint(agent: &AgentInfo, model: &str) -> String {
    let visible: Vec<&str> = agent
        .models
        .iter()
        .filter(|candidate| !candidate.hidden)
        .map(|candidate| candidate.model_id.as_str())
        .collect();
    let segment = model.rsplit('/').next().unwrap_or(model).to_lowercase();
    let close: Vec<&str> = visible
        .iter()
        .copied()
        .filter(|id| {
            let id = id.to_lowercase();
            id.contains(&segment) || segment.contains(&id)
        })
        .collect();
    if !close.is_empty() {
        return format!("Did you mean {}?", close.join(", "));
    }
    let listed: Vec<&str> = visible
        .iter()
        .copied()
        .take(ADVERTISED_MODEL_LIMIT)
        .collect();
    let more = visible.len() - listed.len();
    let tail = if more > 0 {
        format!(" and {more} more; orchestrator_capabilities with search finds them")
    } else {
        String::new()
    };
    format!("Advertised models: {}{tail}.", listed.join(", "))
}

fn option_problems(agent: &AgentInfo, model: &str, options: &[ProviderOption]) -> Vec<String> {
    let info = agent
        .models
        .iter()
        .find(|candidate| candidate.model_id == model);
    let supported = info
        .map(|info| model_options(info, driver_kind(agent)))
        .unwrap_or_default();
    let mut seen = Vec::new();
    let mut problems = Vec::new();
    for option in options {
        if seen.contains(&option.id) {
            problems.push(format!(
                "Option {} was specified more than once.",
                option.id
            ));
            continue;
        }
        seen.push(option.id.clone());
        match supported.iter().find(|(id, _)| *id == option.id) {
            None => {
                let names: Vec<&str> = supported.iter().map(|(id, _)| *id).collect();
                let names = if names.is_empty() {
                    "none".to_owned()
                } else {
                    names.join(", ")
                };
                problems.push(format!(
                    "Unknown option {}; supported options: {names}.",
                    option.id
                ));
            }
            Some((_, values))
                if !option
                    .value
                    .as_str()
                    .is_some_and(|value| values.iter().any(|v| v == value)) =>
            {
                problems.push(format!(
                    "Option {} must be one of: {}.",
                    option.id,
                    values.join(", ")
                ));
            }
            Some(_) => {}
        }
    }
    problems
}

pub(super) fn validate_selection(
    agents: &[AgentInfo],
    selection: ModelSelectionArg,
) -> ToolResult<ModelSelection> {
    let instance = selection
        .instance_id
        .or(selection.provider)
        .map(Name::into_string)
        .ok_or_else(|| ToolError::invalid("modelSelection needs instanceId."))?;
    let model = selection.model.into_string();
    let options = selection
        .options
        .map(|Options(options)| options)
        .unwrap_or_default();
    if let Some(agent) = agents.iter().find(|agent| agent.agent_id == instance) {
        if !agent.models.is_empty()
            && !agent
                .models
                .iter()
                .any(|candidate| candidate.model_id == model)
        {
            return Err(ToolError::new(
                FailureCode::ModelUnavailable,
                format!(
                    "Model {model} is not advertised by provider {instance}. {}",
                    advertised_hint(agent, &model)
                ),
            ));
        }
        let problems = option_problems(agent, &model, &options);
        if !problems.is_empty() {
            return Err(ToolError::invalid(format!(
                "Model {model} on provider {instance} rejected options: {}",
                problems.join(" ")
            )));
        }
    }
    Ok(ModelSelection {
        instance_id: instance,
        model,
        options,
    })
}

pub(super) fn inherited_selection(cx: &Context<'_>, caller: &ThreadSummary) -> ModelSelection {
    let agents = cx.engine.agents();
    let effort_id = agents
        .iter()
        .find(|agent| agent.agent_id == caller.agent_id)
        .map_or("effort", |agent| driver_kind(agent).effort_option());
    ModelSelection {
        instance_id: caller.agent_id.clone(),
        model: effective_model(cx.engine, caller).unwrap_or_default(),
        options: thread_options(caller, effort_id),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn runtime_mode_never_widens() {
        use PermissionMode::*;
        assert_eq!(resolve_runtime_mode(Auto, None).unwrap(), Auto);
        let inherit: Inheritable<PermissionMode> =
            serde_json::from_value(json!("inherit")).unwrap();
        assert_eq!(resolve_runtime_mode(Auto, Some(inherit)).unwrap(), Auto);
        assert_eq!(
            resolve_runtime_mode(FullAccess, Some(Inheritable::Value(ApprovalRequired))).unwrap(),
            ApprovalRequired
        );
        assert_eq!(
            resolve_runtime_mode(AutoAcceptEdits, Some(Inheritable::Value(FullAccess)))
                .unwrap_err()
                .code,
            FailureCode::RuntimeModeEscalationDenied
        );
    }

    #[test]
    fn a_child_on_another_provider_starts_on_the_starred_model_like_t3() {
        use std::sync::Arc;

        use s1_protocol::model::{AgentKind, AgentStatus, Capabilities, ModelInfo};

        let store = Arc::new(crate::store::Store::open_in_memory().unwrap());
        let launcher = Arc::new(crate::agent::launcher::Launcher::new(
            s1_provider::AgentRegistry::empty(),
            s1_provider::Env::new(),
        ));
        let engine = Engine::new(store.clone(), launcher, "starred");
        let project = store
            .create_project("/tmp/starred", "repo", None, 0)
            .unwrap();
        let parent = store
            .create_thread(crate::store::fixtures::new_thread(project.project_id), 1)
            .unwrap();
        let model = |id: &str, hidden: bool| ModelInfo {
            hidden,
            ..ModelInfo::new(id, id)
        };
        let mut agent = AgentInfo {
            capabilities: Capabilities::native(),
            agent_id: "codex".into(),
            name: "Codex".into(),
            available: true,
            text_model: None,
            version: None,
            version_advisory: None,
            update: None,
            models: vec![model("starred", false), model("first", false)],
            status: AgentStatus::Ready,
            probe_pending: false,
            enabled: true,
            kind: AgentKind::Codex,
            command: None,
            efforts: Vec::new(),
            checked_at: None,
            health: None,
            removable: false,
            limits: None,
        };
        assert_eq!(
            resolve_model(&engine, &agent, &parent, None)
                .unwrap()
                .as_deref(),
            Some("starred")
        );
        agent.models = vec![model("hidden", true), model("visible", false)];
        assert_eq!(
            resolve_model(&engine, &agent, &parent, None)
                .unwrap()
                .as_deref(),
            Some("visible")
        );
        agent.models = vec![model("only", true)];
        assert_eq!(
            resolve_model(&engine, &agent, &parent, None)
                .unwrap()
                .as_deref(),
            Some("only")
        );
    }

    #[test]
    fn plan_children_stay_in_plan() {
        use InteractionMode::*;
        assert_eq!(resolve_interaction_mode(Plan, None).unwrap(), Plan);
        assert_eq!(
            resolve_interaction_mode(Default, Some(Inheritable::Value(Plan))).unwrap(),
            Plan
        );
        let denied = resolve_interaction_mode(Plan, Some(Inheritable::Value(Default))).unwrap_err();
        assert_eq!(denied.code, FailureCode::InteractionModeEscalationDenied);
        assert_eq!(
            denied.message,
            "Child interaction mode default is broader than parent mode plan."
        );
    }
}
