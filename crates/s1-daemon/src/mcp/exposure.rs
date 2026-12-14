use rmcp::model::Tool;
use s1_provider::{DEFERRED_DIRECT_TOOLS, ToolExposure};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::catalog;
use super::error::ToolResult;
use super::registry::Scope;
use super::tools::Context;

pub const TOOL_SEARCH: &str = "tool_search";
pub const TOOL_CALL: &str = "tool_call";
pub const META_TOOLS: [&str; 2] = [TOOL_SEARCH, TOOL_CALL];

const MAX_RESULTS: usize = 10;
const MAX_PROXY_SCHEMA_BYTES: usize = 8_000;
const TRUNCATED_DESCRIPTION_CHARS: usize = 200;
const MAX_QUERY_CHARS: usize = 500;

#[derive(Deserialize)]
#[serde(try_from = "String")]
struct Query(String);

impl TryFrom<String> for Query {
    type Error = String;

    fn try_from(query: String) -> Result<Self, String> {
        if query.chars().count() > MAX_QUERY_CHARS {
            return Err(format!("expected at most {MAX_QUERY_CHARS} characters"));
        }
        Ok(Self(query))
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchInput {
    query: Query,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Found {
    name: String,
    description: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    input_schema: Option<Value>,
}

#[derive(Debug, Serialize)]
pub struct SearchOutput {
    pub tools: Vec<Found>,
}

fn direct(exposure: ToolExposure) -> impl Fn(&str) -> bool {
    move |name| {
        DEFERRED_DIRECT_TOOLS.contains(&name)
            || name == TOOL_SEARCH
            || match exposure {
                ToolExposure::DeferredProxy => name == TOOL_CALL,
                ToolExposure::Deferred => false,
            }
    }
}

pub fn listed(cx: &Context<'_>, scope: &Scope) -> Vec<Tool> {
    let Some(exposure) = cx.exposure else {
        return catalog::visible(scope);
    };
    let loaded = match exposure {
        ToolExposure::Deferred => cx.engine.mcp().registry.loaded_tools(scope),
        ToolExposure::DeferredProxy => Default::default(),
    };
    let is_direct = direct(exposure);
    let mut tools: Vec<Tool> = catalog::visible(scope)
        .into_iter()
        .filter(|tool| is_direct(&tool.name) || loaded.contains(tool.name.as_ref()))
        .collect();
    tools.extend(
        META_TOOLS
            .iter()
            .filter(|name| is_direct(name))
            .filter_map(|name| catalog::definition(name))
            .cloned(),
    );
    tools
}

fn terms(query: &str) -> Vec<String> {
    query
        .to_lowercase()
        .split(|c: char| !(c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_'))
        .filter(|term| !term.is_empty())
        .map(str::to_owned)
        .collect()
}

fn score(tool: &Tool, terms: &[String]) -> u32 {
    let name = tool.name.to_lowercase();
    let description = tool
        .description
        .as_deref()
        .unwrap_or_default()
        .to_lowercase();
    terms
        .iter()
        .map(|term| {
            if *term == name {
                100
            } else if name.contains(term.as_str()) {
                3
            } else if description.contains(term.as_str()) {
                1
            } else {
                0
            }
        })
        .sum()
}

pub fn rank(candidates: Vec<Tool>, query: &str) -> Vec<Tool> {
    let terms = terms(query);
    let mut scored: Vec<(u32, Tool)> = candidates
        .into_iter()
        .map(|tool| (score(&tool, &terms), tool))
        .filter(|(score, _)| *score > 0)
        .collect();
    scored.sort_by_key(|(score, _)| std::cmp::Reverse(*score));
    scored
        .into_iter()
        .take(MAX_RESULTS)
        .map(|(_, tool)| tool)
        .collect()
}

fn described(tool: &Tool) -> String {
    tool.description.as_deref().unwrap_or_default().to_owned()
}

fn bytes(tools: &[Found]) -> usize {
    serde_json::to_string(&serde_json::json!({ "tools": tools })).map_or(usize::MAX, |s| s.len())
}

fn within_budget(found: Vec<Tool>) -> Vec<Found> {
    let mut results: Vec<Found> = Vec::new();
    for tool in found {
        let compact = Found {
            name: tool.name.to_string(),
            description: described(&tool),
            input_schema: None,
        };
        let full = Found {
            input_schema: Some(Value::Object((*tool.input_schema).clone())),
            ..compact.clone()
        };
        let fits = |entry: &Found| {
            let mut next = results.clone();
            next.push(entry.clone());
            bytes(&next) <= MAX_PROXY_SCHEMA_BYTES
        };
        if fits(&full) {
            results.push(full);
        } else if fits(&compact) {
            results.push(compact);
        } else {
            if results.is_empty() {
                let cut: String = compact
                    .description
                    .chars()
                    .take(TRUNCATED_DESCRIPTION_CHARS)
                    .collect();
                results.push(Found {
                    description: format!("{cut} (Truncated: exceeds response budget.)"),
                    ..compact
                });
            }
            break;
        }
    }
    results
}

pub fn search(cx: &Context<'_>, input: SearchInput) -> ToolResult<SearchOutput> {
    let found = rank(catalog::visible(cx.scope), &input.query.0);
    let tools = match cx.exposure {
        Some(ToolExposure::DeferredProxy) => within_budget(found),
        Some(ToolExposure::Deferred) | None => {
            cx.engine
                .mcp()
                .registry
                .load_tools(cx.scope, found.iter().map(|tool| tool.name.to_string()));
            found
                .iter()
                .map(|tool| Found {
                    name: tool.name.to_string(),
                    description: described(tool),
                    input_schema: None,
                })
                .collect()
        }
    };
    Ok(SearchOutput { tools })
}

pub fn announces(exposure: Option<ToolExposure>, output: &Value) -> bool {
    match exposure {
        Some(ToolExposure::DeferredProxy) => false,
        Some(ToolExposure::Deferred) | None => output["tools"]
            .as_array()
            .is_some_and(|tools| !tools.is_empty()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tool(name: &str, description: &str, schema: Value) -> Tool {
        Tool::new(
            name.to_owned(),
            description.to_owned(),
            serde_json::from_value::<rmcp::model::JsonObject>(schema).unwrap(),
        )
    }

    #[test]
    fn scoring_matches_t3() {
        let tools = vec![
            tool("alpha_tool", "mentions beta", serde_json::json!({})),
            tool("beta", "plain", serde_json::json!({})),
            tool("beta_list", "plain", serde_json::json!({})),
            tool("gamma", "nothing", serde_json::json!({})),
        ];
        let names: Vec<String> = rank(tools, "Beta, beta-LIST!")
            .into_iter()
            .map(|tool| tool.name.to_string())
            .collect();
        assert_eq!(names, ["beta", "beta_list", "alpha_tool"]);
        assert_eq!(
            terms("tool_search: s1_thread-list"),
            ["tool_search", "s1_thread", "list"]
        );
    }

    #[test]
    fn an_oversized_first_match_is_truncated_and_ends_the_results() {
        let huge = serde_json::json!({ "description": "x".repeat(MAX_PROXY_SCHEMA_BYTES) });
        let found = within_budget(vec![
            tool("big", &"d".repeat(MAX_PROXY_SCHEMA_BYTES), huge.clone()),
            tool("small", "fits", serde_json::json!({ "type": "object" })),
        ]);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].name, "big");
        assert_eq!(
            found[0].description,
            format!("{} (Truncated: exceeds response budget.)", "d".repeat(200))
        );
        let found = within_budget(vec![
            tool("small", "fits", serde_json::json!({ "type": "object" })),
            tool("big", "too large", huge),
        ]);
        assert!(found[0].input_schema.is_some());
        assert_eq!(found[1].input_schema, None);
    }
}
