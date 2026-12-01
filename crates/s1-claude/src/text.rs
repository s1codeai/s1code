use s1_provider::text::{CliOutput, run_cli};
use s1_provider::{TextError, TextRequest};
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
    let stdout = output.stdout.trim();
    let stderr = output.stderr.trim();
    let detail = error_result(stdout).unwrap_or_else(|| {
        if stderr.is_empty() {
            stdout.to_owned()
        } else {
            stderr.to_owned()
        }
    });
    if detail.is_empty() {
        TextError::new(format!(
            "Claude CLI command failed with code {}.",
            output.code.unwrap_or(-1)
        ))
    } else {
        TextError::new(format!("Claude CLI command failed: {detail}"))
    }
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
