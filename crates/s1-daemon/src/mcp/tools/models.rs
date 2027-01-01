use s1_protocol::model::{AgentInfo, ThreadSummary};
use s1_protocol::model_selection::{ModelOptions, ModelSelection};
use s1_protocol::workstream::weight::{WorkModelChange, WorkReason, WorkRow};
use s1_protocol::workstream::{WorkstreamChange, WorkstreamUpdateParams};
use serde::{Deserialize, Serialize};

use super::Context;
use super::target::{Target, resolve_agent, resolve_model};
use super::workstream::{owned, writer};
use crate::mcp::args::Name;
use crate::mcp::error::{ToolError, ToolResult};
use crate::workstream::weight::Table;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelsArgs {
    row: Option<WorkRow>,
    provider_instance_id: Option<Name>,
    model: Option<Name>,
    effort: Option<Name>,
    #[serde(default)]
    reset: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelRow {
    row: WorkRow,
    provider_instance_id: String,
    model: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    effort: Option<String>,
    from: WorkReason,
}

#[derive(Debug, Serialize)]
pub struct Models {
    rows: Vec<ModelRow>,
}

pub fn models(cx: &Context<'_>, args: ModelsArgs) -> ToolResult<Models> {
    let project = cx.store().thread(&owned(cx)?)?;
    let agents = cx.engine.agents();
    let named =
        args.provider_instance_id.is_some() || args.model.is_some() || args.effort.is_some();
    let project = match args.row {
        None if named || args.reset => {
            return Err(ToolError::invalid("Name the `row` to change."));
        }
        None => project,
        Some(_) if named == args.reset => {
            return Err(ToolError::invalid(
                "Pass either the model for this row or `reset`.",
            ));
        }
        Some(row) => {
            let model = if args.reset {
                None
            } else {
                Some(row_model(cx, &agents, &project, args)?)
            };
            cx.engine.update_workstream(
                &WorkstreamUpdateParams {
                    thread_id: project.thread_id,
                    change: WorkstreamChange::WorkModel(WorkModelChange { row, model }),
                },
                writer(cx),
            )?
        }
    };
    let table = Table {
        engine: cx.engine,
        agents: &agents,
        project: &project,
    };
    let rows = WorkRow::ALL
        .iter()
        .filter_map(|row| table.listed(*row))
        .map(|choice| ModelRow {
            row: choice.work.row,
            provider_instance_id: choice.selection.agent_id,
            model: choice.selection.model_id,
            effort: choice.selection.options.effort,
            from: choice.work.reason,
        })
        .collect();
    Ok(Models { rows })
}

fn row_model(
    cx: &Context<'_>,
    agents: &[AgentInfo],
    project: &ThreadSummary,
    args: ModelsArgs,
) -> ToolResult<ModelSelection> {
    let target = Target {
        provider_instance_id: args.provider_instance_id,
        model: args.model,
        ..Target::default()
    };
    let agent = resolve_agent(agents, project, &target)?;
    let model = resolve_model(cx.engine, agent, project, target.model_name())?;
    let model_id = model.unwrap_or_default();
    let effort = args.effort.map(Name::into_string);
    if let Some(effort) = &effort {
        let efforts = agent
            .models
            .iter()
            .find(|known| known.model_id == model_id)
            .map(|known| known.efforts.as_slice())
            .unwrap_or_default();
        if !efforts.contains(effort) {
            return Err(ToolError::invalid(if efforts.is_empty() {
                format!(
                    "{} {model_id} has no effort levels. Leave `effort` out.",
                    agent.name
                )
            } else {
                format!("`effort` must be one of: {}.", efforts.join(", "))
            }));
        }
    }
    Ok(ModelSelection {
        agent_id: agent.agent_id.clone(),
        model_id,
        options: ModelOptions {
            effort,
            service_tier: None,
        },
    })
}
