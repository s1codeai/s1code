use s1_protocol::context::{ContextFile, ContextKind, ContextReport, ContextSlice, ContextTool};
use serde_json::Value;

fn tokens(value: &Value) -> u64 {
    value.get("tokens").and_then(Value::as_u64).unwrap_or(0)
}

pub fn report(response: &Value) -> Option<ContextReport> {
    let used = response.get("totalTokens").and_then(Value::as_u64)?;
    let window = response.get("maxTokens").and_then(Value::as_u64)?;
    if window == 0 {
        return None;
    }
    let list = |key: &str| {
        response
            .get(key)
            .and_then(Value::as_array)
            .map(Vec::as_slice)
            .unwrap_or_default()
    };
    let mut slices: Vec<ContextSlice> = Vec::new();
    for category in list("categories") {
        let count = tokens(category);
        if count == 0 {
            continue;
        }
        let kind = category
            .get("id")
            .and_then(Value::as_str)
            .and_then(ContextKind::parse)
            .unwrap_or(ContextKind::Other);
        match slices.iter_mut().find(|slice| slice.kind == kind) {
            Some(slice) => slice.tokens += count,
            None => slices.push(ContextSlice {
                kind,
                tokens: count,
            }),
        }
    }
    let mcp_tools = list("mcpTools")
        .iter()
        .filter_map(|tool| {
            Some(ContextTool {
                name: tool.get("name")?.as_str()?.to_owned(),
                server: tool
                    .get("serverName")
                    .and_then(Value::as_str)
                    .map(str::to_owned),
                tokens: tokens(tool),
                loaded: tool
                    .get("isLoaded")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
            })
        })
        .collect();
    let memory_files = list("memoryFiles")
        .iter()
        .filter_map(|file| {
            Some(ContextFile {
                path: file.get("path")?.as_str()?.to_owned(),
                tokens: tokens(file),
            })
        })
        .collect();
    Some(ContextReport {
        used,
        window,
        model: response
            .get("model")
            .and_then(Value::as_str)
            .map(str::to_owned),
        slices,
        mcp_tools,
        memory_files,
        updated_at: 0,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn categories_map_to_typed_slices() {
        let response = json!({
            "categories": [
                {"id": "system_prompt", "name": "System prompt", "tokens": 2793, "kind": "used"},
                {"id": "mcp_tools", "name": "MCP tools", "tokens": 8413, "kind": "used"},
                {"id": "mcp_tools_deferred", "name": "MCP tools (deferred)", "tokens": 17465, "isDeferred": true},
                {"id": "messages", "name": "Messages", "tokens": 10, "kind": "used"},
                {"id": "brand_new", "name": "Something", "tokens": 7},
                {"id": "skills", "name": "Skills", "tokens": 0},
                {"id": "autocompact_buffer", "name": "Autocompact buffer", "tokens": 33000, "kind": "buffer"},
                {"id": "free_space", "name": "Free space", "tokens": 943183, "kind": "free"}
            ],
            "totalTokens": 23817,
            "maxTokens": 1000000,
            "model": "claude-opus-5-5",
            "memoryFiles": [{"path": "/u/.claude/CLAUDE.md", "type": "User", "tokens": 14}],
            "mcpTools": [{"name": "mcp__a__b", "serverName": "a", "tokens": 135, "isLoaded": true}]
        });
        let report = report(&response).unwrap();
        assert_eq!((report.used, report.window), (23817, 1_000_000));
        assert_eq!(report.model.as_deref(), Some("claude-opus-5-5"));
        let kinds: Vec<_> = report.slices.iter().map(|s| (s.kind, s.tokens)).collect();
        assert_eq!(
            kinds,
            vec![
                (ContextKind::SystemPrompt, 2793),
                (ContextKind::McpTools, 8413),
                (ContextKind::McpToolsDeferred, 17465),
                (ContextKind::Messages, 10),
                (ContextKind::Other, 7),
                (ContextKind::AutocompactBuffer, 33000),
                (ContextKind::FreeSpace, 943183),
            ]
        );
        assert_eq!(report.memory_files[0].tokens, 14);
        assert!(report.mcp_tools[0].loaded);
        assert_eq!(report.mcp_tools[0].server.as_deref(), Some("a"));
    }

    #[test]
    fn a_response_without_a_window_is_ignored() {
        assert_eq!(report(&json!({"totalTokens": 5})), None);
        assert_eq!(report(&json!({"totalTokens": 5, "maxTokens": 0})), None);
    }
}
