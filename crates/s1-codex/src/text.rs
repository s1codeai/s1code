use s1_provider::text::CliOutput;
use s1_provider::text::{cli_failure, run_cli};
use s1_provider::{Searched, TextError, TextRequest};
use serde::Deserialize;
use serde_json::Value;

pub const TEXT_MODEL: &str = "gpt-6-luna";
pub const TEXT_EFFORT: &str = "low";
const NO_PLUGIN_ARGS: [&str; 6] = [
    "--config",
    "features.connectors=false",
    "--config",
    "features.plugins=false",
    "--config",
    "features.apps=false",
];

#[derive(Deserialize)]
struct McpServer {
    name: String,
    enabled: bool,
}

pub fn servers_off(names: &[String]) -> Option<String> {
    if names.is_empty() {
        return None;
    }
    let entries: Vec<String> = names
        .iter()
        .map(|name| format!("{}={{enabled=false}}", Value::String(name.clone())))
        .collect();
    Some(format!("mcp_servers={{{}}}", entries.join(",")))
}

pub fn server_off_flags(names: &[String]) -> Vec<String> {
    names
        .iter()
        .filter(|name| !name.contains('.') && !name.contains('='))
        .flat_map(|name| {
            [
                "--config".to_owned(),
                format!("mcp_servers.{name}.enabled=false"),
            ]
        })
        .collect()
}

async fn enabled_servers(request: &TextRequest) -> Vec<String> {
    let mut args: Vec<String> = NO_PLUGIN_ARGS.map(str::to_owned).to_vec();
    args.extend(["mcp", "list", "--json"].map(str::to_owned));
    match run_cli(&request.program, &args, request, "", "codex").await {
        Ok(output) if output.success => serde_json::from_str::<Vec<McpServer>>(&output.stdout)
            .map(|servers| {
                servers
                    .into_iter()
                    .filter(|server| server.enabled)
                    .map(|server| server.name)
                    .collect()
            })
            .unwrap_or_default(),
        _ => {
            tracing::warn!("codex mcp list failed; text generation keeps its MCP servers");
            Vec::new()
        }
    }
}

pub fn exec_args(
    request: &TextRequest,
    servers: &[String],
    schema: &str,
    output: &str,
) -> Vec<String> {
    let mut args = vec!["exec".to_owned()];
    if let Some(off) = servers_off(servers) {
        args.extend(["--config".to_owned(), off]);
    }
    args.extend(NO_PLUGIN_ARGS.map(str::to_owned));
    args.extend(server_off_flags(servers));
    let effort = request.effort.as_deref().unwrap_or(TEXT_EFFORT);
    args.extend(
        [
            "--ephemeral",
            "--skip-git-repo-check",
            "-s",
            "read-only",
            "--model",
            &request.model,
            "--config",
            &format!("model_reasoning_effort=\"{effort}\""),
            "--config",
            "features.codex_hooks=false",
            "--config",
            "features.hooks=false",
            "--output-schema",
            schema,
            "--output-last-message",
            output,
            "-",
        ]
        .map(str::to_owned),
    );
    args
}

const ONLINE_ARGS: [&str; 23] = [
    "--json",
    "--config",
    "web_search=\"live\"",
    "--config",
    "project_doc_max_bytes=0",
    "--config",
    "features.shell_tool=false",
    "--config",
    "features.unified_exec=false",
    "--config",
    "features.view_image=false",
    "--config",
    "features.image_generation=false",
    "--config",
    "features.multi_agent=false",
    "--config",
    "features.multi_agent_v2=false",
    "--config",
    "features.browser_use=false",
    "--config",
    "features.in_app_browser=false",
    "--config",
    "features.computer_use=false",
];

async fn run(request: &TextRequest, more: &[&str]) -> Result<(CliOutput, Value), TextError> {
    let dir = tempfile::tempdir()
        .map_err(|err| TextError::new(format!("Failed to create a temporary directory: {err}")))?;
    let schema_path = dir.path().join("schema.json");
    let output_path = dir.path().join("output.json");
    std::fs::write(&schema_path, request.schema.to_string())
        .map_err(|err| TextError::new(format!("Failed to write the output schema: {err}")))?;
    let servers = enabled_servers(request).await;
    let mut args = exec_args(
        request,
        &servers,
        &schema_path.to_string_lossy(),
        &output_path.to_string_lossy(),
    );
    let prompt = args.len() - 1;
    args.splice(prompt..prompt, more.iter().map(|arg| (*arg).to_owned()));
    let output = run_cli(&request.program, &args, request, &request.prompt, "codex").await?;
    if !output.success {
        return Err(cli_failure("codex", &output, None));
    }
    let unexpected = || TextError::new("Codex CLI returned unexpected output format.");
    let text = std::fs::read_to_string(&output_path).map_err(|_| unexpected())?;
    let value = serde_json::from_str(text.trim()).map_err(|_| unexpected())?;
    Ok((output, value))
}

pub async fn generate(request: TextRequest) -> Result<Value, TextError> {
    Ok(run(&request, &[]).await?.1)
}

fn searched(stdout: &str, value: Value) -> Searched {
    let mut found = Searched {
        value,
        ..Default::default()
    };
    let lines = stdout
        .lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok());
    for line in lines {
        let (item, used) = (&line["item"], &line["usage"]);
        if line["type"] == "item.completed" && item["type"] == "web_search" {
            let action = &item["action"];
            let text = |value: &Value| value.as_str().map(str::to_owned);
            match action["type"].as_str() {
                Some("search") => {
                    let queries = action["queries"].as_array();
                    let all: Vec<String> = queries.into_iter().flatten().filter_map(text).collect();
                    if all.is_empty() {
                        found.searches.extend(text(&item["query"]));
                    } else {
                        found.searches.extend(all);
                    }
                }
                Some(_) => found.opened.extend(text(&action["url"])),
                None => (),
            }
        }
        found.tokens += ["input_tokens", "output_tokens"]
            .map(|field| used[field].as_u64().unwrap_or_default())
            .iter()
            .sum::<u64>();
    }
    found
}

pub async fn look_online(request: TextRequest) -> Result<Searched, TextError> {
    let (output, value) = run(&request, &ONLINE_ARGS).await?;
    Ok(searched(&output.stdout, value))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn searches_opened_pages_and_tokens_are_read_from_the_events() {
        let events = r#"{"type":"item.started","item":{"type":"web_search","query":"","action":{"type":"other"}}}
{"type":"item.completed","item":{"type":"web_search","query":"coding agent","action":{"type":"search","query":"coding agent"}}}
{"type":"item.completed","item":{"type":"web_search","query":"a","action":{"type":"search","queries":["a","b"]}}}
{"type":"item.completed","item":{"type":"web_search","query":"https://example.com/a","action":{"type":"open_page","url":"https://example.com/a"}}}
{"type":"turn.completed","usage":{"input_tokens":100,"cached_input_tokens":60,"output_tokens":7}}"#;
        let found = searched(events, Value::Null);
        assert_eq!(found.searches, ["coding agent", "a", "b"]);
        assert_eq!(found.opened, ["https://example.com/a"]);
        assert_eq!(found.tokens, 107);
    }

    #[test]
    fn disables_user_mcp_servers() {
        let names = vec!["github".to_owned(), "my.server".to_owned()];
        assert_eq!(
            servers_off(&names).as_deref(),
            Some(r#"mcp_servers={"github"={enabled=false},"my.server"={enabled=false}}"#)
        );
        assert_eq!(
            server_off_flags(&names),
            vec![
                "--config".to_owned(),
                "mcp_servers.github.enabled=false".to_owned()
            ]
        );
        assert_eq!(servers_off(&[]), None);
    }
}
