use s1_provider::text::{CliOutput, cli_failure, run_cli};
use s1_provider::{Searched, TextError, TextRequest};
use serde_json::Value;

use crate::launch::claude_environment;

pub const TEXT_MODEL: &str = "claude-haiku-5-5";
const NO_SESSION_PERSISTENCE: &str = "--no-session-persistence";
const NO_SESSION_PERSISTENCE_REJECTED: &str = "error: unknown option '--no-session-persistence'";

fn args(request: &TextRequest, persist: bool) -> Vec<String> {
    let mut args: Vec<String> = [
        "-p",
        "--output-format",
        "json",
        "--json-schema",
        &request.schema.to_string(),
        "--model",
        &request.model,
    ]
    .map(str::to_owned)
    .to_vec();
    if let Some(effort) = &request.effort {
        args.extend(["--effort".to_owned(), effort.clone()]);
    }
    args.extend(["--tools", "", "--disable-slash-commands"].map(str::to_owned));
    if !persist {
        args.push(NO_SESSION_PERSISTENCE.to_owned());
    }
    args.extend(["--strict-mcp-config", "--permission-mode", "dontAsk"].map(str::to_owned));
    args
}

const ONLINE_TOOLS: &str = "WebSearch,WebFetch";
const ONLINE_BUDGET_USD: &str = "0.50";

fn online_args(request: &TextRequest) -> Vec<String> {
    let mut args: Vec<String> = [
        "-p",
        "--output-format",
        "stream-json",
        "--verbose",
        "--json-schema",
        &request.schema.to_string(),
        "--model",
        &request.model,
    ]
    .map(str::to_owned)
    .to_vec();
    if let Some(effort) = &request.effort {
        args.extend(["--effort".to_owned(), effort.clone()]);
    }
    args.extend(
        [
            "--tools",
            ONLINE_TOOLS,
            "--allowedTools",
            ONLINE_TOOLS,
            "--safe-mode",
            "--disable-slash-commands",
            NO_SESSION_PERSISTENCE,
            "--strict-mcp-config",
            "--permission-mode",
            "dontAsk",
            "--max-budget-usd",
            ONLINE_BUDGET_USD,
        ]
        .map(str::to_owned),
    );
    args
}

fn searched(stdout: &str) -> Option<Searched> {
    let mut found = Searched::default();
    let mut answer = None;
    let lines = stdout
        .lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok());
    for line in lines {
        let blocks = line["message"]["content"].as_array();
        for block in blocks.into_iter().flatten() {
            let said = |field: &str| block["input"][field].as_str().map(str::to_owned);
            match block["name"].as_str() {
                Some("WebSearch") => found.searches.extend(said("query")),
                Some("WebFetch") => found.opened.extend(said("url")),
                Some(_) | None => (),
            }
        }
        if line["type"] == "result" {
            let models = line["modelUsage"].as_object();
            found.tokens = models
                .into_iter()
                .flat_map(|models| models.values())
                .flat_map(|used| {
                    [
                        "inputTokens",
                        "outputTokens",
                        "cacheReadInputTokens",
                        "cacheCreationInputTokens",
                    ]
                    .map(|field| used[field].as_u64().unwrap_or_default())
                })
                .sum();
            answer = line.get("structured_output").cloned();
        }
    }
    found.value = answer?;
    Some(found)
}

pub async fn look_online(mut request: TextRequest) -> Result<Searched, TextError> {
    request.env = claude_environment(&request.env);
    let args = online_args(&request);
    let output = run_cli(&request.program, &args, &request, &request.prompt, "claude").await?;
    if let Some(found) = searched(&output.stdout).filter(|_| output.success) {
        return Ok(found);
    }
    let last = output.stdout.lines().last().unwrap_or_default();
    Err(cli_failure("claude", &output, error_result(last)))
}

fn error_result(stdout: &str) -> Option<String> {
    let output: Value = serde_json::from_str(stdout).ok()?;
    let messages = match output {
        Value::Array(items) => items,
        other => vec![other],
    };
    let details: Vec<String> = messages
        .iter()
        .filter(|message| message.get("is_error") == Some(&Value::Bool(true)))
        .filter_map(|message| {
            let errors: Vec<&str> = message
                .get("errors")
                .and_then(Value::as_array)
                .map(|errors| errors.iter().filter_map(Value::as_str).collect())
                .unwrap_or_default();
            if errors.is_empty() {
                message
                    .get("result")
                    .and_then(Value::as_str)
                    .map(str::to_owned)
            } else {
                Some(errors.join("\n"))
            }
        })
        .collect();
    (!details.is_empty()).then(|| details.join("\n"))
}

pub fn structured_output(stdout: &str) -> Option<Value> {
    match serde_json::from_str::<Value>(stdout).ok()? {
        Value::Array(items) => items
            .into_iter()
            .rev()
            .find_map(|item| item.get("structured_output").cloned()),
        Value::Object(mut map) => map.remove("structured_output"),
        _ => None,
    }
}

fn failure(output: &CliOutput) -> TextError {
    cli_failure("claude", output, error_result(output.stdout.trim()))
}

pub async fn generate(mut request: TextRequest) -> Result<Value, TextError> {
    request.env = claude_environment(&request.env);
    let program = request.program.clone();
    let mut output = run_cli(
        &program,
        &args(&request, false),
        &request,
        &request.prompt,
        "claude",
    )
    .await?;
    if !output.success && output.stderr.contains(NO_SESSION_PERSISTENCE_REJECTED) {
        output = run_cli(
            &program,
            &args(&request, true),
            &request,
            &request.prompt,
            "claude",
        )
        .await?;
    }
    if !output.success {
        return Err(failure(&output));
    }
    structured_output(&output.stdout)
        .ok_or_else(|| TextError::new("Claude CLI returned unexpected output format."))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_structured_output_from_either_shape() {
        assert_eq!(
            structured_output(r#"{"type":"result","structured_output":{"title":"A"}}"#),
            Some(serde_json::json!({"title": "A"}))
        );
        assert_eq!(
            structured_output(
                r#"[{"type":"system"},{"type":"result","structured_output":{"title":"B"}}]"#
            ),
            Some(serde_json::json!({"title": "B"}))
        );
        assert_eq!(structured_output("not json"), None);
    }

    #[test]
    fn an_online_look_has_the_web_and_no_other_tool() {
        let request = TextRequest {
            program: "claude".into(),
            env: s1_provider::Env::new(),
            cwd: "/tmp".into(),
            prompt: String::new(),
            schema: serde_json::json!({}),
            model: TEXT_MODEL.into(),
            effort: None,
        };
        let online = online_args(&request);
        let after = |args: &[String], flag: &str| {
            let at = args.iter().position(|arg| arg == flag).unwrap();
            args[at + 1].clone()
        };
        assert_eq!(after(&online, "--tools"), "WebSearch,WebFetch");
        assert!(online.iter().any(|arg| arg == "--safe-mode"));
        assert_eq!(after(&args(&request, false), "--tools"), "");
    }

    #[test]
    fn searches_opened_pages_and_tokens_are_read_from_the_stream() {
        let stream = r#"{"type":"system","tools":["WebSearch"]}
{"type":"assistant","message":{"content":[{"type":"tool_use","name":"WebSearch","input":{"query":"coding agent"}}]}}
{"type":"assistant","message":{"content":[{"type":"tool_use","name":"WebFetch","input":{"url":"https://example.com/a"}}]}}
{"type":"result","structured_output":{"items":[]},"modelUsage":{"a":{"inputTokens":10,"outputTokens":5,"cacheReadInputTokens":100,"cacheCreationInputTokens":20},"b":{"inputTokens":1}}}"#;
        let found = searched(stream).unwrap();
        assert_eq!(found.searches, ["coding agent"]);
        assert_eq!(found.opened, ["https://example.com/a"]);
        assert_eq!(found.tokens, 136);
        assert_eq!(found.value, serde_json::json!({ "items": [] }));
        assert_eq!(searched(r#"{"type":"result","is_error":true}"#), None);
    }

    #[test]
    fn reports_claude_errors_from_stdout() {
        let output = CliOutput {
            stdout: r#"{"type":"result","is_error":true,"errors":["Model not found"]}"#.into(),
            stderr: "notice".into(),
            success: false,
            code: Some(1),
        };
        assert_eq!(
            failure(&output).detail,
            "Claude CLI command failed: Model not found"
        );
    }
}
