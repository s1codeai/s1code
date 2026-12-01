use s1_provider::text::run_cli;
use s1_provider::{TextError, TextRequest};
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

pub async fn generate(request: TextRequest) -> Result<Value, TextError> {
    let dir = tempfile::tempdir()
        .map_err(|err| TextError::new(format!("Failed to create a temporary directory: {err}")))?;
    let schema_path = dir.path().join("schema.json");
    let output_path = dir.path().join("output.json");
    std::fs::write(&schema_path, request.schema.to_string())
        .map_err(|err| TextError::new(format!("Failed to write the output schema: {err}")))?;
    let servers = enabled_servers(&request).await;
    let args = exec_args(
        &request,
        &servers,
        &schema_path.to_string_lossy(),
        &output_path.to_string_lossy(),
    );
    let output = run_cli(&request.program, &args, &request, &request.prompt, "codex").await?;
    if !output.success {
        let stderr = output.stderr.trim();
        let detail = if stderr.is_empty() {
            output.stdout.trim()
        } else {
            stderr
        };
        return Err(TextError::new(if detail.is_empty() {
            format!(
                "Codex CLI command failed with code {}.",
                output.code.unwrap_or(-1)
            )
        } else {
            format!("Codex CLI command failed: {detail}")
        }));
    }
    let text = std::fs::read_to_string(&output_path)
        .map_err(|_| TextError::new("Codex CLI returned unexpected output format."))?;
    serde_json::from_str(text.trim())
        .map_err(|_| TextError::new("Codex CLI returned unexpected output format."))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disables_user_mcp_servers_like_t3() {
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
